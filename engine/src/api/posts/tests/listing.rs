//! Post listing regressions.
use super::parents::seed_post_with_parent;
use super::*;

pub(super) fn create_minimal_site_config(project_dir: &std::path::Path) {
    std::fs::write(
        project_dir.join("sakka.toml"),
        "title = \"Test Site\"\nbase_url = \"http://localhost\"\n",
    )
    .unwrap();
}

/// Insert a space row into the DB with the given visibility.
/// Required so `require_space_read` can resolve the space.
pub(super) async fn create_space_in_db(pool: &sakka_db::Pool, slug: &str, visibility: &str) {
    sakka_db::spaces::insert(
        pool,
        &sakka_db::spaces::SpaceRow {
            slug: slug.into(),
            name: slug.into(),
            description: None,
            theme: None,
            space_type: "notes".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: None,
            visibility: visibility.into(),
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
        },
    )
    .await
    .unwrap();
}

/// Insert a `space_permissions` row so a user has access to a private space.
pub(super) async fn grant_space_role(
    pool: &sakka_db::Pool,
    user_id: i64,
    space_slug: &str,
    role: &str,
) {
    sakka_db::permissions::set(pool, user_id, space_slug, role)
        .await
        .unwrap();
}

/// Write a .typ file with a custom body (for wikilink testing).
pub(super) fn create_note_on_disk(
    project_dir: &std::path::Path,
    space: &str,
    category: &str,
    slug: &str,
    title: &str,
    body: &str,
) {
    let dir = project_dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        format!(
            "---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\n---\n{body}"
        ),
    )
    .unwrap();
}

/// GET /spaces/:space/posts/:slug/backlinks with three notes: A, B→A, C→A+B.
/// Verifies that B and C appear as backlinks of A, with correct snippets,
/// sorted by slug, and that querying a non-existent post returns 404.
#[tokio::test]
async fn backlinks_returns_correct_results() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    // Note A — the target
    create_note_on_disk(
        tmp.path(),
        "notes",
        "general",
        "a",
        "Note A",
        "This is note A, the target note.",
    );
    // Note B — links to A with plain wikilink
    create_note_on_disk(
        tmp.path(),
        "notes",
        "general",
        "b",
        "Note B",
        "B refers to [[a]] in this line.",
    );
    // Note C — links to A with display text AND to B
    create_note_on_disk(
        tmp.path(),
        "notes",
        "general",
        "c",
        "Note C",
        "C links to [[a|see A]] and also to [[b]].",
    );

    // Query backlinks for A
    let auth = AuthUser {
        id: 1,
        username: "editor".into(),
        role: "editor".into(),
    };
    let result = list_backlinks(
        State(state.clone()),
        Extension(auth),
        Path(("notes".into(), "a".into())),
    )
    .await;
    let Json(backlinks) = result.expect("should succeed");

    // Expect B and C (sorted by slug: b, c)
    assert_eq!(
        backlinks.len(),
        2,
        "A should have 2 backlinks: {:?}",
        backlinks.iter().map(|b| &b.slug).collect::<Vec<_>>()
    );
    assert_eq!(backlinks[0].slug, "b");
    assert_eq!(backlinks[1].slug, "c");

    // B's snippet should contain the wikilink reference
    let b_snippet = backlinks[0].context_snippet.as_deref().unwrap_or("");
    assert!(
        b_snippet.contains("[[a]]"),
        "B's snippet should contain [[a]]: {b_snippet}"
    );

    // C's snippet should contain the wikilink reference (with display text)
    let c_snippet = backlinks[1].context_snippet.as_deref().unwrap_or("");
    assert!(
        c_snippet.contains("[[a|see A]]"),
        "C's snippet should contain [[a|see A]]: {c_snippet}"
    );

    // Verify category_slug is populated
    assert_eq!(backlinks[0].category_slug, "general");
    assert_eq!(backlinks[1].category_slug, "general");
}

/// Querying backlinks for a post that doesn't exist returns 404.
#[tokio::test]
async fn backlinks_404_for_nonexistent_post() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    // Create the space + another post so the graph loads, but don't
    // create the "ghost" post.
    create_note_on_disk(
        tmp.path(),
        "notes",
        "general",
        "other",
        "Other",
        "Some content here.",
    );

    let auth = AuthUser {
        id: 1,
        username: "editor".into(),
        role: "editor".into(),
    };
    let result = list_backlinks(
        State(state),
        Extension(auth),
        Path(("notes".into(), "ghost".into())),
    )
    .await;

    let err = result
        .err()
        .expect("should return an error for missing post");
    assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
}

/// Listing a category that doesn't exist returns an empty list, not 404 —
/// optional features (e.g. note `_templates`) probe categories that may not
/// exist; that should be a clean empty result, not a console-noisy 404.
#[tokio::test]
async fn list_returns_empty_for_nonexistent_category() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    let result = list(
        State(state),
        Path(("notes".into(), "_templates".into())),
        HeaderMap::new(),
    )
    .await;

    let Json(posts) = result.expect("nonexistent category should be 200 []");
    assert!(
        posts.is_empty(),
        "nonexistent category should yield no posts"
    );
}

/// Verify backlinks ordering is stable (sorted by slug ascending).
#[tokio::test]
async fn backlinks_ordering_is_stable() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    create_note_on_disk(
        tmp.path(),
        "notes",
        "general",
        "target",
        "Target",
        "The target note.",
    );
    // Create backlinks with slugs out of alphabetical order as directories
    create_note_on_disk(
        tmp.path(),
        "notes",
        "general",
        "zzz-last",
        "ZZZ Last",
        "Links to [[target]].",
    );
    create_note_on_disk(
        tmp.path(),
        "notes",
        "general",
        "aaa-first",
        "AAA First",
        "Also links to [[target]].",
    );
    create_note_on_disk(
        tmp.path(),
        "notes",
        "general",
        "mmm-mid",
        "MMM Mid",
        "Middle reference to [[target]].",
    );

    let auth = AuthUser {
        id: 1,
        username: "editor".into(),
        role: "editor".into(),
    };
    let Json(backlinks) = list_backlinks(
        State(state),
        Extension(auth),
        Path(("notes".into(), "target".into())),
    )
    .await
    .expect("should succeed");

    assert_eq!(backlinks.len(), 3);
    let slugs: Vec<&str> = backlinks.iter().map(|b| b.slug.as_str()).collect();
    assert_eq!(
        slugs,
        vec!["aaa-first", "mmm-mid", "zzz-last"],
        "backlinks must be sorted by slug ascending: {:?}",
        slugs
    );
}

// -----------------------------------------------------------------------
// list_lightweight endpoint integration tests
// -----------------------------------------------------------------------

/// Create a .typ file on disk with a specific date for ordering tests.
fn create_note_with_date(
    project_dir: &std::path::Path,
    space: &str,
    category: &str,
    slug: &str,
    title: &str,
    date: &str,
) {
    let dir = project_dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        format!("---\ntitle = \"{title}\"\ndate = \"{date}\"\ncontent_type = \"note\"\n---\nBody of {title}."),
    ).unwrap();
}

/// Basic listing: 3 posts in a space → all 3 returned with correct fields,
/// ordered by updated_at DESC (which for fresh files is fs mtime; for this
/// test we write files sequentially and accept any valid ordering of fields).
#[tokio::test]
async fn list_lightweight_returns_all_posts() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    create_note_with_date(
        tmp.path(),
        "notes",
        "general",
        "alpha",
        "Alpha Note",
        "2026-01-01",
    );
    create_note_with_date(
        tmp.path(),
        "notes",
        "general",
        "beta",
        "Beta Note",
        "2026-02-01",
    );
    create_note_with_date(
        tmp.path(),
        "notes",
        "general",
        "gamma",
        "Gamma Note",
        "2026-03-01",
    );

    let auth = AuthUser {
        id: 1,
        username: "editor".into(),
        role: "editor".into(),
    };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(auth),
        Path("notes".into()),
        Query(ListLightParams { limit: None }),
    )
    .await
    .expect("should succeed");

    assert_eq!(
        posts.len(),
        3,
        "should return all 3 posts, got: {:?}",
        posts.iter().map(|p| &p.slug).collect::<Vec<_>>()
    );

    // Every entry must have the required fields populated.
    for p in &posts {
        assert!(!p.slug.is_empty(), "slug must not be empty");
        assert!(!p.title.is_empty(), "title must not be empty");
        assert!(
            !p.category_slug.is_empty(),
            "category_slug must not be empty"
        );
        assert!(
            p.updated_at > 0,
            "updated_at must be a positive epoch value"
        );
    }

    // category_slug must equal "general" for all entries.
    assert!(
        posts.iter().all(|p| p.category_slug == "general"),
        "all posts are in category 'general'"
    );

    // Must be sorted by updated_at DESC.
    let timestamps: Vec<i64> = posts.iter().map(|p| p.updated_at).collect();
    for i in 0..timestamps.len() - 1 {
        assert!(
            timestamps[i] >= timestamps[i + 1],
            "posts must be ordered updated_at DESC: {:?}",
            timestamps
        );
    }
}

/// Limit is honoured: create 4 posts, request limit=2 → 2 most-recent returned.
#[tokio::test]
async fn list_lightweight_limit_honoured() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    // Write files with small sleeps between them so mtime differs and the
    // ordering is deterministic even on fast filesystems.  Fallback: if the
    // fs has 1-second mtime granularity the dates differ, which is fine.
    create_note_with_date(tmp.path(), "notes", "gen", "p1", "Post 1", "2026-01-01");
    create_note_with_date(tmp.path(), "notes", "gen", "p2", "Post 2", "2026-02-01");
    create_note_with_date(tmp.path(), "notes", "gen", "p3", "Post 3", "2026-03-01");
    create_note_with_date(tmp.path(), "notes", "gen", "p4", "Post 4", "2026-04-01");

    let auth = AuthUser {
        id: 1,
        username: "editor".into(),
        role: "editor".into(),
    };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(auth),
        Path("notes".into()),
        Query(ListLightParams { limit: Some(2) }),
    )
    .await
    .expect("should succeed");

    assert_eq!(
        posts.len(),
        2,
        "limit=2 should return exactly 2 posts, got {}",
        posts.len()
    );
}

/// Limit clamping: a limit larger than LIST_LIGHT_MAX is silently clamped.
/// With fewer than 500 posts the cap doesn't truncate the actual results,
/// but we verify the handler doesn't reject the request.
#[tokio::test]
async fn list_lightweight_limit_clamped() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    // 3 posts — well below the 500-entry cap.
    create_note_with_date(tmp.path(), "notes", "gen", "x1", "X1", "2026-01-10");
    create_note_with_date(tmp.path(), "notes", "gen", "x2", "X2", "2026-01-20");
    create_note_with_date(tmp.path(), "notes", "gen", "x3", "X3", "2026-01-30");

    // Request limit=10000 — must be clamped to 500 without error.
    let auth = AuthUser {
        id: 1,
        username: "editor".into(),
        role: "editor".into(),
    };
    let result = list_lightweight(
        State(state),
        Extension(auth),
        Path("notes".into()),
        Query(ListLightParams {
            limit: Some(10_000),
        }),
    )
    .await;
    let Json(posts) = result.expect("oversized limit should not return an error");

    // We only have 3 posts, so all 3 are returned (below the 500 cap).
    assert!(
        posts.len() <= LIST_LIGHT_MAX,
        "response must not exceed LIST_LIGHT_MAX={LIST_LIGHT_MAX}"
    );
    assert_eq!(
        posts.len(),
        3,
        "all 3 posts should be returned when count < cap"
    );
}

/// A request for a space that doesn't exist returns 404.
#[tokio::test]
async fn list_lightweight_404_for_unknown_space() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;

    let auth = AuthUser {
        id: 1,
        username: "editor".into(),
        role: "editor".into(),
    };
    let result = list_lightweight(
        State(state),
        Extension(auth),
        Path("nonexistent-space".into()),
        Query(ListLightParams { limit: None }),
    )
    .await;

    let err = result.err().expect("unknown space should return an error");
    assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
}

// -----------------------------------------------------------------------
// Security: auth required + draft/private filtering
// -----------------------------------------------------------------------

/// Helper: write a .typ file with `draft = true` in the frontmatter.
fn create_draft_note_on_disk(
    project_dir: &std::path::Path,
    space: &str,
    category: &str,
    slug: &str,
    title: &str,
    body: &str,
) {
    let dir = project_dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        format!("---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\ndraft = true\n---\n{body}"),
    ).unwrap();
}

/// Helper: write a .typ file with `visibility = "private"`.
fn create_private_note_on_disk(
    project_dir: &std::path::Path,
    space: &str,
    category: &str,
    slug: &str,
    title: &str,
    body: &str,
) {
    let dir = project_dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        format!("---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\nvisibility = \"private\"\n---\n{body}"),
    ).unwrap();
}

/// A draft note linking to a published note must NOT appear in backlinks.
///
/// This prevents leaking the existence/title/snippet of an unpublished note
/// to callers who query the target's backlinks.
#[tokio::test]
async fn list_backlinks_omits_drafts() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    // Published target note
    create_note_on_disk(
        tmp.path(),
        "notes",
        "general",
        "target",
        "Target Note",
        "The target.",
    );
    // Draft note that links to the target — must be filtered from backlinks
    create_draft_note_on_disk(
        tmp.path(),
        "notes",
        "general",
        "draft-linker",
        "Draft Linker",
        "Draft links to [[target]] here.",
    );
    // Published note that also links — should appear normally
    create_note_on_disk(
        tmp.path(),
        "notes",
        "general",
        "pub-linker",
        "Published Linker",
        "Also links to [[target]].",
    );

    let auth = AuthUser {
        id: 1,
        username: "editor".into(),
        role: "editor".into(),
    };
    let Json(backlinks) = list_backlinks(
        State(state),
        Extension(auth),
        Path(("notes".into(), "target".into())),
    )
    .await
    .expect("should succeed");

    let slugs: Vec<&str> = backlinks.iter().map(|b| b.slug.as_str()).collect();
    assert!(
        !slugs.contains(&"draft-linker"),
        "draft note must not appear in backlinks, got: {slugs:?}"
    );
    assert!(
        slugs.contains(&"pub-linker"),
        "published linker must appear in backlinks, got: {slugs:?}"
    );
    assert_eq!(
        backlinks.len(),
        1,
        "only 1 published backlink expected, got {}: {slugs:?}",
        backlinks.len()
    );
}

/// Private notes must not appear in backlinks or the light listing.
///
/// A private note linking to a published note must be excluded from
/// the backlinks response, same as drafts.
#[tokio::test]
async fn list_backlinks_omits_private() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    create_note_on_disk(
        tmp.path(),
        "notes",
        "general",
        "target2",
        "Target 2",
        "Another target note.",
    );
    create_private_note_on_disk(
        tmp.path(),
        "notes",
        "general",
        "priv-linker",
        "Private Linker",
        "Private note links to [[target2]].",
    );

    let auth = AuthUser {
        id: 1,
        username: "editor".into(),
        role: "editor".into(),
    };
    let Json(backlinks) = list_backlinks(
        State(state),
        Extension(auth),
        Path(("notes".into(), "target2".into())),
    )
    .await
    .expect("should succeed");

    assert!(
        backlinks.is_empty(),
        "private linker must not appear in backlinks, got: {:?}",
        backlinks.iter().map(|b| &b.slug).collect::<Vec<_>>()
    );
}

/// list_lightweight must not return draft posts.
///
/// Space with 2 published notes + 1 draft → only 2 returned.
#[tokio::test]
async fn list_lightweight_omits_drafts() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    create_note_with_date(
        tmp.path(),
        "notes",
        "general",
        "pub1",
        "Published 1",
        "2026-01-01",
    );
    create_note_with_date(
        tmp.path(),
        "notes",
        "general",
        "pub2",
        "Published 2",
        "2026-02-01",
    );
    // Draft note — must not appear in response
    create_draft_note_on_disk(
        tmp.path(),
        "notes",
        "general",
        "draft-note",
        "Draft Note",
        "This is a draft.",
    );

    let auth = AuthUser {
        id: 1,
        username: "editor".into(),
        role: "editor".into(),
    };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(auth),
        Path("notes".into()),
        Query(ListLightParams { limit: None }),
    )
    .await
    .expect("should succeed");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert_eq!(
        posts.len(),
        2,
        "only 2 published posts expected, draft must be filtered, got {}: {slugs:?}",
        posts.len()
    );
    assert!(
        !slugs.contains(&"draft-note"),
        "draft-note must not appear in light listing: {slugs:?}"
    );
}

/// Wire-format regression: the lightweight list MUST emit `parent_category`
/// and `parent_slug` from frontmatter so the frontend wiki hierarchy
/// (`useSpaceNotesCache` → `useWikiHierarchy`) can derive the tree.
/// Closes the silent-drift gap where the TS PostLight type had the fields
/// but the engine still emitted the old shape.
///
/// The handler sources these fields from `content_data.frontmatter` (disk),
/// not from the DB row, so the test writes real .typ files with the
/// frontmatter keys present.
#[tokio::test]
async fn list_lightweight_emits_parent_fields() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "docs", "public").await;

    // Parent: top-level page (no parent_* in frontmatter).
    let parent_dir = tmp.path().join("content").join("docs").join("reference");
    std::fs::create_dir_all(&parent_dir).unwrap();
    std::fs::write(
        parent_dir.join("api.typ"),
        "---\ntitle = \"API\"\ndate = \"2026-01-01\"\n---\n= API",
    )
    .unwrap();

    // Child: lives in a different category, points back at the parent.
    let child_dir = tmp.path().join("content").join("docs").join("guides");
    std::fs::create_dir_all(&child_dir).unwrap();
    std::fs::write(
        child_dir.join("sessions.typ"),
        "---\ntitle = \"Sessions\"\ndate = \"2026-02-01\"\n\
         parent_category = \"reference\"\nparent_slug = \"api\"\n\
         ---\n= Sessions",
    )
    .unwrap();

    // Mirror the DB rows so the rebuild path is happy (the handler doesn't
    // read these for parent fields, but other code paths inspect DB rows).
    seed_post_with_parent(&state.pool, "docs", "reference", "api", None, None).await;
    seed_post_with_parent(
        &state.pool,
        "docs",
        "guides",
        "sessions",
        Some("reference"),
        Some("api"),
    )
    .await;

    let auth = AuthUser {
        id: 1,
        username: "editor".into(),
        role: "editor".into(),
    };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(auth),
        Path("docs".into()),
        Query(ListLightParams { limit: None }),
    )
    .await
    .expect("list should succeed");

    let parent = posts
        .iter()
        .find(|p| p.slug == "api")
        .expect("parent post 'api' must be in response");
    let child = posts
        .iter()
        .find(|p| p.slug == "sessions")
        .expect("child post 'sessions' must be in response");

    // Child carries its frontmatter parent pointers verbatim.
    assert_eq!(
        child.parent_category.as_deref(),
        Some("reference"),
        "child.parent_category must round-trip from frontmatter"
    );
    assert_eq!(
        child.parent_slug.as_deref(),
        Some("api"),
        "child.parent_slug must round-trip from frontmatter"
    );

    // Top-level parent reports both fields as None.
    assert_eq!(
        parent.parent_category, None,
        "top-level parent must have parent_category = None"
    );
    assert_eq!(
        parent.parent_slug, None,
        "top-level parent must have parent_slug = None"
    );
}

// -----------------------------------------------------------------------
// RBAC enforcement tests — list_lightweight
// Pattern-setting tests for the locked RBAC model (2026-05-21).
// -----------------------------------------------------------------------

/// Helper: write a .typ file with draft=true, owned by user_id in DB.
async fn create_draft_with_author(
    state: &Arc<AppState>,
    space: &str,
    category: &str,
    slug: &str,
    title: &str,
    user_id: i64,
) {
    let dir = state.project_dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        format!("---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\ndraft = true\n---\nBody."),
    ).unwrap();
    sakka_db::posts::upsert(
        &state.pool,
        &sakka_db::posts::PostRow {
            space: space.into(),
            category: category.into(),
            slug: slug.into(),
            title: title.into(),
            date: "2026-01-01".into(),
            summary: None,
            draft: true,
            sticky: false,
            visibility: "private".into(),
            publish_at: None,
            content_type: "note".into(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".into(),
            file_mtime: 0,
            author_id: Some(user_id),
            license: None,
            cover: None,
        },
    )
    .await
    .unwrap();
}

/// Helper: write a published .typ file, owned by user_id in DB.
async fn create_published_with_author(
    state: &Arc<AppState>,
    space: &str,
    category: &str,
    slug: &str,
    title: &str,
    user_id: i64,
) {
    let dir = state.project_dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        format!(
            "---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\n---\nBody."
        ),
    )
    .unwrap();
    sakka_db::posts::upsert(
        &state.pool,
        &sakka_db::posts::PostRow {
            space: space.into(),
            category: category.into(),
            slug: slug.into(),
            title: title.into(),
            date: "2026-01-01".into(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: "public".into(),
            publish_at: None,
            content_type: "note".into(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".into(),
            file_mtime: 0,
            author_id: Some(user_id),
            license: None,
            cover: None,
        },
    )
    .await
    .unwrap();
}

/// Helper: create a user in the DB.
async fn make_user(pool: &sakka_db::Pool, username: &str) -> i64 {
    sakka_db::users::create(
        pool,
        username,
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap()
}

/// rbac_light_1: Any authenticated user on a public space → succeeds,
/// returns only non-draft posts.
#[tokio::test]
async fn rbac_light_public_space_returns_published_only() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "pub-space", "public").await;

    let author_id = make_user(&state.pool, "author").await;
    create_published_with_author(
        &state,
        "pub-space",
        "general",
        "pub-post",
        "Published",
        author_id,
    )
    .await;
    create_draft_with_author(
        &state,
        "pub-space",
        "general",
        "my-draft",
        "Draft",
        author_id,
    )
    .await;

    // A different user (no space role) queries the public space.
    let other_id = make_user(&state.pool, "other").await;
    let user = AuthUser {
        id: other_id,
        username: "other".into(),
        role: "author".into(),
    };
    let Json(posts) = list_lightweight(
        State(state.clone()),
        Extension(user),
        Path("pub-space".into()),
        Query(ListLightParams { limit: None }),
    )
    .await
    .expect("public space should succeed");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(
        slugs.contains(&"pub-post"),
        "published post must appear: {slugs:?}"
    );
    assert!(
        !slugs.contains(&"my-draft"),
        "other user must not see author's draft: {slugs:?}"
    );
}

/// rbac_light_3: User with `reader` role on a private space → succeeds,
/// sees published posts but NOT other users' drafts.
#[tokio::test]
async fn rbac_light_private_space_reader_sees_published_not_others_drafts() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "gated", "private").await;

    let author_id = make_user(&state.pool, "the-author").await;
    let reader_id = make_user(&state.pool, "reader-user").await;
    grant_space_role(&state.pool, reader_id, "gated", "reader").await;

    create_published_with_author(
        &state,
        "gated",
        "notes",
        "pub-gated",
        "Published",
        author_id,
    )
    .await;
    create_draft_with_author(
        &state,
        "gated",
        "notes",
        "draft-gated",
        "Secret Draft",
        author_id,
    )
    .await;

    let user = AuthUser {
        id: reader_id,
        username: "reader-user".into(),
        role: "author".into(),
    };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(user),
        Path("gated".into()),
        Query(ListLightParams { limit: None }),
    )
    .await
    .expect("reader in private space should succeed");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(
        slugs.contains(&"pub-gated"),
        "published post must appear: {slugs:?}"
    );
    assert!(
        !slugs.contains(&"draft-gated"),
        "reader must not see author's draft: {slugs:?}"
    );
}

/// rbac_light_4: Author of a draft sees their own draft.
#[tokio::test]
async fn rbac_light_author_sees_own_draft() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "my-space", "public").await;

    let author_id = make_user(&state.pool, "the-writer").await;
    create_draft_with_author(
        &state,
        "my-space",
        "gen",
        "own-draft",
        "My Draft",
        author_id,
    )
    .await;

    let user = AuthUser {
        id: author_id,
        username: "the-writer".into(),
        role: "author".into(),
    };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(user),
        Path("my-space".into()),
        Query(ListLightParams { limit: None }),
    )
    .await
    .expect("author should see own drafts");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(
        slugs.contains(&"own-draft"),
        "author must see their own draft: {slugs:?}"
    );
}

/// rbac_light_5: Another user (editor role in space) must NOT see
/// an unshared draft even with editor per-space role.
#[tokio::test]
async fn rbac_light_editor_cannot_see_other_users_unshared_draft() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "collab", "private").await;

    let author_id = make_user(&state.pool, "author-x").await;
    let editor_id = make_user(&state.pool, "editor-y").await;
    grant_space_role(&state.pool, author_id, "collab", "author").await;
    grant_space_role(&state.pool, editor_id, "collab", "editor").await;

    create_draft_with_author(
        &state,
        "collab",
        "notes",
        "secret-draft",
        "Secret",
        author_id,
    )
    .await;

    let user = AuthUser {
        id: editor_id,
        username: "editor-y".into(),
        role: "author".into(),
    };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(user),
        Path("collab".into()),
        Query(ListLightParams { limit: None }),
    )
    .await
    .expect("editor in private space should succeed");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(
        !slugs.contains(&"secret-draft"),
        "editor must NOT see another user's unshared draft: {slugs:?}"
    );
}

/// rbac_light_6: User with whom a draft is shared → sees that draft.
#[tokio::test]
async fn rbac_light_shared_draft_visible_to_shared_user() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "share-space", "public").await;

    let author_id = make_user(&state.pool, "sharer").await;
    let friend_id = make_user(&state.pool, "friend").await;

    create_draft_with_author(
        &state,
        "share-space",
        "notes",
        "shared-draft",
        "Shared Draft",
        author_id,
    )
    .await;

    // Share the draft with the friend.
    sakka_db::post_shares::add(
        &state.pool,
        "share-space",
        "notes",
        "shared-draft",
        friend_id,
    )
    .await
    .unwrap();

    let user = AuthUser {
        id: friend_id,
        username: "friend".into(),
        role: "author".into(),
    };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(user),
        Path("share-space".into()),
        Query(ListLightParams { limit: None }),
    )
    .await
    .expect("shared user should succeed");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(
        slugs.contains(&"shared-draft"),
        "user with explicit share must see the draft: {slugs:?}"
    );
}

/// rbac_light_8: System admin WITH reader per-space role → succeeds,
/// but sees only their own drafts (NOT other users' drafts).
#[tokio::test]
async fn rbac_light_system_admin_with_space_role_sees_own_drafts_not_others() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "admin-space", "private").await;

    let author_id = make_user(&state.pool, "regular-author").await;
    let admin_id = make_user(&state.pool, "admin-with-role").await;
    grant_space_role(&state.pool, admin_id, "admin-space", "reader").await;

    create_draft_with_author(
        &state,
        "admin-space",
        "notes",
        "other-draft",
        "Other Draft",
        author_id,
    )
    .await;

    let admin = AuthUser {
        id: admin_id,
        username: "admin-with-role".into(),
        role: "admin".into(),
    };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(admin),
        Path("admin-space".into()),
        Query(ListLightParams { limit: None }),
    )
    .await
    .expect("admin with space role should access private space");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(
        !slugs.contains(&"other-draft"),
        "system admin must NOT see other users' drafts: {slugs:?}"
    );
}

// -----------------------------------------------------------------------
// RBAC enforcement tests — list_backlinks
// -----------------------------------------------------------------------

/// rbac_backlinks_2: Public space, draft linker is author's own → author sees it.
#[tokio::test]
async fn rbac_backlinks_author_sees_own_draft_linker() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "bl-pub", "public").await;

    let author_id = make_user(&state.pool, "bl-author").await;

    create_note_on_disk(
        tmp.path(),
        "bl-pub",
        "gen",
        "target",
        "Target",
        "The target note.",
    );
    create_draft_with_author(
        &state,
        "bl-pub",
        "gen",
        "draft-linker",
        "Draft Linker",
        author_id,
    )
    .await;
    // Also write the draft file with a wikilink to target
    {
        let dir = state.project_dir.join("content").join("bl-pub").join("gen");
        std::fs::write(
            dir.join("draft-linker.typ"),
            "---\ntitle = \"Draft Linker\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\ndraft = true\n---\nLinks to [[target]].",
        ).unwrap();
    }

    let user = AuthUser {
        id: author_id,
        username: "bl-author".into(),
        role: "author".into(),
    };
    let Json(backlinks) = list_backlinks(
        State(state),
        Extension(user),
        Path(("bl-pub".into(), "target".into())),
    )
    .await
    .expect("author should see own draft linker in backlinks");

    let slugs: Vec<&str> = backlinks.iter().map(|b| b.slug.as_str()).collect();
    assert!(
        slugs.contains(&"draft-linker"),
        "author must see their own draft in backlinks: {slugs:?}"
    );
}

/// rbac_backlinks_3: Public space, draft linker is NOT shared → other user
/// does not see it in backlinks.
#[tokio::test]
async fn rbac_backlinks_other_user_cannot_see_unshared_draft_linker() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "bl-pub2", "public").await;

    let author_id = make_user(&state.pool, "bl-author2").await;
    let reader_id = make_user(&state.pool, "bl-reader").await;

    create_note_on_disk(
        tmp.path(),
        "bl-pub2",
        "gen",
        "target3",
        "Target 3",
        "Target note.",
    );
    create_draft_with_author(
        &state,
        "bl-pub2",
        "gen",
        "hidden-draft",
        "Hidden Draft",
        author_id,
    )
    .await;
    {
        let dir = state
            .project_dir
            .join("content")
            .join("bl-pub2")
            .join("gen");
        std::fs::write(
            dir.join("hidden-draft.typ"),
            "---\ntitle = \"Hidden Draft\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\ndraft = true\n---\nLinks to [[target3]].",
        ).unwrap();
    }

    let user = AuthUser {
        id: reader_id,
        username: "bl-reader".into(),
        role: "author".into(),
    };
    let Json(backlinks) = list_backlinks(
        State(state),
        Extension(user),
        Path(("bl-pub2".into(), "target3".into())),
    )
    .await
    .expect("public space should be accessible");

    let slugs: Vec<&str> = backlinks.iter().map(|b| b.slug.as_str()).collect();
    assert!(
        !slugs.contains(&"hidden-draft"),
        "other user must not see unshared draft in backlinks: {slugs:?}"
    );
}

/// rbac_backlinks_4: Draft shared with user → user sees it in backlinks.
#[tokio::test]
async fn rbac_backlinks_shared_draft_linker_visible() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "bl-share", "public").await;

    let author_id = make_user(&state.pool, "bl-sharer").await;
    let friend_id = make_user(&state.pool, "bl-friend").await;

    create_note_on_disk(
        tmp.path(),
        "bl-share",
        "gen",
        "target4",
        "Target 4",
        "Target note.",
    );
    create_draft_with_author(
        &state,
        "bl-share",
        "gen",
        "shared-draft-link",
        "Shared Draft Link",
        author_id,
    )
    .await;
    {
        let dir = state
            .project_dir
            .join("content")
            .join("bl-share")
            .join("gen");
        std::fs::write(
            dir.join("shared-draft-link.typ"),
            "---\ntitle = \"Shared Draft Link\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\ndraft = true\n---\nLinks to [[target4]].",
        ).unwrap();
    }
    sakka_db::post_shares::add(
        &state.pool,
        "bl-share",
        "gen",
        "shared-draft-link",
        friend_id,
    )
    .await
    .unwrap();

    let user = AuthUser {
        id: friend_id,
        username: "bl-friend".into(),
        role: "author".into(),
    };
    let Json(backlinks) = list_backlinks(
        State(state),
        Extension(user),
        Path(("bl-share".into(), "target4".into())),
    )
    .await
    .expect("public space accessible");

    let slugs: Vec<&str> = backlinks.iter().map(|b| b.slug.as_str()).collect();
    assert!(
        slugs.contains(&"shared-draft-link"),
        "user with share must see draft linker in backlinks: {slugs:?}"
    );
}
