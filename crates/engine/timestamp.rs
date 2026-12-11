//! `last_round_at` times: Unix seconds to and from RFC 3339 with whole seconds and `Z`.

use chrono::{DateTime, SecondsFormat};

use crate::Reason;

/// `timestamp_utc` as Unix seconds, when it is a time at or after the epoch in exactly the form
/// `format_utc` writes.
pub(crate) fn parse_utc(timestamp_utc: &str) -> Option<u64> {
    DateTime::parse_from_rfc3339(timestamp_utc)
        .ok()
        .and_then(|date_time| u64::try_from(date_time.timestamp()).ok())
        .filter(|&secs| format_utc(secs).as_deref() == Ok(timestamp_utc))
}

/// `unix_secs` as `last_round_at` stores it: RFC 3339 with whole seconds and `Z`, such as
/// `2026-01-01T00:00:00Z`. `OUT_OF_RANGE` when it is past the last time chrono can write.
pub(crate) fn format_utc(unix_secs: u64) -> Result<String, Reason> {
    let date_time = i64::try_from(unix_secs)
        .ok()
        .and_then(|secs| DateTime::from_timestamp(secs, 0))
        .ok_or(Reason::OutOfRange)?;
    Ok(date_time.to_rfc3339_opts(SecondsFormat::Secs, true))
}
