//! Legacy file posts publish on schedule only while their stored author may
//! still write them.

use super::*;
use crate::test_support::pool;

async fn blog(pool: &Pool) {
    sqlx::query(
        "INSERT INTO spaces (slug, name, space_type, visibility) VALUES ('desk', 'Desk', 'blog', 'public')",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn post(pool: &Pool, slug: &str, author: Option<i64>) {
    sqlx::query(sq(
        "INSERT INTO posts (space, category, slug, title, date, file_mtime, author_id)
         VALUES ('desk', 'general', $1, $1, '2026-10-27', 0, $2)",
    ))
    .bind(slug)
    .bind(author)
    .execute(pool)
    .await
    .unwrap();
}

async fn allowed(pool: &Pool, slug: &str) -> bool {
    let mut tx = crate::content_references::begin_write(pool).await.unwrap();
    let allowed = legacy_publication_allowed(&mut tx, "desk", "general", slug)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    allowed
}

#[tokio::test]
async fn a_post_without_a_stored_author_publishes() {
    let pool = pool().await;
    blog(&pool).await;
    post(&pool, "unowned", None).await;
    assert!(allowed(&pool, "unowned").await);
    assert!(allowed(&pool, "not-indexed").await);
}

#[tokio::test]
async fn a_post_publishes_only_while_its_author_may_write_it() {
    let pool = pool().await;
    blog(&pool).await;
    let author = crate::users::create(&pool, "desk-author", "test", crate::users::Role::User)
        .await
        .unwrap();
    post(&pool, "owned", Some(author)).await;
    assert!(!allowed(&pool, "owned").await, "no grant yet");

    crate::permissions::set(&pool, author, "desk", "author")
        .await
        .unwrap();
    assert!(allowed(&pool, "owned").await);

    crate::permissions::set(&pool, author, "desk", "reader")
        .await
        .unwrap();
    assert!(!allowed(&pool, "owned").await, "a reader may not publish");

    crate::permissions::delete(&pool, author, "desk")
        .await
        .unwrap();
    assert!(!allowed(&pool, "owned").await, "grant removed");
}

#[tokio::test]
async fn a_post_does_not_publish_while_its_author_is_disabled() {
    let pool = pool().await;
    blog(&pool).await;
    let author = crate::users::create(&pool, "desk-author", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&pool, author, "desk", "author")
        .await
        .unwrap();
    post(&pool, "owned", Some(author)).await;
    assert!(allowed(&pool, "owned").await);

    sqlx::query("UPDATE users SET disabled = TRUE")
        .execute(&pool)
        .await
        .unwrap();
    assert!(!allowed(&pool, "owned").await);
}
