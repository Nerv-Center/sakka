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
    let authority = legacy_authority(&mut tx, "desk", "general", slug)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    authority == LegacyAuthority::Publish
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

#[tokio::test]
async fn refused_authors_lists_the_posts_of_disabled_and_removed_authors() {
    let pool = pool().await;
    blog(&pool).await;
    let mut authors = Vec::new();
    for name in ["kept", "disabled", "removed", "reader"] {
        let author = crate::users::create(&pool, name, "test", crate::users::Role::User)
            .await
            .unwrap();
        crate::permissions::set(&pool, author, "desk", "author")
            .await
            .unwrap();
        post(&pool, name, Some(author)).await;
        authors.push(author);
    }
    post(&pool, "unowned", None).await;
    assert_eq!(refused_authors(&pool).await.unwrap().locations().count(), 0);

    sqlx::query("UPDATE users SET disabled = TRUE WHERE username = 'disabled'")
        .execute(&pool)
        .await
        .unwrap();
    crate::permissions::delete(&pool, authors[2], "desk")
        .await
        .unwrap();
    crate::permissions::set(&pool, authors[3], "desk", "reader")
        .await
        .unwrap();
    let refused = refused_authors(&pool).await.unwrap();
    let slugs: Vec<&str> = refused.locations().map(|post| post.slug.as_str()).collect();
    assert_eq!(slugs, ["disabled", "reader", "removed"]);
}

#[tokio::test]
async fn an_author_with_a_write_role_outside_a_blog_is_not_refused() {
    let pool = pool().await;
    blog(&pool).await;
    sqlx::query("UPDATE spaces SET space_type = 'wiki'")
        .execute(&pool)
        .await
        .unwrap();
    let author = crate::users::create(&pool, "wiki-author", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&pool, author, "desk", "author")
        .await
        .unwrap();
    post(&pool, "owned", Some(author)).await;
    let mut tx = crate::content_references::begin_write(&pool).await.unwrap();
    assert_eq!(
        legacy_authority(&mut tx, "desk", "general", "owned")
            .await
            .unwrap(),
        LegacyAuthority::Keep
    );
    tx.rollback().await.unwrap();
    assert_eq!(refused_authors(&pool).await.unwrap().locations().count(), 0);
}
