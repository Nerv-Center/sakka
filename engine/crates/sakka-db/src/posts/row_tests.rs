//! Tag conversion must preserve data and reject invalid authoring input.

use super::*;

#[tokio::test]
async fn malformed_tags_do_not_replace_a_valid_post() {
    let pool = crate::test_support::pool().await;
    let row = PostRow {
        space: "blog".into(),
        category: "news".into(),
        slug: "hello".into(),
        title: "Original".into(),
        date: "2026-01-01".into(),
        summary: None,
        draft: false,
        sticky: false,
        visibility: PostVisibility::Public,
        publish_at: None,
        content_type: "post".into(),
        parent_category: None,
        parent_slug: None,
        tags: serde_json::to_string(&["日本語", "quote\"tag", "comma,tag", "日本語"]).unwrap(),
        file_mtime: 1,
        author_id: None,
        license: None,
        cover: None,
    };
    upsert(&pool, &row).await.unwrap();
    for invalid in ["not json", "{}", "[1]", "null"] {
        let changed = PostRow {
            title: "Must not be saved".into(),
            tags: invalid.into(),
            ..row.clone()
        };
        assert!(
            upsert(&pool, &changed).await.is_err(),
            "accepted invalid tags: {invalid}"
        );
        let saved = list_all(&pool, 10, 0).await.unwrap().remove(0);
        assert_eq!(saved.title, row.title);
        assert_eq!(
            serde_json::from_str::<Vec<String>>(&saved.tags).unwrap(),
            serde_json::from_str::<Vec<String>>(&row.tags).unwrap()
        );
    }
    crate::test_support::cleanup(pool).await;
}
