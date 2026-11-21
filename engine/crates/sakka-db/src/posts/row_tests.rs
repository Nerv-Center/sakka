//! Post row writes preserve data and refuse invalid or managed legacy writes.

use super::*;

#[tokio::test]
async fn legacy_relocate_into_a_managed_address_is_still_refused() {
    let pool = crate::test_support::pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO posts(space,category,slug,title,date,file_mtime) VALUES('news','articles','legacy','Legacy','2026-10-27',0)")
        .execute(&pool).await.unwrap();
    let mut row = list_all(&pool, 10, 0).await.unwrap().remove(0);
    row.slug = "managed".into();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("INSERT INTO post_document_heads(post_id,space,category,slug,draft_revision,created_at) VALUES('managed-id','news','articles','managed',1,0)")
        .execute(&mut *tx).await.unwrap();
    let error = relocate_in(&mut tx, "news", "articles", "legacy", &row)
        .await
        .unwrap_err();
    assert!(matches!(
        error.downcast_ref::<crate::post_documents::DocumentError>(),
        Some(crate::post_documents::DocumentError::AddressInUse)
    ));
    tx.rollback().await.unwrap();
    assert_eq!(list_all(&pool, 10, 0).await.unwrap()[0].slug, "legacy");
    crate::test_support::cleanup(pool).await;
}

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
