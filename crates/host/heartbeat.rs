//! The heartbeat: the one timer that tells the host when to run rounds.

use std::sync::mpsc::Sender;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use super::host::Request;

/// How often a heartbeat comes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pace {
    /// Every `heartbeat_ms`, while a PC is claimed or a verb is queued.
    Live,
    /// Every `round_every_real_seconds`, while nobody holds a claim.
    Idle,
    Stopped,
}

/// The host's end of the timer, which sets when the next heartbeat is due. Only one is ever due, so
/// a slow round delays the next heartbeat instead of piling them up.
pub(super) struct Heartbeat {
    live_period: Duration,
    idle_period: Duration,
    pace: Pace,
    next_at_tx: watch::Sender<Option<Instant>>,
}

impl Heartbeat {
    /// A stopped heartbeat, and the receiver `run` reads the next one's time from.
    pub(super) fn new(
        live_period: Duration,
        idle_period: Duration,
    ) -> (Self, watch::Receiver<Option<Instant>>) {
        let (next_at_tx, next_at_rx) = watch::channel(None);
        let heartbeat = Self {
            live_period,
            idle_period,
            pace: Pace::Stopped,
            next_at_tx,
        };
        (heartbeat, next_at_rx)
    }

    /// Keep `pace` from now on. A new pace waits one whole period first.
    pub(super) fn set_pace(&mut self, pace: Pace) {
        if self.pace != pace {
            self.pace = pace;
            self.schedule_next();
        }
    }

    /// Schedule the next heartbeat one period from now. None is scheduled when the
    /// period is too long for an `Instant` to hold.
    pub(super) fn schedule_next(&self) {
        let period = match self.pace {
            Pace::Live => Some(self.live_period),
            Pace::Idle => Some(self.idle_period),
            Pace::Stopped => None,
        };
        let next_at = period.and_then(|period| Instant::now().checked_add(period));
        self.next_at_tx.send_replace(next_at);
    }
}

/// Sends the host a heartbeat at each time `next_at_rx` holds, until either end closes.
pub(super) async fn run(tx: Sender<Request>, mut next_at_rx: watch::Receiver<Option<Instant>>) {
    loop {
        let next_at = *next_at_rx.borrow_and_update();
        let due = async {
            match next_at {
                Some(next_at) => tokio::time::sleep_until(next_at).await,
                None => std::future::pending().await,
            }
        };
        let is_open = tokio::select! {
            () = due => tx.send(Request::Heartbeat).is_ok() && next_at_rx.changed().await.is_ok(),
            rescheduled = next_at_rx.changed() => rescheduled.is_ok(),
        };
        if !is_open {
            return;
        }
    }
}
