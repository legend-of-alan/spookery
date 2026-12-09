//! The text form of `last_round_at`: a UTC time as the 20 characters `YYYY-MM-DDTHH:MM:SSZ`,
//! read and written as seconds since the Unix epoch.

use chrono::{DateTime, NaiveDateTime};

use crate::Reason;

const FORMAT: &str = "%Y-%m-%dT%H:%M:%SZ";

/// The seconds since the Unix epoch that `text` names. `SCHEMA` when it is not 20 characters
/// in `FORMAT`, or names a time before the epoch.
pub(crate) fn parse_utc(text: &str) -> Result<u64, Reason> {
    if text.len() != 20 {
        return Err(Reason::Schema);
    }
    let date_time = NaiveDateTime::parse_from_str(text, FORMAT).map_err(|_| Reason::Schema)?;
    u64::try_from(date_time.and_utc().timestamp()).map_err(|_| Reason::Schema)
}

/// `unix_secs` in `FORMAT`. `OUT_OF_RANGE` when it is past the last time chrono can write.
pub(crate) fn format_utc(unix_secs: u64) -> Result<String, Reason> {
    let date_time = i64::try_from(unix_secs)
        .ok()
        .and_then(|secs| DateTime::from_timestamp(secs, 0))
        .ok_or(Reason::OutOfRange)?;
    Ok(date_time.format(FORMAT).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_stamps_round_trip() {
        assert_eq!(parse_utc("1970-01-01T00:00:00Z"), Ok(0));
        assert_eq!(parse_utc("2026-01-01T00:00:00Z"), Ok(1_767_225_600));
        assert_eq!(format_utc(1_767_225_600).unwrap(), "2026-01-01T00:00:00Z");
    }
}
