//! The text form of `last_round_at`: a UTC time in RFC 3339 as the 20 characters
//! `YYYY-MM-DDTHH:MM:SSZ`, read and written as seconds since the Unix epoch.

use chrono::{DateTime, SecondsFormat};

use crate::Reason;

/// The seconds since the Unix epoch that `text` names. `SCHEMA` when it names a time before the
/// epoch, or is not exactly what `format_utc` writes for that time, so an offset, fractional
/// seconds or a lowercase letter are refused.
pub(crate) fn parse_utc(text: &str) -> Result<u64, Reason> {
    let date_time = DateTime::parse_from_rfc3339(text).map_err(|_| Reason::Schema)?;
    let unix_secs = u64::try_from(date_time.timestamp()).map_err(|_| Reason::Schema)?;
    if format_utc(unix_secs).as_deref() != Ok(text) {
        return Err(Reason::Schema);
    }
    Ok(unix_secs)
}

/// `unix_secs` in RFC 3339 with whole seconds and `Z`. `OUT_OF_RANGE` when it is past the last
/// time chrono can write.
pub(crate) fn format_utc(unix_secs: u64) -> Result<String, Reason> {
    let date_time = i64::try_from(unix_secs)
        .ok()
        .and_then(|secs| DateTime::from_timestamp(secs, 0))
        .ok_or(Reason::OutOfRange)?;
    Ok(date_time.to_rfc3339_opts(SecondsFormat::Secs, true))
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

    #[test]
    fn utc_stamps_in_another_form_are_refused() {
        for text in [
            "2026-01-01t00:00:00z",
            "2026-01-01 00:00:00Z",
            "2026-01-01T00:00:00+00:00",
            "2026-01-01T00:00:00.5Z",
            "1969-12-31T23:59:59Z",
        ] {
            assert_eq!(parse_utc(text), Err(Reason::Schema), "{text}");
        }
    }
}
