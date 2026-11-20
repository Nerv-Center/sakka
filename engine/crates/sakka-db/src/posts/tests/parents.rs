//! Parent links: ancestor walks, children and rename cascades.
use super::*;

// ── walk_ancestors ────────────────────────────────────────────────────────

async fn seed_post(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: &str,
    pcat: Option<&str>,
    pslug: Option<&str>,
) {
    let row = PostRow {
        space: space.into(),
        category: category.into(),
        slug: slug.into(),
        title: slug.into(),
        date: "2026-05-23".into(),
        summary: None,
        draft: false,
        sticky: false,
        visibility: PostVisibility::Public,
        publish_at: None,
        content_type: "post".into(),
        parent_category: pcat.map(String::from),
        parent_slug: pslug.map(String::from),
        tags: "[]".into(),
        file_mtime: 0,
        author_id: None,
        license: None,
        cover: None,
    };
    upsert(pool, &row).await.unwrap();
}

#[tokio::test]
async fn walk_ancestors_returns_chain_root_to_self() {
    let pool = test_database().await;
    // Seed three posts: docs/reference/api → docs/reference/overview → docs (root)
    seed_post(&pool, "docs", "reference", "overview", None, None).await;
    seed_post(
        &pool,
        "docs",
        "reference",
        "api",
        Some("reference"),
        Some("overview"),
    )
    .await;
    seed_post(
        &pool,
        "docs",
        "reference",
        "auth",
        Some("reference"),
        Some("api"),
    )
    .await;

    let chain = walk_ancestors(&pool, "docs", "reference", "auth")
        .await
        .unwrap();
    // chain returned root → current. Each entry is (category, slug).
    assert_eq!(chain.len(), 3);
    assert_eq!(chain[0], ("reference".to_string(), "overview".to_string()));
    assert_eq!(chain[1], ("reference".to_string(), "api".to_string()));
    assert_eq!(chain[2], ("reference".to_string(), "auth".to_string()));
}

#[tokio::test]
async fn walk_ancestors_caps_at_32_hops_for_cycles() {
    let pool = test_database().await;
    // Cycle: a → b → a (b's parent is a; a's parent is b — illegal, but defend).
    seed_post(&pool, "x", "g", "a", Some("g"), Some("b")).await;
    seed_post(&pool, "x", "g", "b", Some("g"), Some("a")).await;

    let chain = walk_ancestors(&pool, "x", "g", "a").await.unwrap();
    // Cap kicks in — returns at most 32 entries without infinite-looping.
    assert_eq!(
        chain.len(),
        32,
        "cap should produce exactly MAX_HOPS entries for a tight cycle"
    );
}

#[tokio::test]
async fn walk_ancestors_stops_at_missing_parent() {
    let pool = test_database().await;
    // Child references a nonexistent parent slug.
    seed_post(&pool, "x", "g", "orphan", Some("g"), Some("ghost")).await;

    let chain = walk_ancestors(&pool, "x", "g", "orphan").await.unwrap();
    // Chain returns just the self post (the missing parent terminates the walk).
    assert_eq!(chain.len(), 1);
    assert_eq!(chain[0], ("g".to_string(), "orphan".to_string()));
}

#[tokio::test]
async fn walk_ancestors_returns_empty_for_nonexistent_self() {
    let pool = test_database().await;
    // Don't seed anything — the starting slug doesn't exist at all.
    let chain = walk_ancestors(&pool, "x", "g", "ghost").await.unwrap();
    assert_eq!(chain.len(), 0);
}

// ── children_of ───────────────────────────────────────────────────────────

#[tokio::test]
async fn children_of_returns_matching_posts() {
    let pool = test_database().await;
    seed_post(&pool, "docs", "reference", "api", None, None).await;
    seed_post(
        &pool,
        "docs",
        "reference",
        "auth",
        Some("reference"),
        Some("api"),
    )
    .await;
    seed_post(
        &pool,
        "docs",
        "reference",
        "users",
        Some("reference"),
        Some("api"),
    )
    .await;
    seed_post(&pool, "docs", "reference", "other", None, None).await;

    let kids = children_of(&pool, "docs", "reference", "api")
        .await
        .unwrap();
    let mut slugs: Vec<String> = kids.into_iter().map(|r| r.slug).collect();
    slugs.sort();
    assert_eq!(slugs, vec!["auth".to_string(), "users".to_string()]);
}

#[tokio::test]
async fn children_of_returns_empty_when_no_children() {
    let pool = test_database().await;
    seed_post(&pool, "docs", "reference", "api", None, None).await;
    let kids = children_of(&pool, "docs", "reference", "api")
        .await
        .unwrap();
    assert!(kids.is_empty());
}

// ── cascade_slug_rename ───────────────────────────────────────────────────

#[tokio::test]
async fn cascade_slug_rename_updates_children_parent_slug() {
    let pool = test_database().await;
    seed_post(&pool, "docs", "reference", "api", None, None).await;
    seed_post(
        &pool,
        "docs",
        "reference",
        "auth",
        Some("reference"),
        Some("api"),
    )
    .await;
    seed_post(
        &pool,
        "docs",
        "reference",
        "users",
        Some("reference"),
        Some("api"),
    )
    .await;

    cascade_slug_rename(&pool, "docs", "reference", "api", "api-v2")
        .await
        .unwrap();

    let auth_row: (Option<String>, Option<String>) = sqlx::query_as(
        crate::sq("SELECT parent_category, parent_slug FROM posts WHERE space='docs' AND category='reference' AND slug='auth'"),
    ).fetch_one(&pool).await.unwrap();
    assert_eq!(
        auth_row,
        (Some("reference".to_string()), Some("api-v2".to_string()))
    );

    let users_row: (Option<String>, Option<String>) = sqlx::query_as(
        crate::sq("SELECT parent_category, parent_slug FROM posts WHERE space='docs' AND category='reference' AND slug='users'"),
    ).fetch_one(&pool).await.unwrap();
    assert_eq!(
        users_row,
        (Some("reference".to_string()), Some("api-v2".to_string()))
    );
}

// ── orphan_children ───────────────────────────────────────────────────────

#[tokio::test]
async fn orphan_children_clears_parent_refs() {
    let pool = test_database().await;
    seed_post(&pool, "docs", "reference", "api", None, None).await;
    seed_post(
        &pool,
        "docs",
        "reference",
        "auth",
        Some("reference"),
        Some("api"),
    )
    .await;
    seed_post(
        &pool,
        "docs",
        "reference",
        "users",
        Some("reference"),
        Some("api"),
    )
    .await;

    orphan_children(&pool, "docs", "reference", "api")
        .await
        .unwrap();

    let auth_row: (Option<String>, Option<String>) = sqlx::query_as(
        crate::sq("SELECT parent_category, parent_slug FROM posts WHERE space='docs' AND category='reference' AND slug='auth'"),
    ).fetch_one(&pool).await.unwrap();
    assert_eq!(auth_row, (None, None));
}

#[tokio::test]
async fn orphan_children_is_noop_when_no_children() {
    let pool = test_database().await;
    seed_post(&pool, "docs", "reference", "api", None, None).await;
    // No children — should silently succeed.
    orphan_children(&pool, "docs", "reference", "api")
        .await
        .unwrap();
}

// ── cascade_category_rename ───────────────────────────────────────────────

#[tokio::test]
async fn cascade_category_rename_updates_parent_category() {
    let pool = test_database().await;
    // Seed posts where some have parent_category = "reference"
    seed_post(&pool, "docs", "reference", "api", None, None).await;
    seed_post(
        &pool,
        "docs",
        "guides",
        "auth-guide",
        Some("reference"),
        Some("api"),
    )
    .await;
    seed_post(
        &pool,
        "docs",
        "guides",
        "another",
        Some("reference"),
        Some("api"),
    )
    .await;

    cascade_category_rename(&pool, "docs", "reference", "reference-v2")
        .await
        .unwrap();

    // Both posts with parent_category="reference" should now have parent_category="reference-v2"
    let row: (Option<String>,) = sqlx::query_as(
        crate::sq("SELECT parent_category FROM posts WHERE space='docs' AND category='guides' AND slug='auth-guide'"),
    ).fetch_one(&pool).await.unwrap();
    assert_eq!(row.0.as_deref(), Some("reference-v2"));

    let row: (Option<String>,) = sqlx::query_as(
        crate::sq("SELECT parent_category FROM posts WHERE space='docs' AND category='guides' AND slug='another'"),
    ).fetch_one(&pool).await.unwrap();
    assert_eq!(row.0.as_deref(), Some("reference-v2"));
}

#[tokio::test]
async fn cascade_category_rename_scoped_to_space() {
    let pool = test_database().await;
    // Two different spaces with the same category name
    seed_post(
        &pool,
        "docs",
        "guides",
        "doc-guide",
        Some("reference"),
        Some("api"),
    )
    .await;
    seed_post(
        &pool,
        "blog",
        "guides",
        "blog-guide",
        Some("reference"),
        Some("api"),
    )
    .await;

    // Rename "reference" only in docs space
    cascade_category_rename(&pool, "docs", "reference", "reference-v2")
        .await
        .unwrap();

    // docs row updated
    let docs_row: (Option<String>,) = sqlx::query_as(crate::sq(
        "SELECT parent_category FROM posts WHERE space='docs' AND slug='doc-guide'",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(docs_row.0.as_deref(), Some("reference-v2"));

    // blog row NOT updated (different space)
    let blog_row: (Option<String>,) = sqlx::query_as(crate::sq(
        "SELECT parent_category FROM posts WHERE space='blog' AND slug='blog-guide'",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(blog_row.0.as_deref(), Some("reference"));
}
