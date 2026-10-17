//! Publication dates with optional time and timezone precision.
//! Calendar labels preserve the authored offset; ordering compares instants.
//! Date-only content remains valid and sorts at midnight UTC.
use chrono::{DateTime, FixedOffset, NaiveDate, SecondsFormat};

pub fn parse(value: &str) -> Option<DateTime<FixedOffset>> {
    if !value.is_ascii() || value.len() > 35 {
        return None;
    }
    if value.len() == 10 {
        let day = NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()?;
        if day.format("%Y-%m-%d").to_string() != value {
            return None;
        }
        return Some(day.and_hms_opt(0, 0, 0)?.and_utc().fixed_offset());
    }
    if value.as_bytes().get(10) != Some(&b'T') {
        return None;
    }
    DateTime::parse_from_rfc3339(value).ok()
}

pub fn sort_key(value: &str) -> (i64, u32) {
    parse(value)
        .map(|date| (date.timestamp(), date.timestamp_subsec_nanos()))
        .unwrap_or((i64::MIN, 0))
}

/// Canonical text for the existing indexed SQL date column, not source metadata.
pub fn index_value(value: &str) -> String {
    if value.len() == 10 {
        return value.to_owned();
    }
    parse(value)
        .map(|date| date.to_utc().to_rfc3339_opts(SecondsFormat::Nanos, true))
        .unwrap_or_else(|| value.to_owned())
}

pub fn serialize_calendar<S: serde::Serializer>(
    value: &str,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match parse(value) {
        Some(date) => serializer.serialize_str(&date.format("%Y-%m-%d").to_string()),
        None => serializer.serialize_str(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_time_accepts_only_dates_and_zoned_timestamps() {
        for valid in [
            "2026-10-09",
            "2026-10-09T07:00:53+09:00",
            "2026-10-09T07:00:53.123456789Z",
        ] {
            assert!(parse(valid).is_some(), "{valid}");
        }
        for invalid in [
            "",
            "2026-2-3",
            "2026-02-30",
            "2026-10-09T07:00",
            "2026-10-09T07:00:53",
            "2026-10-09T25:00:00Z",
            "2026-10-09\n",
            "garbage",
        ] {
            assert!(parse(invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn publication_time_index_keys_preserve_precision_and_legacy_dates() {
        assert_eq!(index_value("2026-10-09"), "2026-10-09");
        assert_eq!(
            index_value("2026-10-09T07:00:53.123+09:00"),
            "2026-10-08T22:00:53.123000000Z"
        );
        assert!(sort_key("2026-01-01T23:00:53-01:00") > sort_key("2026-01-02T02:00:00+09:00"));
        assert_eq!(sort_key("2026-10-09"), sort_key("2026-10-09T00:00:00Z"));
    }
}
