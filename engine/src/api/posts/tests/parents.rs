//! Post parents regressions.
use super::*;

// ── validate_parent_assignment ─────────────────────────────────────────

/// Seed a DB post row *with* a parent pointer so that walk_ancestors can
/// follow the chain during cycle-detection tests.
pub(super) async fn seed_post_with_parent(
    pool: &sakka_db::Pool,
    space: &str,
    category: &str,
    slug: &str,
    parent_category: Option<&str>,
    parent_slug: Option<&str>,
) {
    sakka_db::posts::upsert(
        pool,
        &sakka_db::posts::PostRow {
            space: space.into(),
            category: category.into(),
            slug: slug.into(),
            title: slug.into(),
            date: "2026-01-01".into(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: PostVisibility::Public,
            publish_at: None,
            content_type: "post".into(),
            parent_category: parent_category.map(str::to_owned),
            parent_slug: parent_slug.map(str::to_owned),
            tags: "[]".into(),
            file_mtime: 0,
            author_id: None,
            license: None,
            cover: None,
        },
    )
    .await
    .unwrap();
}

/// Both parent fields None → no error (top-level page).
#[tokio::test]
async fn parent_none_none_is_valid() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let result = validate_parent_assignment(&state, "docs", "general", "my-page", None, None).await;
    assert!(result.is_ok(), "top-level page should be valid");
}

/// Supplying only parent_category (no slug) → 400.
#[tokio::test]
async fn parent_category_only_is_rejected() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let result =
        validate_parent_assignment(&state, "docs", "general", "my-page", Some("guides"), None)
            .await;
    let err = result
        .err()
        .unwrap_or_else(|| panic!("mixed parent fields should be rejected"));
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

/// Supplying only parent_slug (no category) → 400.
#[tokio::test]
async fn parent_slug_only_is_rejected() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let result =
        validate_parent_assignment(&state, "docs", "general", "my-page", None, Some("intro")).await;
    let err = result
        .err()
        .unwrap_or_else(|| panic!("mixed parent fields should be rejected"));
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

/// A post cannot list itself as its own parent → 400.
#[tokio::test]
async fn self_reference_is_rejected() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let result = validate_parent_assignment(
        &state,
        "docs",
        "general",
        "my-page",
        Some("general"),
        Some("my-page"),
    )
    .await;
    let err = result
        .err()
        .unwrap_or_else(|| panic!("self-reference should be rejected"));
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

/// Same slug, different category → NOT a self-reference; should fail for
/// a different reason (parent doesn't exist on disk) — but crucially must
/// NOT be treated as a self-reference.
#[tokio::test]
async fn same_slug_different_category_is_not_self_ref() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // Parent is in "other" category (file absent); expect 404, not 400.
    let result =
        validate_parent_assignment(&state, "docs", "general", "api", Some("other"), Some("api"))
            .await;
    let err = result
        .err()
        .unwrap_or_else(|| panic!("missing parent should produce an error"));
    assert_eq!(
        err.0,
        axum::http::StatusCode::NOT_FOUND,
        "cross-category same-slug must produce 404 (not 400 self-ref)"
    );
}

/// Parent file absent on disk → 404.
#[tokio::test]
async fn missing_parent_file_is_not_found() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // No file created for (docs/guides/intro.typ)
    let result = validate_parent_assignment(
        &state,
        "docs",
        "general",
        "child",
        Some("guides"),
        Some("intro"),
    )
    .await;
    let err = result
        .err()
        .unwrap_or_else(|| panic!("absent parent should produce 404"));
    assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
}

/// Parent exists on disk (same category) → no error.
#[tokio::test]
async fn valid_parent_same_category_is_accepted() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // Seed parent file on disk; no DB row needed for non-cycle checks.
    create_post_on_disk(tmp.path(), "docs", "general", "parent");
    let result = validate_parent_assignment(
        &state,
        "docs",
        "general",
        "child",
        Some("general"),
        Some("parent"),
    )
    .await;
    assert!(
        result.is_ok(),
        "valid same-category parent should be accepted"
    );
}

/// Parent exists on disk in a different category → no error.
#[tokio::test]
async fn valid_parent_different_category_is_accepted() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_post_on_disk(tmp.path(), "docs", "guides", "intro");
    let result = validate_parent_assignment(
        &state,
        "docs",
        "general",
        "child",
        Some("guides"),
        Some("intro"),
    )
    .await;
    assert!(
        result.is_ok(),
        "valid cross-category parent should be accepted"
    );
}

/// Cycle detection: during CREATE the new post has no DB row yet, so it
/// cannot appear in any existing ancestry chain.  walk_ancestors(parent)
/// will walk upward through existing rows and stop at a missing node.
///
/// This test documents the behavior: a would-be cycle that includes the
/// new slug is NOT detected at create time because the new post is absent
/// from the DB.  The check is structurally a no-op for `create` (it
/// matters for `update`/reparenting where the post already has a DB row).
///
/// Setup: grandparent.parent = parent (existing chain), grandparent also
/// has a dangling pointer to "child" via a second path — but walk from
/// "parent" stops at grandparent's real parent, not through child.
///
/// Concrete case: parent → grandparent (top-level, no further parent).
/// walk_ancestors("parent") = [grandparent, parent] — no child entry.
/// Result: Ok(()) — no cycle detected, because child doesn't exist in DB.
#[tokio::test]
async fn cycle_check_noop_on_create_same_category() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    create_post_on_disk(tmp.path(), "docs", "general", "parent");
    create_post_on_disk(tmp.path(), "docs", "general", "grandparent");

    // DB: parent → grandparent (top-level)
    seed_post_with_parent(
        &state.pool,
        "docs",
        "general",
        "parent",
        Some("general"),
        Some("grandparent"),
    )
    .await;
    seed_post_with_parent(&state.pool, "docs", "general", "grandparent", None, None).await;

    // "child" doesn't exist in DB yet.  walk_ancestors("parent") returns
    // [grandparent, parent] — never reaches child.
    let result = validate_parent_assignment(
        &state,
        "docs",
        "general",
        "child",
        Some("general"),
        Some("parent"),
    )
    .await;
    assert!(
        result.is_ok(),
        "new post cannot be in any existing ancestor chain; no cycle detected"
    );
}

/// Same structural observation for cross-category: a new post in
/// reference/api whose would-be parent lives in guides/intro cannot
/// be detected as a cycle at create time.
#[tokio::test]
async fn cycle_check_noop_on_create_cross_category() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    create_post_on_disk(tmp.path(), "docs", "guides", "intro");
    create_post_on_disk(tmp.path(), "docs", "guides", "overview");

    // DB: guides/intro → guides/overview (top-level)
    seed_post_with_parent(
        &state.pool,
        "docs",
        "guides",
        "intro",
        Some("guides"),
        Some("overview"),
    )
    .await;
    seed_post_with_parent(&state.pool, "docs", "guides", "overview", None, None).await;

    // "reference/api" doesn't exist in DB.  walk_ancestors("guides/intro")
    // = [guides/overview, guides/intro] — no reference/api entry.
    let result = validate_parent_assignment(
        &state,
        "docs",
        "reference",
        "api",
        Some("guides"),
        Some("intro"),
    )
    .await;
    assert!(
        result.is_ok(),
        "new post cannot be in any existing ancestor chain; no cycle detected"
    );
}

/// Confirm that the cycle check CAN fire when the new post's (category,
/// slug) already appears as a DB row (e.g. from a prior upsert or a
/// future update scenario).  This verifies the comparison logic is correct
/// and covers the update-reparenting use case.
///
/// DB state: would-be-parent's ancestors include (general, existing-child).
/// Simulates reparenting an existing node rather than creating a new one.
#[tokio::test]
async fn cycle_check_fires_when_slug_exists_in_db() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    create_post_on_disk(tmp.path(), "docs", "general", "parent");
    create_post_on_disk(tmp.path(), "docs", "general", "grandparent");

    // DB: parent → grandparent → existing-child (the "new" slug already has a row)
    seed_post_with_parent(
        &state.pool,
        "docs",
        "general",
        "parent",
        Some("general"),
        Some("grandparent"),
    )
    .await;
    seed_post_with_parent(
        &state.pool,
        "docs",
        "general",
        "grandparent",
        Some("general"),
        Some("existing-child"),
    )
    .await;
    // "existing-child" has its own DB row (already in the tree)
    seed_post_with_parent(&state.pool, "docs", "general", "existing-child", None, None).await;

    let result = validate_parent_assignment(
        &state,
        "docs",
        "general",
        "existing-child",
        Some("general"),
        Some("parent"),
    )
    .await;
    let err = result
        .err()
        .unwrap_or_else(|| panic!("cycle through existing DB row must be rejected"));
    assert_eq!(
        err.0,
        axum::http::StatusCode::CONFLICT,
        "cycle must return 409 when slug already in DB ancestry, got {}",
        err.0
    );
}

/// Cross-category variant of the above: cycle fires when the slug already
/// has a DB row and appears in the ancestor chain via a different category.
#[tokio::test]
async fn cycle_check_fires_cross_category_when_slug_exists_in_db() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    create_post_on_disk(tmp.path(), "docs", "guides", "intro");
    create_post_on_disk(tmp.path(), "docs", "guides", "overview");

    // DB: guides/intro → guides/overview → reference/existing-api
    seed_post_with_parent(
        &state.pool,
        "docs",
        "guides",
        "intro",
        Some("guides"),
        Some("overview"),
    )
    .await;
    seed_post_with_parent(
        &state.pool,
        "docs",
        "guides",
        "overview",
        Some("reference"),
        Some("existing-api"),
    )
    .await;
    seed_post_with_parent(&state.pool, "docs", "reference", "existing-api", None, None).await;

    let result = validate_parent_assignment(
        &state,
        "docs",
        "reference",
        "existing-api",
        Some("guides"),
        Some("intro"),
    )
    .await;
    let err = result
        .err()
        .unwrap_or_else(|| panic!("cross-category cycle must be rejected"));
    assert_eq!(
        err.0,
        axum::http::StatusCode::CONFLICT,
        "cross-category cycle must return 409, got {}",
        err.0
    );
}

/// Regression canary: two distinct posts that share a slug across different
/// categories must NOT trigger a false-positive cycle error.
///
/// The cycle check MUST compare (category, slug) PAIRS — slug-only comparison
/// would false-positive here and block a perfectly legal parent assignment.
///
/// Scenario:
///   - (reference, api)   — a real post
///   - (guides, api)      — a separate post that happens to share the slug
///   - (reference, sessions) with parent (reference, api)
///     so the ancestry chain contains (reference, api)
///
/// Assigning (guides, api)'s parent to (reference, sessions) is legal:
///   walk sessions → api; chain has (reference, api).
///   Slug-only: "api" found → false cycle rejection.
///   Pair comparison: (reference, api) ≠ (guides, api) → correctly accepted.
#[tokio::test]
async fn cycle_check_does_not_false_positive_on_cross_category_slug_collision() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    // (reference, api) — real post, root
    seed_post_with_parent(&state.pool, "docs", "reference", "api", None, None).await;
    // (guides, api) — distinct post, same slug, different category
    seed_post_with_parent(&state.pool, "docs", "guides", "api", None, None).await;
    // (reference, sessions) — its parent is (reference, api)
    seed_post_with_parent(
        &state.pool,
        "docs",
        "reference",
        "sessions",
        Some("reference"),
        Some("api"),
    )
    .await;

    // The parent post (reference, sessions) must exist on disk for the
    // parent-exists check to pass.
    create_post_on_disk(tmp.path(), "docs", "reference", "sessions");

    // Assign (guides, api)'s parent to (reference, sessions).
    // The ancestry walk: sessions → api (both in "reference").
    // Chain contains (reference, api). We are assigning (guides, api).
    // Pair (reference, api) ≠ (guides, api) → no cycle → must be Ok.
    let result = validate_parent_assignment(
        &state,
        "docs",
        "guides",          // category of the post being updated
        "api",             // slug of the post being updated
        Some("reference"), // desired parent_category
        Some("sessions"),  // desired parent_slug
    )
    .await;

    assert!(
        result.is_ok(),
        "slug collision across categories must NOT produce a false cycle; got: {:?}",
        result.err()
    );
}

// ── update handler: parent validation + slug-rename cascade ──────────────

/// Updating a post to point at a nonexistent parent must be rejected (404).
///
/// Exercises the `validate_parent_assignment` call in the post `update`
/// handler (`posts/mutations.rs`).
#[tokio::test]
async fn update_validates_parent_change() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "author_upd1",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "docs", "author")
        .await
        .unwrap();

    // Seed P1 (no parent).
    create_post_on_disk(tmp.path(), "docs", "general", "p1");
    create_post_in_db(&state.pool, "docs", "general", "p1", user_id).await;

    // Call update: set parent to a nonexistent post (ghost/missing).
    // The .typ file for ghost/missing does NOT exist on disk.
    let auth_user = AuthUser {
        id: user_id,
        username: "author_upd1".into(),
        role: "admin".into(),
    };
    let result = update(
        State(state.clone()),
        Extension(auth_user),
        Path(("docs".into(), "general".into(), "p1".into())),
        Json(UpdatePost {
            parent_category: Some("general".into()),
            parent_slug: Some("missing".into()),
            ..Default::default()
        }),
    )
    .await;

    let err = result
        .err()
        .unwrap_or_else(|| panic!("pointing at nonexistent parent must be rejected"));
    assert_eq!(
        err.0,
        axum::http::StatusCode::NOT_FOUND,
        "nonexistent parent must produce 404, got {}",
        err.0
    );
}

/// Reparenting A → B when B's ancestor chain already contains A must be
/// rejected as a cycle.
///
/// This is the REAL cycle scenario for `update`: walk_ancestors(B) returns
/// [A, B] because B's parent is A.  Setting A's parent to B would mean
/// walk_ancestors(B) finds (category, A) → cycle detected (409).
#[tokio::test]
async fn update_rejects_cycle_when_reparenting() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "docs").await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "author_upd2",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "docs", "author")
        .await
        .unwrap();

    // Seed A (top-level) and B (parent = A) on disk and in DB.
    create_post_on_disk(tmp.path(), "docs", "general", "node-a");
    create_post_on_disk(tmp.path(), "docs", "general", "node-b");
    create_post_in_db(&state.pool, "docs", "general", "node-a", user_id).await;
    // B already has parent = A in the DB so walk_ancestors("node-b") = ["node-a"].
    seed_post_with_parent(
        &state.pool,
        "docs",
        "general",
        "node-b",
        Some("general"),
        Some("node-a"),
    )
    .await;

    // Try to update A so its parent points to B.
    // walk_ancestors("node-b") reaches ["node-a"], which is the post being
    // updated → cycle.
    let auth_user = AuthUser {
        id: user_id,
        username: "author_upd2".into(),
        role: "admin".into(),
    };
    let result = update(
        State(state.clone()),
        Extension(auth_user),
        Path(("docs".into(), "general".into(), "node-a".into())),
        Json(UpdatePost {
            parent_category: Some("general".into()),
            parent_slug: Some("node-b".into()),
            ..Default::default()
        }),
    )
    .await;

    let err = result
        .err()
        .unwrap_or_else(|| panic!("cycle reparenting must be rejected"));
    assert_eq!(
        err.0,
        axum::http::StatusCode::CONFLICT,
        "cycle must produce 409, got {}",
        err.0
    );
}

/// Renaming a post's slug must cascade to any children whose parent_slug
/// pointed at the old slug.
///
/// Setup: api (top-level) + auth (child of api).
/// Action: rename api → api-v2.
/// Expected: auth.parent_slug == "api-v2" in the DB.
#[tokio::test]
async fn update_cascades_slug_rename_to_children() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state, "docs").await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "author_upd3",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "docs", "author")
        .await
        .unwrap();

    // Seed api (top-level) and auth (child of api).
    create_post_on_disk(tmp.path(), "docs", "reference", "api");
    create_post_on_disk(tmp.path(), "docs", "reference", "auth");
    create_post_in_db(&state.pool, "docs", "reference", "api", user_id).await;
    seed_post_with_parent(
        &state.pool,
        "docs",
        "reference",
        "auth",
        Some("reference"),
        Some("api"),
    )
    .await;

    // Rename api → api-v2 via the update handler.
    let auth_user = AuthUser {
        id: user_id,
        username: "author_upd3".into(),
        role: "admin".into(),
    };
    let result = update(
        State(state.clone()),
        Extension(auth_user),
        Path(("docs".into(), "reference".into(), "api".into())),
        Json(UpdatePost {
            slug: Some("api-v2".into()),
            ..Default::default()
        }),
    )
    .await;
    assert!(
        result.is_ok(),
        "slug rename must succeed: {:?}",
        result.err()
    );

    // Verify cascade: children_of("api-v2") must now include "auth", which
    // means auth's parent_slug was retargeted from "api" → "api-v2".
    let children = sakka_db::posts::children_of(&state.pool, "docs", "reference", "api-v2")
        .await
        .expect("children_of must succeed");
    assert!(
        children.iter().any(|r| r.slug == "auth"),
        "auth must appear as a child of api-v2 after cascade; got {:?}",
        children.iter().map(|r| &r.slug).collect::<Vec<_>>()
    );
}

/// Attempting to set a post's parent to itself via `update` must be
/// rejected as a self-reference (400).
///
/// This covers the self-reference branch of validate_parent_assignment in
/// the update path — the branch is identical to create but is now reached
/// via a PATCH on an existing post.
#[tokio::test]
async fn update_self_reference_rejected() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "docs").await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "author_upd4",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "docs", "author")
        .await
        .unwrap();

    // Seed post X (top-level, no parent).
    create_post_on_disk(tmp.path(), "docs", "general", "post-x");
    create_post_in_db(&state.pool, "docs", "general", "post-x", user_id).await;

    // Try to set X's parent to X itself.
    let auth_user = AuthUser {
        id: user_id,
        username: "author_upd4".into(),
        role: "admin".into(),
    };
    let result = update(
        State(state.clone()),
        Extension(auth_user),
        Path(("docs".into(), "general".into(), "post-x".into())),
        Json(UpdatePost {
            parent_category: Some("general".into()),
            parent_slug: Some("post-x".into()),
            ..Default::default()
        }),
    )
    .await;

    let err = result
        .err()
        .unwrap_or_else(|| panic!("self-reference via update must be rejected"));
    assert_eq!(
        err.0,
        axum::http::StatusCode::BAD_REQUEST,
        "self-reference must produce 400, got {}",
        err.0
    );
}

/// Renaming a post's slug AND setting its parent to the new slug in the
/// same request must be rejected as a self-reference (400).
///
/// Regression test: previously `validate_parent_assignment` was called
/// with the OLD slug, so the self-reference check `(pc == category && ps
/// == slug)` compared the would-be parent ("bar") against the existing
/// slug ("foo") and missed the case.  With the fix, the new-slug
/// computation is hoisted above the validation block and the check sees
/// the would-be final identity ("bar" == "bar") → 400.
#[tokio::test]
async fn update_self_reference_via_simultaneous_rename_rejected() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "docs").await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "author_upd5",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "docs", "author")
        .await
        .unwrap();

    // Seed foo (top-level, no parent) in category "notes".
    create_post_on_disk(tmp.path(), "docs", "notes", "foo");
    create_post_in_db(&state.pool, "docs", "notes", "foo", user_id).await;

    // PATCH foo: rename slug to "bar" AND set parent to (notes, bar).
    // After the hoist this must be detected as a self-reference because
    // the validation now sees the would-be new slug ("bar").
    let auth_user = AuthUser {
        id: user_id,
        username: "author_upd5".into(),
        role: "admin".into(),
    };
    let result = update(
        State(state.clone()),
        Extension(auth_user),
        Path(("docs".into(), "notes".into(), "foo".into())),
        Json(UpdatePost {
            slug: Some("bar".into()),
            parent_category: Some("notes".into()),
            parent_slug: Some("bar".into()),
            ..Default::default()
        }),
    )
    .await;

    let err = result
        .err()
        .unwrap_or_else(|| panic!("rename-to-self + parent-to-new-self must be rejected"));
    assert_eq!(
        err.0,
        axum::http::StatusCode::BAD_REQUEST,
        "self-reference via simultaneous rename must produce 400, got {}",
        err.0
    );
}

/// Hard-deleting a parent from .trash/ must orphan its children — clear
/// their `parent_category` + `parent_slug` so they render as top-level.
/// Soft-trash (the first delete call) must NOT touch the children's refs
/// so that a restore could re-attach the subtree.
///
/// Flow:
/// 1. Seed parent + child (child.parent_slug = "parent_post").
/// 2. Soft-delete parent via posts::delete — moves file to .trash/,
///    removes parent's DB row, BUT child's parent_slug must stay set.
/// 3. Hard-delete parent via trash::destroy — purges the file and calls
///    orphan_children, child's parent_* must now be NULL.
#[tokio::test]
async fn trash_destroy_orphans_children() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state, "docs").await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "trash_orphan_admin",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "docs", "author")
        .await
        .unwrap();

    // Seed parent (top-level) + child (parent = parent_post).
    create_post_on_disk(tmp.path(), "docs", "general", "parent_post");
    create_post_on_disk(tmp.path(), "docs", "general", "child_post");
    create_post_in_db(&state.pool, "docs", "general", "parent_post", user_id).await;
    seed_post_with_parent(
        &state.pool,
        "docs",
        "general",
        "child_post",
        Some("general"),
        Some("parent_post"),
    )
    .await;

    let auth_user = AuthUser {
        id: user_id,
        username: "trash_orphan_admin".into(),
        role: "admin".into(),
    };

    // Step 1: soft-delete parent. This moves the file to .trash/ and
    // removes parent's DB row, but must NOT touch the child's refs.
    let headers = current_headers(&state, &auth_user).await;
    let _ = delete(
        State(state.clone()),
        Extension(auth_user.clone()),
        Path(("docs".into(), "general".into(), "parent_post".into())),
        headers.clone(),
    )
    .await
    .expect("soft delete must succeed");

    // Verify child still points at the (now trashed) parent — children_of
    // still returns it because child.parent_slug is unchanged.
    let children_after_soft =
        sakka_db::posts::children_of(&state.pool, "docs", "general", "parent_post")
            .await
            .expect("children_of must succeed");
    assert!(
        children_after_soft.iter().any(|r| r.slug == "child_post"),
        "soft-trash must leave child's parent refs intact so restore can re-attach; got {:?}",
        children_after_soft
            .iter()
            .map(|r| &r.slug)
            .collect::<Vec<_>>()
    );

    // Step 2: hard-delete parent from trash. This must orphan the child.
    let _ = crate::api::trash::destroy(
        State(state.clone()),
        crate::api::write_authority::WriteAuthority::for_test_headers(
            auth_user,
            &headers,
            crate::api::policy::AuthLevel::Admin,
            Some("docs"),
        ),
        Path(("docs".into(), "general".into(), "parent_post".into())),
    )
    .await
    .expect("hard purge must succeed");

    // Verify child is now orphaned: children_of("parent_post") must be
    // empty because the child's parent_category + parent_slug were
    // cleared by orphan_children.
    let children_after_purge =
        sakka_db::posts::children_of(&state.pool, "docs", "general", "parent_post")
            .await
            .expect("children_of must succeed");
    assert!(
        children_after_purge.is_empty(),
        "hard-purging the parent must orphan children (parent_* both NULL); \
         got children still pointing at parent: {:?}",
        children_after_purge
            .iter()
            .map(|r| &r.slug)
            .collect::<Vec<_>>()
    );
}

/// Soft-trashing a parent and then restoring it must leave the wiki
/// subtree intact — the child's `parent_category`/`parent_slug` refs
/// are never cleared during soft-delete (only during hard-purge), so
/// once the parent's row is re-`upsert`ed by `trash::restore`,
/// `children_of` resolves the child to the restored parent again.
///
/// This is the symmetric counterpart to `trash_destroy_orphans_children`:
/// hard-delete orphans, soft-delete + restore re-attaches.
///
/// Flow:
/// 1. Seed parent + child (child.parent_slug = "parent_post").
/// 2. Soft-delete parent via posts::delete.
/// 3. Verify child still points at the trashed parent (refs intact).
/// 4. Restore parent via trash::restore.
/// 5. Verify parent's DB row is back AND children_of still returns child
///    — proving the subtree re-attached after the round trip.
#[tokio::test]
async fn soft_trash_then_restore_preserves_child_subtree() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state, "docs").await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "restore_admin",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "docs", "author")
        .await
        .unwrap();

    // Seed parent (top-level) + child (parent = parent_post).
    create_post_on_disk(tmp.path(), "docs", "general", "parent_post");
    create_post_on_disk(tmp.path(), "docs", "general", "child_post");
    create_post_in_db(&state.pool, "docs", "general", "parent_post", user_id).await;
    seed_post_with_parent(
        &state.pool,
        "docs",
        "general",
        "child_post",
        Some("general"),
        Some("parent_post"),
    )
    .await;

    let auth_user = AuthUser {
        id: user_id,
        username: "restore_admin".into(),
        role: "admin".into(),
    };

    // Step 1: soft-delete parent. File moves to .trash/, parent's DB
    // row is removed, but child.parent_slug must stay set.
    let headers = current_headers(&state, &auth_user).await;
    let _ = delete(
        State(state.clone()),
        Extension(auth_user.clone()),
        Path(("docs".into(), "general".into(), "parent_post".into())),
        headers.clone(),
    )
    .await
    .expect("soft delete must succeed");

    // Confirm soft-trash leaves the child's parent refs intact.
    let children_after_soft =
        sakka_db::posts::children_of(&state.pool, "docs", "general", "parent_post")
            .await
            .expect("children_of must succeed");
    assert!(
        children_after_soft.iter().any(|r| r.slug == "child_post"),
        "soft-trash must leave child's parent refs intact so restore can re-attach; got {:?}",
        children_after_soft
            .iter()
            .map(|r| &r.slug)
            .collect::<Vec<_>>()
    );

    // Step 2: restore parent from .trash/. This re-`upsert`s the parent's
    // DB row from the on-disk frontmatter, bringing the subtree back.
    let _ = crate::api::trash::restore(
        State(state.clone()),
        crate::api::write_authority::WriteAuthority::for_test_headers(
            auth_user,
            &headers,
            crate::api::policy::AuthLevel::Admin,
            Some("docs"),
        ),
        Path(("docs".into(), "general".into(), "parent_post".into())),
    )
    .await
    .expect("restore must succeed");

    // The parent's DB row must exist again — list_all and scan for it.
    // (find_author_id returns None both for "no row" and "row with
    // NULL author_id", and restore deliberately clears author_id, so
    // it can't distinguish the two cases here.)
    let all_rows = sakka_db::posts::list_all(&state.pool, 1000, 0)
        .await
        .expect("list_all must succeed");
    assert!(
        all_rows
            .iter()
            .any(|r| r.space == "docs" && r.category == "general" && r.slug == "parent_post"),
        "restore must re-`upsert` the parent's DB row; got rows: {:?}",
        all_rows
            .iter()
            .map(|r| (&r.space, &r.category, &r.slug))
            .collect::<Vec<_>>()
    );

    // And the child's parent refs still resolve to the restored parent
    // — proving the subtree re-attached because the refs were never
    // cleared by the soft-delete path.
    let children_after_restore =
        sakka_db::posts::children_of(&state.pool, "docs", "general", "parent_post")
            .await
            .expect("children_of must succeed");
    assert!(
        children_after_restore
            .iter()
            .any(|r| r.slug == "child_post"),
        "restoring the parent must re-attach the child subtree; got children: {:?}",
        children_after_restore
            .iter()
            .map(|r| &r.slug)
            .collect::<Vec<_>>()
    );
}
