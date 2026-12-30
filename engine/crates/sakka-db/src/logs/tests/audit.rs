//! Audit rows must keep their access checks in both the list and the total.
use crate::Pool;
use crate::logs::{
    AT_PER_SECOND, LogCategory, LogFilter, LogKey, LogOrder, LogPage, LogReader, LogSeverity,
    RowKey,
};
use crate::test_support::logs::{AuditSeed, audit_row};

const T: i64 = 1_798_300_000;

fn filter(max: i64) -> LogFilter<'static> {
    LogFilter {
        until_ms: T * 1000 + 500,
        since_ms: Some((T - 86_400) * 1000 + 500),
        audit_max_id: max,
        severities: &[],
        search: None,
    }
}

async fn insert(pool: &Pool, created_at: i64, scope_key: &str) -> i64 {
    audit_row(
        pool,
        AuditSeed {
            action: "audit.test",
            created_at,
            scope_key,
            ..Default::default()
        },
    )
    .await
}

async fn page(
    reader: &mut LogReader,
    actor: i64,
    filter: LogFilter<'_>,
    order: LogOrder,
    after: Option<&LogKey>,
    limit: i64,
) -> Vec<i64> {
    let rows = reader
        .audit_page(
            actor,
            &LogPage {
                filter,
                order,
                after,
                limit,
            },
        )
        .await
        .unwrap();
    for row in &rows {
        assert_eq!(row.severity, LogSeverity::Info);
        assert_eq!(
            row.key,
            LogKey {
                at: row.row.created_at * AT_PER_SECOND,
                category: LogCategory::Audit,
                row: RowKey::Id(row.row.id)
            }
        );
    }
    rows.into_iter().map(|row| row.row.id).collect()
}

fn key(time: i64, id: i64) -> LogKey {
    LogKey {
        at: time * AT_PER_SECOND,
        category: LogCategory::Audit,
        row: RowKey::Id(id),
    }
}

/// Count work done by SQLite, independent of CPU speed or other builds.
#[cfg(feature = "sqlite")]
#[tokio::test]
async fn a_deep_page_seeks_to_the_cursor_instead_of_scanning_earlier_pages() {
    let pool = crate::test_support::pool().await;
    sqlx::query(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<10000)
        INSERT INTO audit_log(action, created_at, scope_key)
        SELECT 'audit.test', $1 - i, '' FROM n",
    )
    .bind(T)
    .execute(&pool)
    .await
    .unwrap();
    let take_steps = super::count_steps(&pool).await;
    let mut reader = LogReader::begin(&pool).await.unwrap();
    let r = &mut reader;
    for (order, near, far) in [(LogOrder::Desc, 100, 9900), (LogOrder::Asc, 9900, 100)] {
        let mut work = Vec::new();
        for offset in [near, far] {
            let rows = page(
                r,
                7,
                filter(10000),
                order,
                Some(&key(T - offset, offset)),
                50,
            )
            .await;
            assert_eq!(rows.len(), 50);
            work.push(take_steps());
        }
        eprintln!("{order:?} near and far page work in hundreds of SQLite VM steps: {work:?}");
        assert!(
            work[0] > 0 && work[1] < work[0] * 3,
            "{order:?} per 100 VM steps, near and far {work:?}"
        );
    }
    reader.finish().await.unwrap();
}

#[tokio::test]
async fn audit_pages_follow_the_key_in_both_orders() {
    let pool = crate::test_support::pool().await;
    let a = insert(&pool, T - 2, "").await;
    let b = insert(&pool, T - 2, "").await;
    let c = insert(&pool, T - 1, "").await;
    let d = insert(&pool, T, "").await;
    let mut reader = LogReader::begin(&pool).await.unwrap();
    let r = &mut reader;
    let f = filter(d);
    use LogOrder::{Asc, Desc};
    assert_eq!(page(r, 7, f, Desc, None, 2).await, [d, c]);
    assert_eq!(page(r, 7, f, Desc, Some(&key(T - 1, c)), 2).await, [b, a]);
    assert_eq!(page(r, 7, f, Desc, Some(&key(T - 2, b)), 2).await, [a]);
    assert_eq!(page(r, 7, f, Asc, None, 3).await, [a, b, c]);
    assert_eq!(page(r, 7, f, Asc, Some(&key(T - 1, c)), 3).await, [d]);
    assert_eq!(page(r, 7, f, Asc, Some(&key(T - 2, a)), 1).await, [b]);
    reader.finish().await.unwrap();
}

#[tokio::test]
async fn audit_rows_outside_the_list_bounds_are_left_out() {
    let pool = crate::test_support::pool().await;
    insert(&pool, T - 86_400, "").await;
    let a = insert(&pool, T - 86_399, "").await;
    let b = insert(&pool, T, "").await;
    insert(&pool, T, "").await;
    insert(&pool, T - 5, "").await;
    let mut reader = LogReader::begin(&pool).await.unwrap();
    let r = &mut reader;
    assert_eq!(page(r, 7, filter(b), LogOrder::Asc, None, 8).await, [a, b]);
    assert_eq!(page(r, 7, filter(b), LogOrder::Desc, None, 8).await, [b, a]);
    assert_eq!(r.audit_count(7, &filter(b)).await.unwrap(), 2);
    reader.finish().await.unwrap();
}

#[tokio::test]
async fn a_cursor_outside_the_window_cannot_expand_it() {
    let pool = crate::test_support::pool().await;
    let before = insert(&pool, T - 86_402, "").await;
    let within = insert(&pool, T, "").await;
    let later = insert(&pool, T + 4, "").await;
    let mut reader = LogReader::begin(&pool).await.unwrap();
    let r = &mut reader;
    for (order, at) in [(LogOrder::Asc, T - 86_403), (LogOrder::Desc, T + 5)] {
        let mut cursor = key(at, before);
        for category in [LogCategory::Audit, LogCategory::Firewall] {
            cursor.category = category;
            assert_eq!(
                page(r, 7, filter(later), order, Some(&cursor), 10).await,
                [within]
            );
        }
    }
    reader.finish().await.unwrap();
}

#[tokio::test]
async fn a_cursor_from_another_source_splits_equal_times_by_rank() {
    let pool = crate::test_support::pool().await;
    let a = insert(&pool, T, "").await;
    let mut reader = LogReader::begin(&pool).await.unwrap();
    let r = &mut reader;
    use LogOrder::{Asc, Desc};
    for (delta, category, order, expected) in [
        (0, LogCategory::Encode, Desc, vec![a]),
        (0, LogCategory::Firewall, Asc, vec![]),
        (500, LogCategory::Firewall, Desc, vec![a]),
        (-500, LogCategory::Firewall, Asc, vec![a]),
    ] {
        let cursor = LogKey {
            at: T * AT_PER_SECOND + delta,
            category,
            row: RowKey::Id(1),
        };
        assert_eq!(
            page(r, 7, filter(a), order, Some(&cursor), 1).await,
            expected
        );
    }
    reader.finish().await.unwrap();
}

#[tokio::test]
async fn audit_search_matches_the_listed_columns_and_literal_wildcards() {
    let pool = crate::test_support::pool().await;
    let seed = || AuditSeed {
        action: "audit.test",
        created_at: T,
        ..Default::default()
    };
    let mut ids = Vec::new();
    for item in [
        AuditSeed {
            resource_id: Some("blog/50%_off"),
            ..seed()
        },
        AuditSeed {
            resource_id: Some("blog/50x_off"),
            ..seed()
        },
        AuditSeed {
            username: Some("Mira"),
            ..seed()
        },
        AuditSeed {
            ip_addr: Some("192.0.2.10"),
            ..seed()
        },
        AuditSeed {
            resource_type: Some("media"),
            ..seed()
        },
        AuditSeed {
            detail: Some(r"a\b"),
            ..seed()
        },
        AuditSeed {
            action: "zz.only",
            ..seed()
        },
        AuditSeed {
            resource_id: Some("blog/50%Xoff"),
            ..seed()
        },
    ] {
        ids.push(audit_row(&pool, item).await);
    }
    let mut reader = LogReader::begin(&pool).await.unwrap();
    let r = &mut reader;
    for (term, index) in [
        ("50%_", 0),
        ("MIRA", 2),
        ("192.0.2", 3),
        ("media", 4),
        (r"a\b", 5),
        ("ZZ.ONLY", 6),
    ] {
        let f = LogFilter {
            search: Some(term),
            ..filter(ids[7])
        };
        assert_eq!(page(r, 7, f, LogOrder::Desc, None, 10).await, [ids[index]]);
        assert_eq!(r.audit_count(7, &f).await.unwrap(), 1);
    }
    reader.finish().await.unwrap();
}

#[tokio::test]
async fn audit_count_adds_instance_rows_to_checked_rows() {
    let pool = crate::test_support::pool().await;
    for scope in ["", "", "", "*", "*", "user:7"] {
        insert(&pool, T, scope).await;
    }
    let mut reader = LogReader::begin(&pool).await.unwrap();
    let r = &mut reader;
    let f = filter(r.audit_max_id(7).await.unwrap());
    for (actor, expected) in [(7, 4), (8, 3)] {
        assert_eq!(r.audit_count(actor, &f).await.unwrap(), expected);
        assert_eq!(
            page(r, actor, f, LogOrder::Desc, None, 10).await.len(),
            expected as usize
        );
    }
    reader.finish().await.unwrap();
}

#[tokio::test]
async fn audit_reads_nothing_for_a_severity_it_cannot_have() {
    let pool = crate::test_support::pool().await;
    let f = LogFilter {
        severities: &[LogSeverity::Error],
        ..filter(insert(&pool, T, "").await)
    };
    let mut reader = LogReader::begin(&pool).await.unwrap();
    let r = &mut reader;
    assert!(page(r, 7, f, LogOrder::Asc, None, 1).await.is_empty());
    assert_eq!(r.audit_count(7, &f).await.unwrap(), 0);
    reader.finish().await.unwrap();
}

#[tokio::test]
async fn the_audit_bound_is_the_newest_event_the_actor_may_see() {
    let pool = crate::test_support::pool().await;
    let mut reader = LogReader::begin(&pool).await.unwrap();
    assert_eq!(reader.audit_max_id(7).await.unwrap(), 0);
    reader.finish().await.unwrap();

    let shared = insert(&pool, T, "").await;
    let own = insert(&pool, T - 5, "user:7").await;
    insert(&pool, T, "*").await;
    let mut reader = LogReader::begin(&pool).await.unwrap();
    assert_eq!(reader.audit_max_id(7).await.unwrap(), own);
    assert_eq!(reader.audit_max_id(8).await.unwrap(), shared);
    reader.finish().await.unwrap();
}
