//! Frontmatter to post index projection.
use super::*;

#[tokio::test]
async fn publication_time_index_orders_instants_before_pagination_and_repairs_old_index() {
    let tmp = TempDir::new().unwrap();
    let pool = test_database().await;
    let dir = tmp.path().join("content/blog/general");
    std::fs::create_dir_all(&dir).unwrap();
    for (slug, date) in [
        ("early", "2026-01-02T02:00:00+09:00"),
        ("late", "2026-01-01T23:00:53-01:00"),
        ("day", "2026-01-01"),
    ] {
        std::fs::write(
            dir.join(format!("{slug}.typ")),
            format!("---\ntitle = \"{slug}\"\ndate = \"{date}\"\n---\nBody"),
        )
        .unwrap();
    }
    sync_from_dir(&pool, &tmp.path().join("content"))
        .await
        .unwrap();
    assert_eq!(list_all(&pool, 1, 0).await.unwrap()[0].slug, "late");
    assert_eq!(list_all(&pool, 1, 1).await.unwrap()[0].slug, "early");
    // Existing imports may have raw offsets indexed before timestamp support.
    sqlx::query(crate::sq("UPDATE posts SET date = $1 WHERE slug = $2"))
        .bind("2026-01-02T02:00:00+09:00")
        .bind("early")
        .execute(&pool)
        .await
        .unwrap();
    sync_from_dir(&pool, &tmp.path().join("content"))
        .await
        .unwrap();
    assert_eq!(list_all(&pool, 1, 0).await.unwrap()[0].slug, "late");
    assert!(
        std::fs::read_to_string(dir.join("early.typ"))
            .unwrap()
            .contains("2026-01-02T02:00:00+09:00")
    );
}

#[tokio::test]
async fn test_sync_sql_injection_in_file_content() {
    let tmp = TempDir::new().unwrap();
    let pool = test_database().await;

    // Use the Frontmatter serializer — it uses TOML serialization which
    // properly escapes all special characters before writing to disk.
    let dangerous_title = "'; DROP TABLE posts; SELECT '1'='1";
    let fm = sakka_content::content::frontmatter::Frontmatter {
        title: dangerous_title.to_string(),
        date: "2026-01-01".to_string(),
        tags: vec!["tag'; DELETE FROM posts;--".to_string()],
        summary: None,
        draft: false,
        content_type: "post".to_string(),
        refs: vec![],
        series: None,
        episode: None,
        deleted_at: None,
        publish_at: None,
        visibility: PostVisibility::Public,
        sticky: false,
        parent_category: None,
        parent_slug: None,
        license: None,
        cover: None,
        byline: None,
    };

    let cat_dir = tmp.path().join("content/blog/posts");
    std::fs::create_dir_all(&cat_dir).unwrap();
    std::fs::write(
        cat_dir.join("dangerous.typ"),
        fm.serialize_with_body("Body.").unwrap(),
    )
    .unwrap();

    let content_dir = tmp.path().join("content");
    sync_from_dir(&pool, &content_dir).await.unwrap();

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(
        rows.len(),
        1,
        "table must survive injection via file content"
    );
    assert_eq!(rows[0].title, dangerous_title);

    let tags = list_tags(&pool).await.unwrap();
    assert_eq!(tags.len(), 1);
    assert_eq!(tags[0].0, "tag'; DELETE FROM posts;--");
}

// ── find_author_id ─────────────────────────────────────────────────────────
