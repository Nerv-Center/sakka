//! Full-text search table maintenance on insert, upsert and delete.
use super::*;

// ── FTS trigger correctness ────────────────────────────────────────────────

/// After INSERT, the FTS virtual table must contain the title and summary.
#[cfg(feature = "sqlite")]
#[tokio::test]
async fn test_fts_populated_on_insert() {
    let pool = test_database().await;

    let row = PostRow {
        space: "s".to_string(),
        category: "c".to_string(),
        slug: "searchable".to_string(),
        title: "UniqueTitleWord".to_string(),
        date: "2026-01-01".to_string(),
        summary: Some("UniqueSummaryWord content".to_string()),
        draft: false,
        sticky: false,
        visibility: PostVisibility::Public,
        publish_at: None,
        content_type: "post".to_string(),
        parent_category: None,
        parent_slug: None,
        tags: "[]".to_string(),
        file_mtime: 1,
        author_id: None,
        license: None,
        cover: None,
    };
    upsert(&pool, &row).await.unwrap();

    let title_hits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM posts_fts WHERE posts_fts MATCH 'UniqueTitleWord'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let summary_hits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM posts_fts WHERE posts_fts MATCH 'UniqueSummaryWord'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(title_hits, 1, "FTS must index title on insert");
    assert_eq!(summary_hits, 1, "FTS must index summary on insert");
}

/// After upsert (INSERT OR REPLACE), the old title must be removed from FTS
/// and the new title must be added (tests posts_ad + posts_ai triggers).
#[cfg(feature = "sqlite")]
#[tokio::test]
async fn test_fts_updated_on_upsert() {
    let pool = test_database().await;

    let row = PostRow {
        space: "s".to_string(),
        category: "c".to_string(),
        slug: "x".to_string(),
        title: "OldTitleXyz".to_string(),
        date: "2026-01-01".to_string(),
        summary: None,
        draft: false,
        sticky: false,
        visibility: PostVisibility::Public,
        publish_at: None,
        content_type: "post".to_string(),
        parent_category: None,
        parent_slug: None,
        tags: "[]".to_string(),
        file_mtime: 1,
        author_id: None,
        license: None,
        cover: None,
    };
    upsert(&pool, &row).await.unwrap();

    let updated = PostRow {
        title: "NewTitleXyz".to_string(),
        file_mtime: 2,
        ..row
    };
    upsert(&pool, &updated).await.unwrap();

    let old_hits: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM posts_fts WHERE posts_fts MATCH 'OldTitleXyz'")
            .fetch_one(&pool)
            .await
            .unwrap();

    let new_hits: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM posts_fts WHERE posts_fts MATCH 'NewTitleXyz'")
            .fetch_one(&pool)
            .await
            .unwrap();

    assert_eq!(
        old_hits, 0,
        "old title must be removed from FTS after upsert"
    );
    assert_eq!(new_hits, 1, "new title must appear in FTS after upsert");
}

/// After delete, FTS must not return the deleted post (tests posts_ad trigger).
#[cfg(feature = "sqlite")]
#[tokio::test]
async fn test_fts_cleaned_on_delete() {
    let pool = test_database().await;

    let row = PostRow {
        space: "s".to_string(),
        category: "c".to_string(),
        slug: "x".to_string(),
        title: "DeletedTitleAbc".to_string(),
        date: "2026-01-01".to_string(),
        summary: None,
        draft: false,
        sticky: false,
        visibility: PostVisibility::Public,
        publish_at: None,
        content_type: "post".to_string(),
        parent_category: None,
        parent_slug: None,
        tags: "[]".to_string(),
        file_mtime: 1,
        author_id: None,
        license: None,
        cover: None,
    };
    upsert(&pool, &row).await.unwrap();
    delete(&pool, "s", "c", "x").await.unwrap();

    let hits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM posts_fts WHERE posts_fts MATCH 'DeletedTitleAbc'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(hits, 0, "FTS must be cleaned after delete");
}
