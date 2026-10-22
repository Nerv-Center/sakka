//! The posts index applies the content's visibility rules: listings select
//! public posts, public and unlisted posts are readable without a grant, and a
//! stored value other than public, unlisted or private counts as private.

use super::*;
use crate::test_support::{cleanup, pool as test_database};

/// The three visibilities next to values the index can hold from posts
/// indexed before visibility was checked.
const STORED: [(&str, &str); 6] = [
    ("public", "public"),
    ("unlisted", "unlisted"),
    ("private", "private"),
    ("empty", ""),
    ("capitalised", "Private"),
    ("members", "members"),
];

/// One post per entry of [`STORED`], tagged with its own slug, in a public space.
async fn seed_index(pool: &Pool) {
    sqlx::query(crate::sq(
        "INSERT INTO spaces (slug, name) VALUES ('blog', 'Blog')",
    ))
    .execute(pool)
    .await
    .unwrap();
    for (slug, stored) in STORED {
        upsert(
            pool,
            &PostRow {
                space: "blog".into(),
                category: "general".into(),
                slug: slug.into(),
                title: slug.into(),
                date: "2026-01-01".into(),
                summary: None,
                draft: false,
                sticky: false,
                visibility: Default::default(),
                publish_at: None,
                content_type: "post".into(),
                parent_category: None,
                parent_slug: None,
                tags: format!("[\"{slug}\"]"),
                file_mtime: 1,
                author_id: None,
                license: None,
                cover: None,
            },
        )
        .await
        .unwrap();
        sqlx::query(crate::sq(
            "UPDATE posts SET visibility = $1 WHERE slug = $2",
        ))
        .bind(stored)
        .bind(slug)
        .execute(pool)
        .await
        .unwrap();
    }
}

fn slugs(rows: Vec<PostRow>) -> Vec<String> {
    let mut slugs: Vec<_> = rows.into_iter().map(|row| row.slug).collect();
    slugs.sort();
    slugs
}

#[tokio::test]
async fn public_listing_selects_only_public_posts() {
    let pool = test_database().await;
    seed_index(&pool).await;

    assert_eq!(slugs(list_public(&pool, 100, 0).await.unwrap()), ["public"]);
    cleanup(pool).await;
}

#[tokio::test]
async fn readable_listing_needs_a_grant_for_anything_but_public_or_unlisted() {
    let pool = test_database().await;
    seed_index(&pool).await;
    let reader = crate::users::create(&pool, "reader", "hash", crate::users::Role::User)
        .await
        .unwrap();

    assert_eq!(
        slugs(list_readable(&pool, reader, 100, 0).await.unwrap()),
        ["public", "unlisted"]
    );
    cleanup(pool).await;
}

#[tokio::test]
async fn public_tags_come_only_from_public_and_unlisted_posts() {
    let pool = test_database().await;
    seed_index(&pool).await;

    let tags: Vec<String> = list_tags_public(&pool)
        .await
        .unwrap()
        .into_iter()
        .map(|(tag, _)| tag)
        .collect();
    assert_eq!(tags, ["public", "unlisted"]);
    cleanup(pool).await;
}

/// Re-indexing stores the visibility the content reads, so the index never
/// holds a value other than public, unlisted or private.
#[tokio::test]
async fn sync_stores_the_visibility_the_content_reads() {
    let tmp = tempfile::TempDir::new().unwrap();
    let category = tmp.path().join("content/blog/general");
    std::fs::create_dir_all(&category).unwrap();
    for (slug, written) in [
        ("empty", ""),
        ("capitalised", "Private"),
        ("members", "members"),
        ("shouted", "UNLISTED"),
        ("titled", "Public"),
        ("unlisted", "unlisted"),
    ] {
        std::fs::write(
            category.join(format!("{slug}.typ")),
            format!(
                "---\ntitle = \"{slug}\"\ndate = \"2026-01-01\"\nvisibility = \"{written}\"\n---\nBody"
            ),
        )
        .unwrap();
    }
    let pool = test_database().await;

    sync_from_dir(&pool, &tmp.path().join("content"))
        .await
        .unwrap();

    let mut stored: Vec<(String, String)> =
        sqlx::query_as(crate::sq("SELECT slug, visibility FROM posts"))
            .fetch_all(&pool)
            .await
            .unwrap();
    stored.sort();
    let expected = [
        ("capitalised", "private"),
        ("empty", "private"),
        ("members", "private"),
        ("shouted", "unlisted"),
        ("titled", "public"),
        ("unlisted", "unlisted"),
    ]
    .map(|(slug, visibility)| (slug.to_string(), visibility.to_string()));
    assert_eq!(stored, expected);
    cleanup(pool).await;
}
