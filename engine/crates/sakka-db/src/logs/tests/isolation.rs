use crate::logs::{LogFilter, LogOrder, LogPage, LogReader};
use crate::test_support::{
    logs::{AuditSeed, audit_row},
    pool,
};

#[tokio::test]
async fn a_failing_query_leaves_the_reader_usable() {
    let pool = pool().await;
    let time = 1_798_300_000;
    let audit_id = audit_row(
        &pool,
        AuditSeed {
            action: "audit.test",
            created_at: time,
            ..AuditSeed::default()
        },
    )
    .await;
    sqlx::query("ALTER TABLE honeypot_hits RENAME TO honeypot_hits_away")
        .execute(&pool)
        .await
        .unwrap();
    let page = LogPage {
        filter: LogFilter {
            until_ms: (time + 10) * 1_000,
            audit_max_id: audit_id,
            since_ms: Some((time - 86_400) * 1_000),
            severities: &[],
            search: None,
        },
        after: None,
        order: LogOrder::Desc,
        limit: 50,
    };
    let mut reader = LogReader::begin(&pool).await.unwrap();
    assert!(reader.honeypot_page(&page).await.is_err());
    let audit = reader.audit_page(7, &page).await.unwrap();
    assert_eq!(
        audit.iter().map(|entry| entry.row.id).collect::<Vec<_>>(),
        [audit_id]
    );
    reader.finish().await.unwrap();
}

#[cfg(feature = "postgres")]
#[tokio::test]
async fn encoding_permissions_do_not_need_a_second_pool_connection() {
    let fixture = pool().await;
    let only = fixture
        .options()
        .clone()
        .max_connections(1)
        .acquire_timeout(std::time::Duration::from_secs(3))
        .connect_with((*fixture.connect_options()).clone())
        .await
        .unwrap();
    let mut reader = LogReader::begin(&only).await.unwrap();
    assert!(
        reader
            .media(&["blog/missing.png".into()])
            .await
            .unwrap()
            .is_empty()
    );
    let (space, permission) = reader.space_access(1, "missing").await.unwrap();
    assert!(space.is_none() && permission.is_none());
    reader.finish().await.unwrap();
    only.close().await;
    crate::test_support::cleanup(fixture).await;
}

#[tokio::test]
async fn an_encoding_access_error_does_not_poison_other_log_reads() {
    let pool = pool().await;
    sqlx::query("ALTER TABLE media RENAME TO media_away")
        .execute(&pool)
        .await
        .unwrap();
    let mut reader = LogReader::begin(&pool).await.unwrap();
    assert!(reader.media(&["blog/missing.png".into()]).await.is_err());
    reader.audit_max_id(7).await.unwrap();
    reader.finish().await.unwrap();
    crate::test_support::cleanup(pool).await;
}
