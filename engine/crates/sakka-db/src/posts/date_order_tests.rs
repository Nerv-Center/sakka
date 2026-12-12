//! Verify validated date keys on ordinary writes and upgraded database rows.

use super::*;

#[tokio::test]
async fn publication_sort_keys_are_written_with_posts() {
    let pool = crate::test_support::pool().await;
    let row = PostRow {
        space: "dates".into(),
        category: "general".into(),
        slug: "offset".into(),
        title: "Offset".into(),
        date: "2026-01-02T02:00:00.000000123+02:00".into(),
        summary: None,
        draft: false,
        sticky: false,
        visibility: PostVisibility::Public,
        publish_at: None,
        content_type: "post".into(),
        parent_category: None,
        parent_slug: None,
        tags: "[]".into(),
        file_mtime: 0,
        author_id: None,
        license: None,
        cover: None,
    };
    upsert(&pool, &row).await.unwrap();
    let key: (i64, i32) = sqlx::query_as(crate::sq(
        "SELECT date_sort_seconds, date_sort_nanos FROM posts WHERE slug='offset'",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    let expected = sakka_content::publication_date::sort_key(&row.date);
    assert_eq!(key, (expected.0, expected.1 as i32));
}

#[tokio::test]
async fn publication_sort_keys_backfill_existing_rows_on_initialization() {
    let project = tempfile::TempDir::new().unwrap();
    let pool = crate::test_support::concurrent_pool(project.path()).await;
    // Direct inserts model pre-migration rows: no derived sort keys exist yet.
    for (slug, date) in [
        ("invalid", "zzzzzzzzzz"),
        ("offset", "2026-01-02T02:00:00.000000123+02:00"),
    ] {
        sqlx::query("INSERT INTO posts(space,category,slug,title,date,file_mtime) VALUES('dates','general',$1,$1,$2,0)")
            .bind(slug).bind(date).execute(&pool).await.unwrap();
    }
    // Cross the batch boundary so initialization cannot backfill only its first page.
    for index in 0..257 {
        sqlx::query("INSERT INTO posts(space,category,slug,title,date,file_mtime) VALUES('dates','general',$1,'Batch','2026-01-01',0)")
            .bind(format!("batch-{index:03}")).execute(&pool).await.unwrap();
    }
    let _hold = crate::test_support::hold_fixture(&pool).await;
    pool.close().await;
    let pool = crate::test_support::reopen(&pool, project.path()).await;
    let rows: Vec<(String, String, i64, i32)> = sqlx::query_as(
        "SELECT slug,date,date_sort_seconds,date_sort_nanos FROM posts ORDER BY slug",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 259);
    for (_, date, seconds, nanos) in &rows {
        let expected = sakka_content::publication_date::sort_key(date);
        assert_eq!((*seconds, *nanos), (expected.0, expected.1 as i32));
    }
    assert_eq!(
        rows.iter().find(|row| row.0 == "invalid").unwrap().1,
        "zzzzzzzzzz",
        "backfill must preserve date output"
    );
    assert_eq!(
        rows.iter().find(|row| row.0 == "offset").unwrap().1,
        "2026-01-02T02:00:00.000000123+02:00"
    );
}
