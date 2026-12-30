use crate::api::logs_handler::{LogsQuery, params};
use axum::http::StatusCode;
use sakka_db::logs::{LogCategory, LogOrder, LogSeverity};

const NOW: i64 = 1_798_300_000_000;

fn q(value: &str) -> LogsQuery {
    LogsQuery {
        q: Some(value.into()),
        ..Default::default()
    }
}

fn assert_bad(query: LogsQuery, message: &str) {
    let error = params::parse(query, NOW).err().expect("query was accepted");
    assert_eq!(error.status(), StatusCode::BAD_REQUEST);
    assert_eq!(error.1, message);
}

#[test]
fn q_is_trimmed_and_limited_to_200_characters() {
    let parsed = params::parse(q("  tor  "), NOW).unwrap();
    assert_eq!(parsed.q.as_deref(), Some("tor"));
    assert_eq!(params::parse(q("   "), NOW).unwrap().q, None);
    assert!(params::parse(q(&"é".repeat(200)), NOW).is_ok());
    assert_bad(q(&"é".repeat(201)), "q must be at most 200 characters");
}

#[test]
fn days_must_be_one_of_the_four_windows() {
    for (days, expected) in [
        (None, 7),
        (Some(1), 1),
        (Some(7), 7),
        (Some(30), 30),
        (Some(90), 90),
    ] {
        let query = LogsQuery {
            days,
            ..Default::default()
        };
        assert_eq!(params::parse(query, NOW).unwrap().days, expected);
    }
    for days in [0, 2, 365] {
        assert_bad(
            LogsQuery {
                days: Some(days),
                ..Default::default()
            },
            "days must be 1, 7, 30 or 90",
        );
    }
}

#[test]
fn limit_is_clamped_to_1_and_100() {
    for (limit, expected) in [(None, 50), (Some(-1), 1), (Some(0), 1), (Some(500), 100)] {
        let query = LogsQuery {
            limit,
            ..Default::default()
        };
        assert_eq!(params::parse(query, NOW).unwrap().limit, expected);
    }
}

#[test]
fn severity_names_must_be_known_and_listed_once() {
    let query = |value: &str| LogsQuery {
        severity: Some(value.into()),
        ..Default::default()
    };
    assert_eq!(
        params::parse(query("error,notice"), NOW)
            .unwrap()
            .severities,
        [LogSeverity::Notice, LogSeverity::Error]
    );
    assert!(
        params::parse(LogsQuery::default(), NOW)
            .unwrap()
            .severities
            .is_empty()
    );
    for value in ["info,info", "fatal", "", "Error", "notice,", "info, notice"] {
        assert_bad(
            query(value),
            "severity must list info, notice, warning or error, each at most once",
        );
    }
}

#[test]
fn category_order_and_totals_take_their_wire_values() {
    for category in LogCategory::ALL {
        let parsed = params::parse(
            LogsQuery {
                category: Some(category.as_str().into()),
                order: Some("asc".into()),
                totals: Some("1".into()),
                ..Default::default()
            },
            NOW,
        )
        .unwrap();
        assert_eq!(parsed.category, Some(category));
        assert_eq!(parsed.order, LogOrder::Asc);
        assert!(parsed.totals);
    }
    let parsed = params::parse(LogsQuery::default(), NOW).unwrap();
    assert_eq!(parsed.category, None);
    assert_eq!(parsed.order, LogOrder::Desc);
    assert!(!parsed.totals);
    assert_bad(
        LogsQuery {
            category: Some("Audit".into()),
            ..Default::default()
        },
        "category must be audit, firewall, honeypot or encode",
    );
    assert_bad(
        LogsQuery {
            order: Some("up".into()),
            ..Default::default()
        },
        "order must be desc or asc",
    );
    assert_bad(
        LogsQuery {
            totals: Some("yes".into()),
            ..Default::default()
        },
        "totals must be 1",
    );
}

#[test]
fn the_first_failing_rule_answers() {
    assert_bad(
        LogsQuery {
            days: Some(2),
            ..q(&"a".repeat(201))
        },
        "q must be at most 200 characters",
    );
}

#[test]
fn a_nul_character_in_q_is_refused() {
    assert_bad(q("to\0r"), "q is not valid");
}
