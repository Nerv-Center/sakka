mod audit;
mod encode;
mod firewall;
mod honeypot;
mod indexes;
mod isolation;

use super::severity::*;
use super::*;

/// Count work on the fixture's single connection in hundreds of SQLite VM steps.
#[cfg(feature = "sqlite")]
async fn count_steps(pool: &Pool) -> impl Fn() -> usize {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let steps = Arc::new(AtomicUsize::new(0));
    let counter = steps.clone();
    pool.acquire()
        .await
        .unwrap()
        .lock_handle()
        .await
        .unwrap()
        .set_progress_handler(100, move || {
            counter.fetch_add(1, Ordering::Relaxed);
            true
        });
    move || steps.swap(0, Ordering::Relaxed)
}

#[test]
fn bounds_on_stored_columns_round_toward_the_bound() {
    let s = AT_PER_SECOND;
    assert_eq!(
        (
            at_most(2 * s, s),
            below(2 * s, s),
            at_least(2 * s, s),
            above(2 * s, s)
        ),
        (2, 1, 2, 3)
    );
    assert_eq!(
        (
            at_most(2 * s + 1, s),
            below(2 * s + 1, s),
            at_least(2 * s + 1, s),
            above(2 * s + 1, s)
        ),
        (2, 2, 3, 3)
    );
    assert_eq!(
        (at_most(-1, s), below(-1, s), at_least(-1, s), above(-1, s)),
        (-1, -1, 0, 0)
    );
    assert_eq!(
        (at_most(5, 1), below(5, 1), at_least(5, 1), above(5, 1)),
        (5, 4, 5, 6)
    );
    assert_eq!(
        (below(i64::MIN, 1), above(i64::MAX, 1)),
        (i64::MIN, i64::MAX)
    );
}

#[test]
fn key_time_and_milliseconds_convert_both_ways() {
    assert_eq!(at_to_ms(ms_to_at(1_798_300_920_123)), 1_798_300_920_123);
    assert_eq!(at_to_ms(ms_to_at(7) + 999), 7);
}

#[test]
fn keys_sort_by_time_then_source_then_row() {
    let key = |at, category, row| LogKey { at, category, row };
    let mut keys = vec![
        key(2, LogCategory::Audit, RowKey::Id(1)),
        key(1, LogCategory::Encode, RowKey::Id(9)),
        key(2, LogCategory::Honeypot, RowKey::Ip("b".into())),
        key(2, LogCategory::Honeypot, RowKey::Ip("a".into())),
    ];
    keys.sort();
    assert_eq!(
        keys.iter().map(|k| (k.at, k.category)).collect::<Vec<_>>(),
        [
            (1, LogCategory::Encode),
            (2, LogCategory::Audit),
            (2, LogCategory::Honeypot),
            (2, LogCategory::Honeypot)
        ]
    );
    assert_eq!(keys[2].row, RowKey::Ip("a".into()));
}

#[test]
fn like_pattern_escapes_wildcards_and_backslash() {
    assert_eq!(like_pattern(r"50%_a\b"), r"%50\%\_a\\b%");
    assert_eq!(like_pattern("Tor"), "%Tor%");
}

#[test]
fn wire_names_parse_exactly() {
    assert_eq!(LogCategory::parse("honeypot"), Some(LogCategory::Honeypot));
    assert_eq!(LogCategory::parse("Honeypot"), None);
    assert_eq!(LogSeverity::parse("notice"), Some(LogSeverity::Notice));
    assert_eq!(LogOrder::parse("asc"), Some(LogOrder::Asc));
    assert_eq!(
        serde_json::to_string(&LogCategory::Encode).unwrap(),
        "\"encode\""
    );
}

#[test]
fn firewall_severity_follows_the_reason() {
    for (reason, severity) in [
        ("tor", LogSeverity::Error),
        ("reputation", LogSeverity::Error),
        ("geo", LogSeverity::Notice),
        ("vpn", LogSeverity::Warning),
        ("rate", LogSeverity::Warning),
        ("", LogSeverity::Warning),
    ] {
        assert_eq!(of_firewall(reason), severity, "{reason}");
    }
}

#[test]
fn encode_severity_follows_the_status() {
    assert_eq!(of_encode_status("done"), Some(LogSeverity::Info));
    assert_eq!(of_encode_status("canceled"), Some(LogSeverity::Notice));
    assert_eq!(of_encode_status("failed"), Some(LogSeverity::Error));
    assert_eq!(of_encode_status("pending"), None);
    assert_eq!(of_encode_status("processing"), None);
}

#[test]
fn a_severity_filter_skips_sources_it_cannot_match() {
    assert!(!may_match(LogCategory::Audit, &[LogSeverity::Error]));
    assert!(may_match(LogCategory::Honeypot, &[LogSeverity::Warning]));
    assert!(!may_match(LogCategory::Encode, &[LogSeverity::Warning]));
    assert!(may_match(LogCategory::Firewall, &[LogSeverity::Notice]));
    assert!(LogCategory::ALL.iter().all(|c| may_match(*c, &[])));
    assert_eq!(
        encode_statuses(&[LogSeverity::Error, LogSeverity::Info]),
        ["done", "failed"]
    );
    assert_eq!(encode_statuses(&[]), ["done", "canceled", "failed"]);
}

#[tokio::test]
async fn the_reader_reads_the_newest_audit_id() {
    let pool = crate::test_support::pool().await;
    use crate::test_support::logs::{AuditSeed, audit_row};
    audit_row(
        &pool,
        AuditSeed {
            action: "a",
            created_at: 1,
            ..Default::default()
        },
    )
    .await;
    let second = audit_row(
        &pool,
        AuditSeed {
            action: "b",
            created_at: 2,
            ..Default::default()
        },
    )
    .await;
    let mut reader = LogReader::begin(&pool).await.unwrap();
    assert_eq!(reader.audit_max_id().await.unwrap(), second);
    reader.finish().await.unwrap();
}

#[cfg(feature = "postgres")]
#[tokio::test]
async fn the_reader_runs_read_only_without_jit() {
    let pool = crate::test_support::pool().await;
    let mut reader = LogReader::begin(&pool).await.unwrap();
    let jit: String = sqlx::query_scalar("SHOW jit")
        .fetch_one(reader.connection())
        .await
        .unwrap();
    assert_eq!(jit, "off");
    let write = sqlx::query("DELETE FROM audit_log")
        .execute(reader.connection())
        .await
        .unwrap_err();
    assert!(
        write.to_string().contains("read-only transaction"),
        "{write}"
    );
    reader.finish().await.unwrap();
}
