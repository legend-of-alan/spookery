//! The wake timer, which wakes an idle host to commit a round.

use std::sync::mpsc::Sender;
use std::time::Duration;

use tokio::sync::watch;

use super::host::Request;

/// Wakes the host every `period`. The first wait is `first_wait`.
/// Each restart from the host starts the wait again.
pub(super) async fn run(
    tx: Sender<Request>,
    mut restart_rx: watch::Receiver<u64>,
    period: Duration,
    first_wait: tokio::time::Sleep,
) {
    let mut timer = std::pin::pin!(first_wait);
    loop {
        tokio::select! {
            _ = &mut timer => {
                if tx.send(Request::Wake).is_err() {
                    break;
                }
            }
            changed = restart_rx.changed() => {
                if changed.is_err() {
                    break;
                }
            }
        }
        timer.set(tokio::time::sleep(period));
    }
}
