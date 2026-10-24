use super::*;
use crate::test_support::pool as test_database;

async fn setup() -> Pool {
    test_database().await
}

fn test_space(slug: &str, name: &str) -> SpaceRow {
    SpaceRow {
        slug: slug.into(),
        name: name.into(),
        description: None,
        theme: None,
        space_type: "blog".into(),
        layout: None,
        sections_json: None,
        cover: None,
        cover_remix_id: None,
        visibility: SpaceVisibility::Public,
        default_visibility: None,
        default_license: None,
        sort_order: 0,
        backend_name: None,
        git_remote: None,
        cover_video: None,
        card_label: None,
        accent_color: None,
        card_source: None,
        card_animation: None,
    }
}

#[tokio::test]
async fn insert_and_get() {
    let pool = setup().await;
    let space = test_space("blog", "My Blog");
    insert(&pool, &space).await.unwrap();

    let fetched = get(&pool, "blog").await.unwrap().unwrap();
    assert_eq!(fetched.name, "My Blog");
    assert_eq!(fetched.space_type, "blog");
    assert_eq!(fetched.visibility, SpaceVisibility::Public);
}

#[tokio::test]
async fn get_nonexistent_returns_none() {
    let pool = setup().await;
    let fetched = get(&pool, "nope").await.unwrap();
    assert!(fetched.is_none());
}

#[tokio::test]
async fn list_returns_all() {
    let pool = setup().await;
    insert(&pool, &test_space("blog", "Blog")).await.unwrap();
    insert(&pool, &test_space("wiki", "Wiki")).await.unwrap();

    let all = list(&pool).await.unwrap();
    assert_eq!(all.len(), 2);
}

#[tokio::test]
async fn list_ordered_by_sort_then_name() {
    let pool = setup().await;
    let mut z = test_space("z-space", "Zebra");
    z.sort_order = 1;
    insert(&pool, &test_space("a-space", "Apple"))
        .await
        .unwrap();
    insert(&pool, &z).await.unwrap();

    let all = list(&pool).await.unwrap();
    assert_eq!(all[0].slug, "a-space");
    assert_eq!(all[1].slug, "z-space");
}

#[tokio::test]
async fn update_fields() {
    let pool = setup().await;
    let mut space = test_space("blog", "Old Name");
    insert(&pool, &space).await.unwrap();

    space.name = "New Name".into();
    space.description = Some("Updated".into());
    space.visibility = SpaceVisibility::Private;
    update(&pool, "blog", &space).await.unwrap();

    let fetched = get(&pool, "blog").await.unwrap().unwrap();
    assert_eq!(fetched.name, "New Name");
    assert_eq!(fetched.description.as_deref(), Some("Updated"));
    assert_eq!(fetched.visibility, SpaceVisibility::Private);
}

#[tokio::test]
async fn delete_removes_space() {
    let pool = setup().await;
    insert(&pool, &test_space("blog", "Blog")).await.unwrap();
    assert!(exists(&pool, "blog").await.unwrap());

    delete(&pool, "blog").await.unwrap();
    assert!(!exists(&pool, "blog").await.unwrap());
}

#[tokio::test]
async fn rename_changes_slug() {
    let pool = setup().await;
    insert(&pool, &test_space("old", "Space")).await.unwrap();

    rename(&pool, "old", "new").await.unwrap();
    assert!(!exists(&pool, "old").await.unwrap());
    assert!(exists(&pool, "new").await.unwrap());
}

#[tokio::test]
async fn update_cover_refs_changes_matching() {
    let pool = setup().await;
    let mut space = test_space("blog", "Blog");
    space.cover = Some("old-photo.jpg".into());
    insert(&pool, &space).await.unwrap();

    let changed = update_cover_refs(&pool, "old-photo.jpg", "new-photo.jpg")
        .await
        .unwrap();
    assert_eq!(changed, 1);

    let fetched = get(&pool, "blog").await.unwrap().unwrap();
    assert_eq!(fetched.cover.as_deref(), Some("new-photo.jpg"));
}

#[tokio::test]
async fn update_cover_refs_skips_non_matching() {
    let pool = setup().await;
    let mut space = test_space("blog", "Blog");
    space.cover = Some("other.jpg".into());
    insert(&pool, &space).await.unwrap();

    let changed = update_cover_refs(&pool, "old-photo.jpg", "new-photo.jpg")
        .await
        .unwrap();
    assert_eq!(changed, 0);
}

#[tokio::test]
async fn cover_video_round_trip() {
    let pool = setup().await;
    let mut space = test_space("blog", "Blog");
    space.cover = Some("poster.jpg".into());
    space.cover_video = Some("loop.webm".into());
    insert(&pool, &space).await.unwrap();

    let fetched = get(&pool, "blog").await.unwrap().unwrap();
    assert_eq!(fetched.cover.as_deref(), Some("poster.jpg"));
    assert_eq!(fetched.cover_video.as_deref(), Some("loop.webm"));

    // Clearing the video keeps the image poster.
    space.cover_video = None;
    update(&pool, "blog", &space).await.unwrap();
    let fetched = get(&pool, "blog").await.unwrap().unwrap();
    assert!(fetched.cover_video.is_none());
    assert_eq!(fetched.cover.as_deref(), Some("poster.jpg"));
}

#[tokio::test]
async fn exists_false_for_missing() {
    let pool = setup().await;
    assert!(!exists(&pool, "nope").await.unwrap());
}

#[tokio::test]
async fn sections_json_round_trip() {
    let pool = setup().await;
    let mut space = test_space("blog", "Blog");
    space.sections_json =
        Some(r#"[{"type":"post_grid"},{"type":"post_hero","sidebar_count":3}]"#.into());
    insert(&pool, &space).await.unwrap();

    let fetched = get(&pool, "blog").await.unwrap().unwrap();
    assert!(fetched.sections_json.unwrap().contains("post_hero"));
}

#[tokio::test]
async fn duplicate_slug_fails() {
    let pool = setup().await;
    insert(&pool, &test_space("blog", "Blog")).await.unwrap();
    let result = insert(&pool, &test_space("blog", "Different Name")).await;
    assert!(result.is_err());
}

#[tokio::test]
async fn unicode_name_and_description() {
    let pool = setup().await;
    let mut space = test_space("cafe", "カフェ日記");
    space.description = Some("日本語の説明 🍵".into());
    insert(&pool, &space).await.unwrap();

    let fetched = get(&pool, "cafe").await.unwrap().unwrap();
    assert_eq!(fetched.name, "カフェ日記");
    assert_eq!(fetched.description.as_deref(), Some("日本語の説明 🍵"));
}

#[tokio::test]
async fn ingest_from_filesystem_basic() {
    let pool = setup().await;
    let tmp = tempfile::TempDir::new().unwrap();
    let content = tmp.path();

    // Create a space directory with _space.toml
    let blog_dir = content.join("blog");
    std::fs::create_dir_all(&blog_dir).unwrap();
    std::fs::write(
        blog_dir.join("_space.toml"),
        "name = \"My Blog\"\nspace_type = \"blog\"\nvisibility = \"public\"\n",
    )
    .unwrap();

    // Create a category directory with _category.toml
    let cat_dir = blog_dir.join("tutorials");
    std::fs::create_dir_all(&cat_dir).unwrap();
    std::fs::write(
        cat_dir.join("_category.toml"),
        "name = \"Tutorials\"\nicon = \"tutorials.svg\"\ncolor = \"#6366f1\"\n",
    )
    .unwrap();

    let (spaces, cats) = ingest_from_filesystem(&pool, content).await.unwrap();
    assert_eq!(spaces, 1);
    assert_eq!(cats, 1);

    let space = get(&pool, "blog").await.unwrap().unwrap();
    assert_eq!(space.name, "My Blog");
    assert_eq!(space.space_type, "blog");

    let cat = crate::categories::get(&pool, "blog", "tutorials")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cat.name, "Tutorials");
    assert_eq!(cat.icon.as_deref(), Some("tutorials.svg"));
    assert_eq!(cat.color.as_deref(), Some("#6366f1"));
}

#[tokio::test]
async fn ingest_idempotent() {
    let pool = setup().await;
    let tmp = tempfile::TempDir::new().unwrap();
    let content = tmp.path();

    let blog_dir = content.join("wiki");
    std::fs::create_dir_all(&blog_dir).unwrap();
    std::fs::write(blog_dir.join("_space.toml"), "name = \"Wiki\"\n").unwrap();

    let (s1, _) = ingest_from_filesystem(&pool, content).await.unwrap();
    assert_eq!(s1, 1);

    // Second call should skip existing
    let (s2, _) = ingest_from_filesystem(&pool, content).await.unwrap();
    assert_eq!(s2, 0);
}

#[tokio::test]
async fn ingest_no_toml_uses_defaults() {
    let pool = setup().await;
    let tmp = tempfile::TempDir::new().unwrap();
    let content = tmp.path();

    // Space directory with NO _space.toml
    let dir = content.join("bare-space");
    std::fs::create_dir_all(&dir).unwrap();

    // Category directory with NO _category.toml
    let cat_dir = dir.join("general");
    std::fs::create_dir_all(&cat_dir).unwrap();

    let (spaces, cats) = ingest_from_filesystem(&pool, content).await.unwrap();
    assert_eq!(spaces, 1);
    assert_eq!(cats, 1);

    let space = get(&pool, "bare-space").await.unwrap().unwrap();
    assert_eq!(space.name, "bare-space"); // slug used as fallback name
    assert_eq!(space.space_type, "blog");
    assert_eq!(space.visibility, SpaceVisibility::Public);
}

/// `_space.toml` is written by hand and its default feeds new posts, so
/// the default is read like a post's visibility: case does not matter and
/// an unknown value is private. An empty value means no default.
#[tokio::test]
async fn ingest_reads_default_visibility_like_post_visibility() {
    let pool = setup().await;
    let tmp = tempfile::TempDir::new().unwrap();
    let content = tmp.path();
    for (slug, written) in [
        ("shouted", "UNLISTED"),
        ("members", "members"),
        ("empty", ""),
        ("exact", "public"),
    ] {
        let dir = content.join(slug);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("_space.toml"),
            format!("name = \"{slug}\"\ndefault_visibility = \"{written}\"\n"),
        )
        .unwrap();
    }

    ingest_from_filesystem(&pool, content).await.unwrap();

    for (slug, stored) in [
        ("shouted", Some("unlisted")),
        ("members", Some("private")),
        ("empty", None),
        ("exact", Some("public")),
    ] {
        let space = get(&pool, slug).await.unwrap().unwrap();
        assert_eq!(space.default_visibility.as_deref(), stored, "{slug}");
    }
}

#[tokio::test]
async fn ingest_nonexistent_dir() {
    let pool = setup().await;
    let tmp = tempfile::TempDir::new().unwrap();
    let (s, c) = ingest_from_filesystem(&pool, &tmp.path().join("nope"))
        .await
        .unwrap();
    assert_eq!(s, 0);
    assert_eq!(c, 0);
}

#[tokio::test]
async fn all_optional_fields_nullable() {
    let pool = setup().await;
    let space = SpaceRow {
        slug: "minimal".into(),
        name: "Minimal".into(),
        description: None,
        theme: None,
        space_type: "blog".into(),
        layout: None,
        sections_json: None,
        cover: None,
        cover_remix_id: None,
        visibility: SpaceVisibility::Public,
        default_visibility: None,
        default_license: None,
        sort_order: 0,
        backend_name: None,
        git_remote: None,
        cover_video: None,
        card_label: None,
        accent_color: None,
        card_source: None,
        card_animation: None,
    };
    insert(&pool, &space).await.unwrap();
    let fetched = get(&pool, "minimal").await.unwrap().unwrap();
    assert!(fetched.description.is_none());
    assert!(fetched.theme.is_none());
    assert!(fetched.layout.is_none());
    assert!(fetched.sections_json.is_none());
    assert!(fetched.cover.is_none());
    assert!(fetched.cover_video.is_none());
    assert!(fetched.git_remote.is_none());
}

#[tokio::test]
async fn git_remote_round_trip() {
    let pool = setup().await;
    let mut space = test_space("blog", "Blog");
    space.git_remote = Some("public".into());
    insert(&pool, &space).await.unwrap();

    let fetched = get(&pool, "blog").await.unwrap().unwrap();
    assert_eq!(fetched.git_remote.as_deref(), Some("public"));
}

#[tokio::test]
async fn git_remote_null_by_default() {
    let pool = setup().await;
    insert(&pool, &test_space("blog", "Blog")).await.unwrap();
    let fetched = get(&pool, "blog").await.unwrap().unwrap();
    assert!(fetched.git_remote.is_none());
}

#[tokio::test]
async fn update_git_remote() {
    let pool = setup().await;
    let mut space = test_space("blog", "Blog");
    insert(&pool, &space).await.unwrap();

    space.git_remote = Some("public".into());
    update(&pool, "blog", &space).await.unwrap();
    let fetched = get(&pool, "blog").await.unwrap().unwrap();
    assert_eq!(fetched.git_remote.as_deref(), Some("public"));

    // Clear it
    space.git_remote = None;
    update(&pool, "blog", &space).await.unwrap();
    let fetched = get(&pool, "blog").await.unwrap().unwrap();
    assert!(fetched.git_remote.is_none());
}

/// The DB allows setting git_remote to a codename that doesn't exist
/// in the git_remotes table (no FK constraint — by design, since deleting
/// a codename just makes spaces fall back to local-only). Validation is
/// enforced at the API handler level instead.
#[tokio::test]
async fn db_allows_orphaned_git_remote_reference() {
    let pool = setup().await;
    let mut space = test_space("blog", "Blog");
    space.git_remote = Some("ghost".into());
    // DB accepts this — handler must validate
    insert(&pool, &space).await.unwrap();
    let fetched = get(&pool, "blog").await.unwrap().unwrap();
    assert_eq!(fetched.git_remote.as_deref(), Some("ghost"));
}

/// A space's theme assignment (`space.<slug>`) goes with the space: delete
/// removes it, and leaves every other row alone.
#[tokio::test]
async fn delete_removes_the_space_theme_assignment() {
    let pool = setup().await;
    insert(&pool, &test_space("blog", "Blog")).await.unwrap();
    insert(&pool, &test_space("blogs", "Blogs")).await.unwrap();
    crate::theme_assignments::set(&pool, "space.blog", "harbour")
        .await
        .unwrap();
    crate::theme_assignments::set(&pool, "space.blogs", "harbour")
        .await
        .unwrap();
    crate::theme_assignments::set(&pool, "login", "harbour")
        .await
        .unwrap();

    delete(&pool, "blog").await.unwrap();

    let mut rows = crate::theme_assignments::get_all(&pool).await.unwrap();
    rows.sort();
    assert_eq!(
        rows,
        vec![
            ("login".to_string(), "harbour".to_string()),
            ("space.blogs".to_string(), "harbour".to_string()),
        ]
    );
}

/// Rename moves the space's theme assignment to the new slug. A row left
/// under the new slug (from a space deleted before assignments followed
/// their space) gives way to the renamed space's own.
#[tokio::test]
async fn rename_moves_the_space_theme_assignment() {
    let pool = setup().await;
    insert(&pool, &test_space("blog", "Blog")).await.unwrap();
    crate::theme_assignments::set(&pool, "space.blog", "harbour")
        .await
        .unwrap();
    crate::theme_assignments::set(&pool, "space.journal", "stale")
        .await
        .unwrap();
    crate::theme_assignments::set(&pool, "login", "harbour")
        .await
        .unwrap();

    rename(&pool, "blog", "journal").await.unwrap();

    let mut rows = crate::theme_assignments::get_all(&pool).await.unwrap();
    rows.sort();
    assert_eq!(
        rows,
        vec![
            ("login".to_string(), "harbour".to_string()),
            ("space.journal".to_string(), "harbour".to_string()),
        ]
    );
}

/// A space without an assignment renames without taking one, including a
/// row left under the new slug.
#[tokio::test]
async fn rename_without_a_theme_assignment_adds_none() {
    let pool = setup().await;
    insert(&pool, &test_space("blog", "Blog")).await.unwrap();
    crate::theme_assignments::set(&pool, "space.journal", "stale")
        .await
        .unwrap();

    rename(&pool, "blog", "journal").await.unwrap();

    assert!(
        crate::theme_assignments::get_all(&pool)
            .await
            .unwrap()
            .is_empty()
    );
}
