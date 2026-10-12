//! Frontmatter to post index projection.
use super::*;

#[tokio::test]
async fn test_sync_sql_injection_in_file_content() {
    let tmp = TempDir::new().unwrap();
    let pool = init_in_memory().await.unwrap();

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
        visibility: "public".to_string(),
        sticky: false,
        parent_category: None,
        parent_slug: None,
        license: None,
        cover: None,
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
    assert_eq!(rows.len(), 1, "table must survive injection via file content");
    assert_eq!(rows[0].title, dangerous_title);

    let tags = list_tags(&pool).await.unwrap();
    assert_eq!(tags.len(), 1);
    assert_eq!(tags[0].0, "tag'; DELETE FROM posts;--");
}

// ── find_author_id ─────────────────────────────────────────────────────────
