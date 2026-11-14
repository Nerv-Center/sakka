//! Existing source rows rebuild one compact projection per identity, including tombstones.
use super::*;

async fn old_source(
    p: &Pool,
    post: &str,
    slug: &str,
    raw: &str,
    checksum: &str,
    deleted: Option<i64>,
) {
    let mut tx = crate::begin_write(p).await.unwrap();
    sqlx::query(sq("INSERT INTO post_document_heads(post_id,space,category,slug,draft_revision,deleted_at,created_at) VALUES($1,'news','general',$2,1,$3,1)"))
        .bind(post).bind(slug).bind(deleted).execute(&mut **tx).await.unwrap();
    sqlx::query(sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES($1,1,'news','general',$2,$3,$4,0,1)"))
        .bind(post).bind(slug).bind(raw).bind(checksum).execute(&mut **tx).await.unwrap();
    tx.commit().await.unwrap();
}
#[tokio::test]
async fn private_catalog_upgrade_backfills_active_and_retained_metadata_without_source_duplication()
{
    let p = crate::test_support::pool_at_version(112).await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&p)
        .await
        .unwrap();
    let raw = format!(
        "---\ntitle = \"Trusted metadata\"\ndate = \"2026-01-01\"\ndraft = true\n---\n{}",
        "PRIVATE SOURCE\n".repeat(8192)
    );
    for (slug, deleted) in [("active", None), ("retained", Some(2))] {
        old_source(
            &p,
            &uuid::Uuid::new_v4().to_string(),
            slug,
            &raw,
            &storage::hash(raw.as_bytes()),
            deleted,
        )
        .await;
    }
    crate::test_support::finish_migrations(&p).await;
    backfill(&p).await.unwrap();
    backfill(&p).await.unwrap();
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT metadata_json,metadata_hash FROM post_document_catalog")
            .fetch_all(&p)
            .await
            .unwrap();
    assert_eq!(rows.len(), 2);
    for (json, checksum) in rows {
        assert!(json.len() < 2048);
        assert!(!json.contains("PRIVATE SOURCE"));
        assert_eq!(checksum.len(), 64);
    }
    let sources: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_revisions")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(sources, 2);
    cleanup(p).await;
}
#[tokio::test]
async fn private_catalog_upgrade_rejects_unverified_canonical_raw_hash() {
    let p = crate::test_support::pool_at_version(112).await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&p)
        .await
        .unwrap();
    let raw = "---\ntitle = \"Unverified\"\ndate = \"2026-01-01\"\n---\nBody";
    old_source(
        &p,
        &uuid::Uuid::new_v4().to_string(),
        "bad",
        raw,
        "wrong source hash",
        None,
    )
    .await;
    crate::test_support::finish_migrations(&p).await;
    let skipped = backfill(&p).await.unwrap();
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].location, "news/general/bad");
    assert_eq!(
        skipped[0].reason,
        "Private post metadata is missing, stale or corrupt"
    );
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_catalog")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(count, 0);
    cleanup(p).await;
}
