//! Verify the migrated page indexes and SQLite's index-ordered honeypot scan.
//! The encode query plan depends on table population and planner statistics.

use std::collections::BTreeSet;

use crate::Pool;
use crate::test_support::{cleanup, firewall_pool, pool};

async fn index_names(pool: &Pool) -> BTreeSet<String> {
    #[cfg(feature = "sqlite")]
    let query = "SELECT name FROM sqlite_master WHERE type = 'index'";
    #[cfg(feature = "postgres")]
    let query = "SELECT indexname FROM pg_indexes WHERE schemaname = current_schema()";

    sqlx::query_scalar(query)
        .fetch_all(pool)
        .await
        .unwrap()
        .into_iter()
        .collect()
}

#[tokio::test]
async fn the_log_page_indexes_replace_the_time_only_ones() {
    let main = pool().await;
    let firewall = firewall_pool().await;
    let main_indexes = index_names(&main).await;
    let firewall_indexes = index_names(&firewall).await;
    cleanup(main).await;
    cleanup(firewall).await;

    for name in [
        "audit_log_time_id",
        "audit_log_checked_time_id",
        "honeypot_hits_last_seen_ip",
        "baitai_jobs_end_time_id",
    ] {
        assert!(main_indexes.contains(name), "missing index {name}");
    }
    assert!(!main_indexes.contains("audit_log_time"));
    assert!(firewall_indexes.contains("connection_log_last_seen_id"));
    assert!(!firewall_indexes.contains("connection_log_last_seen"));
}

#[cfg(feature = "sqlite")]
#[tokio::test]
async fn honeypot_pages_read_their_index_in_order() {
    use crate::logs::{LogCategory, LogFilter, LogKey, LogOrder, LogPage, RowKey, honeypot};
    use sqlx::Row;

    let pool = pool().await;
    let cursor = LogKey {
        at: 1_798_000_000_000_000,
        category: LogCategory::Honeypot,
        row: RowKey::Ip("192.0.2.1".into()),
    };
    for (order, after) in [
        (LogOrder::Desc, None),
        (LogOrder::Desc, Some(&cursor)),
        (LogOrder::Asc, Some(&cursor)),
    ] {
        let page = LogPage {
            filter: LogFilter {
                until_ms: 1_798_300_000_000,
                audit_max_id: 0,
                since_ms: Some(1_797_000_000_000),
                severities: &[],
                search: None,
            },
            after,
            order,
            limit: 50,
        };
        let mut query = sqlx::QueryBuilder::new("EXPLAIN QUERY PLAN ");
        honeypot::push_page(&mut query, &page).unwrap();
        let plan = query
            .build()
            .fetch_all(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.get::<String, _>("detail"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(plan.contains("honeypot_hits_last_seen_ip"), "{plan}");
        assert!(!plan.contains("TEMP B-TREE"), "{plan}");
    }
    cleanup(pool).await;
}
