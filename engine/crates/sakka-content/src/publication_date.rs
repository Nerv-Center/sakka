//! Publication dates with optional time and timezone precision.
//! Calendar labels preserve the authored offset; ordering compares instants.
//! Date-only content remains valid and sorts at midnight UTC.
use jiff::civil::Date;

use crate::dates::{self, Rfc3339};

pub fn parse(value: &str) -> Option<Rfc3339> {
    if !value.is_ascii() || value.len() > 35 {
        return None;
    }
    if value.len() == 10 {
        return date_only(value).map(Rfc3339::midnight_utc);
    }
    if value.as_bytes().get(10) != Some(&b'T') {
        return None;
    }
    dates::parse_rfc3339(value).ok()
}

/// A strict `YYYY-MM-DD`: four-digit year, two-digit month and day.
fn date_only(value: &str) -> Option<Date> {
    let [y0, y1, y2, y3, b'-', m0, m1, b'-', d0, d1] = *value.as_bytes() else {
        return None;
    };
    let number = |digits: &[u8]| {
        digits.iter().try_fold(0i16, |total, &digit| {
            digit
                .is_ascii_digit()
                .then(|| total * 10 + i16::from(digit - b'0'))
        })
    };
    let year = number(&[y0, y1, y2, y3])?;
    let month = i8::try_from(number(&[m0, m1])?).ok()?;
    let day = i8::try_from(number(&[d0, d1])?).ok()?;
    Date::new(year, month, day).ok()
}

pub fn sort_key(value: &str) -> (i64, u32) {
    parse(value)
        .map(|date| date.unix_parts())
        .unwrap_or((i64::MIN, 0))
}

/// Canonical text for the existing indexed SQL date column, not source metadata.
pub fn index_value(value: &str) -> String {
    if value.len() == 10 {
        return value.to_owned();
    }
    parse(value)
        .map(|date| date.to_utc_nanos())
        .unwrap_or_else(|| value.to_owned())
}

pub fn serialize_calendar<S: serde::Serializer>(
    value: &str,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match parse(value) {
        Some(date) => serializer.serialize_str(&date.local_date()),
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
    fn publication_functions_match_chrono() {
        for (input, expected) in crate::dates::chrono_cases::PUBLICATION {
            assert_eq!(sort_key(input), expected.sort_key, "{input:?} sort_key");
            assert_eq!(
                index_value(input),
                expected.index_value,
                "{input:?} index_value"
            );
            let calendar = serialize_calendar(input, serde_json::value::Serializer).unwrap();
            assert_eq!(calendar, expected.calendar, "{input:?} calendar");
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

    /// posts::sync reindexes a row when index_value of its stored date
    /// differs from the stored date, so the output must map to itself.
    #[test]
    fn index_value_returns_its_own_output_unchanged() {
        for (input, _) in crate::dates::chrono_cases::PUBLICATION {
            let once = index_value(input);
            assert_eq!(index_value(&once), once, "{input:?}");
        }
    }

    proptest::proptest! {
        #[test]
        fn index_value_is_idempotent_on_any_text(text in r"\PC*") {
            let once = index_value(&text);
            proptest::prop_assert_eq!(index_value(&once), once);
        }

        #[test]
        fn index_value_is_idempotent_on_timestamps(
            text in r"[0-9]{4}-[01][0-9]-[0-3][0-9][Tt ][0-2][0-9]:[0-5][0-9]:[0-6][0-9](\.[0-9]{1,12})?(Z|z|[+-][0-2][0-9]:[0-5][0-9])"
        ) {
            let once = index_value(&text);
            proptest::prop_assert_eq!(index_value(&once), once);
        }
    }
}
