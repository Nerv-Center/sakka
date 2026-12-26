//! Deleting an account keeps the posts it authored, with no author.
use crate::posts::PostRow;
use crate::{Pool, sq};
use sakka_content::content::post_visibility::PostVisibility;

const SPACE: &str = "kept";

pub(super) async fn seed_authored_post(pool: &Pool, slug: &str, author: i64) {
    sqlx::query(sq(
        "INSERT INTO spaces(slug,name,visibility) VALUES($1,$1,'public') ON CONFLICT DO NOTHING",
    ))
    .bind(SPACE)
    .execute(pool)
    .await
    .unwrap();
    crate::posts::upsert(
        pool,
        &PostRow {
            space: SPACE.into(),
            category: "general".into(),
            slug: slug.into(),
            title: slug.into(),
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
            author_id: Some(author),
            license: None,
            cover: None,
        },
    )
    .await
    .unwrap();
}

async fn writer_with_post(pool: &Pool, name: &str) -> i64 {
    let id = super::create(pool, name, "hash", super::Role::User)
        .await
        .unwrap();
    crate::sessions::create(pool, &sakka_auth::generate_token(), id, 3600)
        .await
        .unwrap();
    seed_authored_post(pool, name, id).await;
    id
}

async fn assert_kept_without_author(pool: &Pool, id: i64, slug: &str) {
    assert!(super::find_by_id(pool, id).await.unwrap().is_none());
    let author: Option<Option<i64>> = sqlx::query_scalar(sq(
        "SELECT author_id FROM posts WHERE space=$1 AND category='general' AND slug=$2",
    ))
    .bind(SPACE)
    .bind(slug)
    .fetch_optional(pool)
    .await
    .unwrap();
    assert_eq!(author, Some(None), "the post stays and has no author");
    let sessions: i64 = sqlx::query_scalar(sq("SELECT COUNT(*) FROM sessions WHERE user_id=$1"))
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0, "the account's sessions are deleted with it");
}

#[tokio::test]
async fn delete_keeps_authored_posts() {
    let pool = crate::test_support::pool().await;
    let id = writer_with_post(&pool, "plain-delete").await;
    super::delete(&pool, id).await.unwrap();
    assert_kept_without_author(&pool, id, "plain-delete").await;
}

#[tokio::test]
async fn delete_preserving_admin_keeps_authored_posts() {
    let pool = crate::test_support::pool().await;
    super::create(&pool, "remaining-admin", "hash", super::Role::Admin)
        .await
        .unwrap();
    let id = writer_with_post(&pool, "preserving-delete").await;
    assert_eq!(
        super::delete_preserving_admin(&pool, id).await.unwrap(),
        super::PreservingDelete::Deleted(Vec::new())
    );
    assert_kept_without_author(&pool, id, "preserving-delete").await;
}

#[tokio::test]
async fn authorized_delete_keeps_authored_posts() {
    let pool = crate::test_support::pool().await;
    let admin = super::create(&pool, "deleting-admin", "hash", super::Role::Admin)
        .await
        .unwrap();
    let token = sakka_auth::generate_token();
    crate::sessions::create(&pool, &token, admin, 3600)
        .await
        .unwrap();
    let token_hash = sakka_auth::sha256_hex(&token);
    let id = writer_with_post(&pool, "authorized-delete").await;
    let actor = crate::grant_authority::GrantActor::Personal {
        user_id: admin,
        presenting_hash: &token_hash,
    };
    assert_eq!(
        super::delete_preserving_admin_authorized(&pool, id, actor)
            .await
            .unwrap(),
        super::AuthorizedDelete::Deleted(Vec::new())
    );
    assert_kept_without_author(&pool, id, "authorized-delete").await;
}

/// A post whose author was deleted still loads through every store read that
/// returns posts.
#[tokio::test]
async fn authorless_post_loads_through_post_reads() {
    let pool = crate::test_support::pool().await;
    let admin = super::create(&pool, "reading-admin", "hash", super::Role::Admin)
        .await
        .unwrap();
    let id = writer_with_post(&pool, "orphan").await;
    super::delete(&pool, id).await.unwrap();
    crate::permissions::set(&pool, admin, SPACE, "space-admin")
        .await
        .unwrap();
    let found = |rows: &[PostRow]| {
        rows.iter()
            .any(|row| row.slug == "orphan" && row.author_id.is_none())
    };

    assert!(found(&crate::posts::list_all(&pool, 50, 0).await.unwrap()));
    assert!(found(
        &crate::posts::list_public(&pool, 50, 0).await.unwrap()
    ));
    assert!(found(
        &crate::posts::list_readable(&pool, admin, 50, 0)
            .await
            .unwrap()
    ));
    assert!(found(
        &crate::posts::list_discoverable_in_space(&pool, SPACE, admin, 50, 0)
            .await
            .unwrap()
    ));
    let key = (
        SPACE.to_string(),
        "general".to_string(),
        "orphan".to_string(),
    );
    let meta = crate::posts::find_post_metadata(&pool, SPACE, "general", "orphan")
        .await
        .unwrap()
        .expect("the post row stays");
    assert_eq!(meta.author_id, None);
    let many = crate::posts::find_post_metadata_many(&pool, std::slice::from_ref(&key))
        .await
        .unwrap();
    assert_eq!(many.get(&key).map(|meta| meta.author_id), Some(None));
    assert_eq!(
        crate::posts::find_author_id(&pool, SPACE, "general", "orphan")
            .await
            .unwrap(),
        None
    );
    assert!(
        crate::posts::find_author_ids(&pool, std::slice::from_ref(&key))
            .await
            .unwrap()
            .is_empty()
    );
    let managed = crate::post_documents::list_management_posts(
        &pool,
        &crate::post_documents::DocumentReader::new(admin),
        Some(SPACE),
        50,
        0,
    )
    .await
    .unwrap();
    assert!(managed.iter().any(|post| matches!(
        post,
        crate::post_documents::ManagementPost::Legacy { row, .. }
            if row.slug == "orphan" && row.author_id.is_none()
    )));
}
