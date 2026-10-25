//! Revisions at an old filename must not authorize a relocated post.

use super::{PostRow, history_start_oid, record_history_start};
use sakka_content::content::post_visibility::PostVisibility;

#[tokio::test]
async fn path_changes_clear_the_post_history_boundary() {
    let pool = crate::test_support::pool().await;
    let author_id = crate::users::create(
        &pool,
        "history-move-author",
        "fake-password-hash",
        crate::users::Role::User,
    )
    .await
    .unwrap();
    let row = PostRow {
        space: "blog".into(),
        category: "first".into(),
        slug: "post".into(),
        title: "Post".into(),
        date: "2026-01-01".into(),
        summary: None,
        draft: false,
        sticky: false,
        visibility: PostVisibility::Public,
        publish_at: None,
        content_type: "post".into(),
        parent_category: None,
        parent_slug: None,
        tags: "[]".into(),
        file_mtime: 1,
        author_id: Some(author_id),
        license: None,
        cover: None,
    };
    super::upsert(&pool, &row).await.unwrap();
    let old_revision = "1111111111111111111111111111111111111111";
    record_history_start(&pool, "blog", "first", "post", old_revision, author_id)
        .await
        .unwrap();

    super::relocate(
        &pool,
        "blog",
        "first",
        "post",
        &PostRow {
            category: "second".into(),
            ..row
        },
    )
    .await
    .unwrap();
    assert_eq!(
        history_start_oid(&pool, "blog", "second", "post")
            .await
            .unwrap(),
        None
    );

    record_history_start(&pool, "blog", "second", "post", old_revision, author_id)
        .await
        .unwrap();
    super::rename_category(&pool, "blog", "second", "third")
        .await
        .unwrap();
    assert_eq!(
        history_start_oid(&pool, "blog", "third", "post")
            .await
            .unwrap(),
        None
    );

    record_history_start(&pool, "blog", "third", "post", old_revision, author_id)
        .await
        .unwrap();
    super::move_category_posts(&pool, "blog", "third", "blog", "fourth")
        .await
        .unwrap();
    assert_eq!(
        history_start_oid(&pool, "blog", "fourth", "post")
            .await
            .unwrap(),
        None
    );
}
