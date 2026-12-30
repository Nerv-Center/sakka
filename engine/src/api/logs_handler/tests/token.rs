use axum::http::StatusCode;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use sakka_db::logs::{
    AT_PER_SECOND, LogCategory, LogKey, LogOrder, LogSeverity, RowKey, column_unit,
};
use serde_json::{Value, json};

use crate::api::errors::ApiError;
use crate::api::logs_handler::{
    LogsQuery, params,
    token::{ListToken, decode_cursor, decode_list, encode_cursor, encode_list, params_hash},
};

const NOW: i64 = 1_798_300_000_000;
const HASH: &str = "0123456789abcdef";

fn json_token(json: Value) -> String {
    URL_SAFE_NO_PAD.encode(json.to_string())
}

fn list_without_failures() -> ListToken {
    ListToken {
        until_ms: NOW,
        audit_max_id: 17,
        skip: vec![],
    }
}

fn assert_bad(error: ApiError, message: &str) {
    assert_eq!(error.status(), StatusCode::BAD_REQUEST);
    assert_eq!(error.1, message);
}

#[test]
fn list_round_trips_and_omits_an_empty_skip() {
    let mut list = list_without_failures();
    let text = encode_list(&list);
    assert_eq!(decode_list(&text, NOW).unwrap(), list);
    let json: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(&text).unwrap()).unwrap();
    assert!(json.get("skip").is_none());
    list.skip = vec![LogCategory::Firewall, LogCategory::Encode];
    assert_eq!(decode_list(&encode_list(&list), NOW).unwrap(), list);
}

#[test]
fn a_bad_list_is_refused() {
    for text in [
        "a".repeat(513),
        "not base64!".into(),
        json_token(json!([])),
        json_token(json!([NOW, 1])),
        json_token(json!({"until_ms": -1, "audit_max_id": 1})),
        json_token(json!({"until_ms": NOW, "audit_max_id": -1})),
        json_token(json!({"until_ms": NOW, "audit_max_id": 1, "extra": true})),
        json_token(json!({"until_ms": NOW + 60_001, "audit_max_id": 1})),
        json_token(json!({"until_ms": NOW, "audit_max_id": 1, "skip": ["firewall", "firewall"]})),
    ] {
        assert_bad(decode_list(&text, NOW).unwrap_err(), "list is not valid");
    }
    let edge = json_token(json!({"until_ms": NOW + 60_000, "audit_max_id": 1}));
    assert_eq!(decode_list(&edge, NOW).unwrap().until_ms, NOW + 60_000);
}

#[test]
fn cursor_round_trips_in_each_sources_time_unit() {
    let list = list_without_failures();
    for category in LogCategory::ALL {
        let key = LogKey {
            at: 17 * column_unit(category),
            category,
            row: match category {
                LogCategory::Honeypot => RowKey::Ip("2001:DB8::9".into()),
                _ => RowKey::Id(42),
            },
        };
        let text = encode_cursor(&key, HASH, &list.skip);
        assert_eq!(decode_cursor(&text, &list, |_| HASH.into()).unwrap(), key);
        let json: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(&text).unwrap()).unwrap();
        assert_eq!(json["rank"], category as u8);
        assert!(json.get("skip").is_none());
    }
}

#[test]
fn a_bad_cursor_is_refused() {
    for text in [
        "a".repeat(513),
        "not base64!".into(),
        json_token(json!([0, 0, 1, HASH])),
        json_token(json!({"at": 0, "rank": 4, "key": 1, "hash": HASH})),
        json_token(json!({"at": 0, "rank": 2, "key": 1, "hash": HASH})),
        json_token(json!({"at": 0, "rank": 0, "key": "1", "hash": HASH})),
        json_token(json!({"at": AT_PER_SECOND + 1, "rank": 0, "key": 1, "hash": HASH})),
        json_token(json!({"at": 0, "rank": 1, "key": 1, "hash": HASH, "extra": true})),
        json_token(json!({"at": 0, "rank": 1, "key": 1, "hash": HASH, "skip": ["audit", "audit"]})),
    ] {
        assert_bad(
            decode_cursor(&text, &list_without_failures(), |_| HASH.into()).unwrap_err(),
            "cursor is not valid",
        );
    }
    assert_bad(
        params::parse(
            LogsQuery {
                cursor: Some("invalid".into()),
                ..Default::default()
            },
            NOW,
        )
        .err()
        .expect("cursor was accepted without a list"),
        "cursor needs its list",
    );
}

#[test]
fn cursor_must_match_the_list_filters() {
    let list = encode_list(&list_without_failures());
    let key = LogKey {
        at: NOW * 1_000,
        category: LogCategory::Audit,
        row: RowKey::Id(7),
    };
    let cursor = encode_cursor(
        &key,
        &params_hash(&list, 7, None, &[], Some("a"), LogOrder::Desc),
        &[],
    );
    let query = |q: &str| LogsQuery {
        list: Some(list.clone()),
        q: Some(q.into()),
        cursor: Some(cursor.clone()),
        limit: Some(3),
        totals: Some("1".into()),
        ..Default::default()
    };
    assert_eq!(params::parse(query(" a "), NOW).unwrap().cursor, Some(key));
    assert_bad(
        params::parse(query("b"), NOW)
            .err()
            .expect("cursor was accepted with a different search"),
        "cursor belongs to other filters",
    );
}

#[test]
fn earlier_cursors_can_use_the_latest_list_after_more_sources_fail() {
    let mut list = list_without_failures();
    let key = LogKey {
        at: NOW * 1_000,
        category: LogCategory::Audit,
        row: RowKey::Id(7),
    };
    let first_cursor = cursor_for_list(&key, &list);
    list.skip.push(LogCategory::Firewall);
    let second_cursor = cursor_for_list(&key, &list);
    list.skip.insert(0, LogCategory::Honeypot);

    for cursor in [first_cursor, second_cursor] {
        let query = LogsQuery {
            list: Some(encode_list(&list)),
            cursor: Some(cursor),
            ..Default::default()
        };
        let parsed = params::parse(query, NOW).unwrap();
        assert_eq!(parsed.cursor.as_ref(), Some(&key));
        assert_eq!(parsed.list.unwrap().1, list);
    }
}

#[test]
fn earlier_cursors_cannot_change_the_bounds_filters_or_reinclude_a_skipped_source() {
    let original = ListToken {
        until_ms: NOW,
        audit_max_id: 17,
        skip: vec![LogCategory::Firewall],
    };
    let key = LogKey {
        at: NOW * 1_000,
        category: LogCategory::Audit,
        row: RowKey::Id(7),
    };
    let cursor = cursor_for_list(&key, &original);
    let mut expanded = original.clone();
    expanded.skip.push(LogCategory::Encode);
    let changed = [
        (
            ListToken {
                skip: vec![],
                ..original.clone()
            },
            7,
        ),
        (
            ListToken {
                skip: vec![LogCategory::Encode],
                ..original.clone()
            },
            7,
        ),
        (
            ListToken {
                until_ms: NOW + 1,
                ..expanded.clone()
            },
            7,
        ),
        (
            ListToken {
                audit_max_id: 18,
                ..expanded.clone()
            },
            7,
        ),
        (expanded, 30),
    ];
    for (list, days) in changed {
        let query = LogsQuery {
            list: Some(encode_list(&list)),
            cursor: Some(cursor.clone()),
            days: Some(days),
            ..Default::default()
        };
        assert_bad(
            params::parse(query, NOW)
                .err()
                .expect("cursor was accepted with a changed list or window"),
            "cursor belongs to other filters",
        );
    }
}

fn cursor_for_list(key: &LogKey, list: &ListToken) -> String {
    let hash = params_hash(&encode_list(list), 7, None, &[], None, LogOrder::Desc);
    encode_cursor(key, &hash, &list.skip)
}

#[test]
fn the_hash_covers_every_filter() {
    let base = params_hash("list", 7, None, &[], None, LogOrder::Desc);
    assert_eq!(base.len(), 16);
    assert!(
        base.bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    );
    for hash in [
        params_hash("other", 7, None, &[], None, LogOrder::Desc),
        params_hash("list", 30, None, &[], None, LogOrder::Desc),
        params_hash(
            "list",
            7,
            Some(LogCategory::Audit),
            &[],
            None,
            LogOrder::Desc,
        ),
        params_hash("list", 7, None, &[LogSeverity::Info], None, LogOrder::Desc),
        params_hash("list", 7, None, &[], Some("tor"), LogOrder::Desc),
        params_hash("list", 7, None, &[], None, LogOrder::Asc),
    ] {
        assert_ne!(hash, base);
    }
    let hash_severities =
        |severities| params_hash("list", 7, None, severities, None, LogOrder::Desc);
    assert_eq!(
        hash_severities(&[LogSeverity::Error, LogSeverity::Notice]),
        hash_severities(&[LogSeverity::Notice, LogSeverity::Error])
    );
}

#[test]
fn a_nul_character_in_a_token_is_refused() {
    for (ip, hash) in [("192.0.2.1\0", HASH), ("192.0.2.1", "0123456789abcde\0")] {
        let cursor = json_token(json!({"at": 0, "rank": 2, "key": ip, "hash": hash}));
        assert_bad(
            decode_cursor(&cursor, &list_without_failures(), |_| hash.into())
                .err()
                .expect("a cursor with a NUL character was accepted"),
            "cursor is not valid",
        );
    }
    let list = json_token(json!({"until_ms": NOW, "audit_max_id": 1, "skip": ["audit\0"]}));
    assert_bad(decode_list(&list, NOW).unwrap_err(), "list is not valid");
}
