//! Each connection: its id, the role it opened, and its capped outbound queue and writer.

use std::fmt;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

use tokio::sync::{mpsc, watch};

use super::limits::{OUTBOUND_CAP_BYTES, OUTBOUND_MESSAGE_CAP};
use crate::protocol::Role;

/// One game port connection's id.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ConnId(u64);

/// The bare number, as a log's `conn_id` field shows it.
impl fmt::Display for ConnId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl ConnId {
    /// The next id from the game port's one counter.
    pub(crate) fn new(next: &AtomicU64) -> Self {
        Self(next.fetch_add(1, Ordering::Relaxed))
    }
}

/// The host's entry for one open `ConnId`: which role it opened and its outbound queue.
pub(super) struct Connection {
    pub(super) id: ConnId,
    pub(super) role: Role,
    pub(super) messages_tx: MessageSender,
}

/// The host's end of one connection's message queue. The host sends that connection messages
/// with it. Also holds the connection's cancel: dropping it cancels the connection.
pub(super) struct MessageSender {
    tx: mpsc::Sender<String>,
    queued_bytes: Arc<AtomicUsize>,
    _cancel: watch::Sender<()>,
}

/// The writer's end of one connection's message queue. That connection's socket
/// writer reads from it. A message's bytes stay counted until it is written.
pub(super) struct MessageReceiver {
    rx: mpsc::Receiver<String>,
    queued_bytes: Arc<AtomicUsize>,
    pub(super) cancel: watch::Receiver<()>,
}

impl MessageSender {
    /// Queues one message. False when the queue is full or closed.
    pub(super) fn send(&self, message: String) -> bool {
        let message_bytes = message.len();
        if !self.reserve(message_bytes) {
            return false;
        }
        if self.tx.try_send(message).is_err() {
            release(&self.queued_bytes, message_bytes);
            return false;
        }
        true
    }

    /// An empty queue takes one message of any size, so a long login still fits.
    fn reserve(&self, message_bytes: usize) -> bool {
        self.queued_bytes
            .try_update(Ordering::AcqRel, Ordering::Acquire, |total_bytes| {
                if total_bytes == 0 {
                    return Some(message_bytes);
                }
                let next = total_bytes.saturating_add(message_bytes);
                if next > OUTBOUND_CAP_BYTES {
                    None
                } else {
                    Some(next)
                }
            })
            .is_ok()
    }
}

fn release(queued_bytes: &AtomicUsize, message_bytes: usize) {
    queued_bytes.update(Ordering::AcqRel, Ordering::Acquire, |total_bytes| {
        total_bytes.saturating_sub(message_bytes)
    });
}

/// One connection's message queue. Like `mpsc::channel()`, it returns the sender and
/// receiver halves. A message is counted against `OUTBOUND_MESSAGE_CAP` and
/// `OUTBOUND_CAP_BYTES` from the moment it is queued until the writer has sent
/// it.
pub(super) fn open_queue() -> (MessageSender, MessageReceiver) {
    let (tx, rx) = mpsc::channel(OUTBOUND_MESSAGE_CAP);
    let (cancel_tx, cancel_rx) = watch::channel(());
    let queued_bytes = Arc::new(AtomicUsize::new(0));
    (
        MessageSender {
            tx,
            queued_bytes: Arc::clone(&queued_bytes),
            _cancel: cancel_tx,
        },
        MessageReceiver {
            rx,
            queued_bytes,
            cancel: cancel_rx,
        },
    )
}

#[cfg(feature = "testing")]
impl MessageReceiver {
    /// Every message queued now, oldest first, taken off the queue.
    pub(super) fn take_queued(&mut self) -> Vec<String> {
        let messages: Vec<String> = std::iter::from_fn(|| self.rx.try_recv().ok()).collect();
        let message_bytes = messages.iter().map(String::len).sum();
        release(&self.queued_bytes, message_bytes);
        messages
    }
}

/// Sends each queued message to `sink` until the queue closes, the connection is
/// cancelled, or `sink` fails. A message's bytes are released once it is sent.
pub(super) async fn write_messages(
    mut sink: impl AsyncFnMut(String) -> bool,
    mut messages_rx: MessageReceiver,
) {
    loop {
        let message = tokio::select! {
            biased;
            message = messages_rx.rx.recv() => message,
            _ = messages_rx.cancel.changed() => break,
        };
        let Some(text) = message else {
            break;
        };
        let message_bytes = text.len();
        tokio::select! {
            biased;
            sent = sink(text) => {
                if !sent {
                    break;
                }
                release(&messages_rx.queued_bytes, message_bytes);
            }
            _ = messages_rx.cancel.changed() => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_cap_rejects_before_the_byte_cap() {
        let (messages_tx, _messages_rx) = open_queue();
        for _ in 0..OUTBOUND_MESSAGE_CAP {
            assert!(messages_tx.send("n".to_string()));
        }
        assert!(!messages_tx.send("n".to_string()));
    }

    #[tokio::test]
    async fn the_byte_cap_rejects_until_a_message_is_written() {
        let (messages_tx, mut messages_rx) = open_queue();
        assert!(messages_tx.send("a".repeat(OUTBOUND_CAP_BYTES + 8)));
        assert!(
            !messages_tx.send("n".to_string()),
            "a second message was queued past the byte cap"
        );
        let message = messages_rx.rx.recv().await.expect("message");
        assert_eq!(message.len(), OUTBOUND_CAP_BYTES + 8);
        assert!(
            !messages_tx.send("n".to_string()),
            "a taken message was released before it was written"
        );
        release(&messages_rx.queued_bytes, message.len());
        assert!(messages_tx.send("n".to_string()));
    }
}
