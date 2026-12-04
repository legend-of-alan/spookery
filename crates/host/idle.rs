//! The idle timer, when an idle host plays a round, and the wall time stamp.

use std::sync::mpsc::Sender;
use std::time::Duration;

use chrono::{DateTime, NaiveDateTime, Utc};
use tokio::sync::watch;

use spookery_engine::Reason;

use super::host::Request;

const STAMP_FORMAT: &str = "%Y-%m-%dT%H:%M:%SZ";

/// The idle timer's next wait, armed from now.
pub(super) fn arm(round_every_real_seconds: u64) -> tokio::time::Sleep {
    tokio::time::sleep(Duration::from_secs(round_every_real_seconds))
}

/// Wakes the host every `round_every_real_seconds`. The first wait is `timer`.
/// Each restart from the host starts the wait again.
pub(super) async fn run(
    tx: Sender<Request>,
    mut restart: watch::Receiver<u64>,
    round_every_real_seconds: u64,
    timer: tokio::time::Sleep,
) {
    let mut timer = std::pin::pin!(timer);
    loop {
        tokio::select! {
            _ = &mut timer => {
                if tx.send(Request::Wake).is_err() {
                    break;
                }
            }
            changed = restart.changed() => {
                if changed.is_err() {
                    break;
                }
            }
        }
        timer
            .as_mut()
            .reset(tokio::time::Instant::now() + Duration::from_secs(round_every_real_seconds));
    }
}

pub(super) fn format_now() -> String {
    format_utc(Utc::now())
}

fn count_elapsed_secs(last_round_at: &str, now: DateTime<Utc>) -> Result<u64, Reason> {
    let last = parse_utc(last_round_at)?;
    Ok(u64::try_from((now - last).num_seconds()).unwrap_or(0))
}

fn parse_utc(text: &str) -> Result<DateTime<Utc>, Reason> {
    if text.len() != 20 {
        return Err(Reason::Schema);
    }
    NaiveDateTime::parse_from_str(text, STAMP_FORMAT)
        .map(|stamp| stamp.and_utc())
        .map_err(|_| Reason::Schema)
}

fn format_utc(now: DateTime<Utc>) -> String {
    now.format(STAMP_FORMAT).to_string()
}

/// Plays the idle rounds when the last round is an interval old.
/// Returns whether an idle round committed a checkpoint.
pub(super) fn play_if_due(session: &mut spookery_engine::Session) -> Result<bool, Reason> {
    let now = Utc::now();
    let elapsed = count_elapsed_secs(&session.world().last_round_at, now)?;
    if elapsed < session.budget().round_every_real_seconds {
        return Ok(false);
    }
    session.play_idle(&format_utc(now), elapsed / 3600)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_stamps_round_trip() {
        assert_eq!(parse_utc("1970-01-01T00:00:00Z").unwrap().timestamp(), 0);
        let docks = parse_utc("2026-01-01T00:00:00Z").unwrap();
        assert_eq!(docks.timestamp(), 1_767_225_600);
        assert_eq!(format_utc(docks), "2026-01-01T00:00:00Z");
    }
}
