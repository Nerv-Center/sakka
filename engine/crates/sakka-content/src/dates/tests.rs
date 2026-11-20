use super::chrono_cases::{INSTANTS, LENIENT, RFC3339};
use super::*;
use proptest::prelude::*;

/// -9999-01-01T00:00:00Z and 10000-01-01T00:00:00Z: the civil range jiff can hold.
const FIRST_CIVIL_SECOND: i64 = -377_705_116_800;
const PAST_LAST_CIVIL_SECOND: i64 = 253_402_300_800;

#[test]
fn rfc3339_matches_chrono() {
    for (input, expected) in RFC3339 {
        let parsed = parse_rfc3339(input);
        let Some(expected) = expected else {
            assert!(
                parsed.is_err(),
                "{input:?} should be rejected, got {parsed:?}"
            );
            continue;
        };
        let parsed = parsed.unwrap_or_else(|_| panic!("{input:?} should parse"));
        assert_eq!(parsed.unix_parts(), expected.unix, "{input:?} unix_parts");
        assert_eq!(parsed.offset_seconds(), expected.offset, "{input:?} offset");
        assert_eq!(parsed.utc_year(), expected.utc_year, "{input:?} utc_year");
        assert_eq!(
            parsed.to_utc_nanos(),
            expected.utc_nanos,
            "{input:?} to_utc_nanos"
        );
        assert_eq!(parsed.to_rss(), expected.rss, "{input:?} to_rss");
        assert_eq!(
            parsed.local_date(),
            expected.local_date,
            "{input:?} local_date"
        );
    }
}

#[test]
fn lenient_matches_chrono() {
    for (input, expected) in LENIENT {
        // Dates outside jiff's civil range read as unavailable.
        let expected =
            expected.filter(|s| (FIRST_CIVIL_SECOND..PAST_LAST_CIVIL_SECOND).contains(s));
        assert_eq!(midnight_utc_lenient(input), expected, "{input:?}");
    }
}

#[test]
fn instant_printers_match_chrono() {
    for ((seconds, nanos), expected) in INSTANTS {
        let instant = i128::from(*seconds) * 1_000_000_000 + i128::from(*nanos);
        match (jiff::Timestamp::from_nanosecond(instant), expected) {
            (Ok(time), Some(expected)) => {
                assert_eq!(utc_rfc3339(time), expected.rfc3339, "{seconds}.{nanos}");
                assert_eq!(utc_nanos(time), expected.nanos, "{seconds}.{nanos}");
                if *nanos == 0 {
                    assert_eq!(utc_seconds_z(*seconds).as_deref(), Some(expected.seconds_z));
                    assert_eq!(
                        utc_seconds_rfc3339(*seconds).as_deref(),
                        Some(expected.rfc3339)
                    );
                }
            }
            // Instants outside jiff's range print as unavailable.
            (Err(_), _) if *nanos == 0 => {
                assert_eq!(utc_seconds_z(*seconds), None, "{seconds}");
                assert_eq!(utc_seconds_rfc3339(*seconds), None, "{seconds}");
            }
            (Err(_), _) => {}
            (Ok(_), None) => panic!("jiff holds {seconds}.{nanos} but chrono does not"),
        }
    }
}

#[test]
fn far_future_is_after_now() {
    assert!(
        parse_rfc3339("9999-12-31T00:00:00Z")
            .unwrap()
            .is_after(now())
    );
    assert!(
        !parse_rfc3339("1970-01-01T00:00:00Z")
            .unwrap()
            .is_after(now())
    );
}

#[test]
fn midnight_utc_matches_date_only_publication_dates() {
    let date = jiff::civil::date(2026, 10, 9);
    let parsed = Rfc3339::midnight_utc(date);
    assert_eq!(parsed, parse_rfc3339("2026-10-09T00:00:00Z").unwrap());
}

#[test]
fn now_helpers_agree() {
    let seconds = now().as_second();
    assert!((now_seconds() - seconds).abs() <= 2);
    assert!((now_millis() / 1000 - seconds).abs() <= 2);
}

#[test]
fn local_today_is_iso_date() {
    let today = local_today();
    assert_eq!(today.len(), 10, "{today}");
    assert!(
        parse_rfc3339(&format!("{today}T00:00:00Z")).is_ok(),
        "{today}"
    );
}

const MUTATION_CHARS: &[char] = &[
    '0', '9', '-', ':', '.', '+', 'T', 't', 'Z', 'z', ' ', '\u{2212}', '\u{a0}', '\u{3000}',
    '\u{e9}',
];

/// Replace, insert or delete one character of a table input.
fn mutate(input: &str, position: usize, replacement: char, operation: u8) -> String {
    let mut chars: Vec<char> = input.chars().collect();
    let at = if chars.is_empty() {
        0
    } else {
        position % (chars.len() + 1)
    };
    match operation {
        0 if at < chars.len() => chars[at] = replacement,
        1 => chars.insert(at, replacement),
        _ if at < chars.len() => {
            chars.remove(at);
        }
        _ => chars.push(replacement),
    }
    chars.into_iter().collect()
}

proptest! {
    #[test]
    fn is_after_matches_unix_parts(
        row in 0..RFC3339.len(),
        seconds in FIRST_CIVIL_SECOND..253_402_207_200i64,
        nanos in 0u32..1_000_000_000,
    ) {
        if let Ok(parsed) = parse_rfc3339(RFC3339[row].0) {
            let now = jiff::Timestamp::from_nanosecond(
                i128::from(seconds) * 1_000_000_000 + i128::from(nanos),
            ).unwrap();
            prop_assert_eq!(parsed.is_after(now), parsed.unix_parts() > (seconds, nanos));
        }
    }

    #[test]
    fn never_panics_on_any_text(text in "\\PC*") {
        let _ = parse_rfc3339(&text);
        let _ = midnight_utc_lenient(&text);
    }

    #[test]
    fn never_panics_on_mutated_inputs(
        row in 0..RFC3339.len(),
        position in 0usize..64,
        replacement in prop::sample::select(MUTATION_CHARS),
        operation in 0u8..3,
    ) {
        let text = mutate(RFC3339[row].0, position, replacement, operation);
        if let Ok(parsed) = parse_rfc3339(&text) {
            let _ = (parsed.to_utc_nanos(), parsed.to_rss(), parsed.local_date());
        }
        let _ = midnight_utc_lenient(&text);
    }
}
