use super::*;
use crate::api::auth::AuthUser;
use tempfile::TempDir;

mod direct_auth;
pub(crate) use direct_auth::{create, headers as current_headers, seed_space, update};

pub(crate) async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
    let pool = sakka_db::test_support::pool().await;
    Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
}

/// Create a .typ file on disk and a matching DB record owned by `user_id`.
pub(crate) fn create_post_on_disk(
    project_dir: &std::path::Path,
    space: &str,
    category: &str,
    slug: &str,
) {
    let dir = project_dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        "---\ntitle = \"Test Post\"\ndate = \"2026-01-01\"\n---\n= Test",
    )
    .unwrap();
}

pub(crate) async fn create_post_in_db(
    pool: &sakka_db::Pool,
    space: &str,
    category: &str,
    slug: &str,
    user_id: i64,
) {
    sakka_db::posts::upsert(
        pool,
        &sakka_db::posts::PostRow {
            space: space.into(),
            category: category.into(),
            slug: slug.into(),
            title: "Test Post".into(),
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
            file_mtime: 0,
            author_id: Some(user_id),
            license: None,
            cover: None,
        },
    )
    .await
    .unwrap();
}

/// Prove that `update` does NOT enforce space write permissions.
///
/// An author restricted to space "allowed" calls the update handler
/// on their own post in space "restricted". The handler should return
/// 403 Forbidden but instead proceeds past the auth check (it fails
/// later on rebuild, not on authorization).
#[tokio::test]
async fn update_bypasses_space_write_permission() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // Both spaces exist; the author holds a role only in "allowed".
    create_public_space_in_db(&state.pool, "allowed").await;
    create_public_space_in_db(&state.pool, "restricted").await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "author1",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();

    // Restrict user to "allowed" space only
    sakka_db::permissions::set(&state.pool, user_id, "allowed", "author")
        .await
        .unwrap();

    // Create the post on disk + DB, owned by this user
    create_post_on_disk(tmp.path(), "restricted", "general", "my-post");
    create_post_in_db(&state.pool, "restricted", "general", "my-post", user_id).await;

    let user = AuthUser {
        id: user_id,
        username: "author1".into(),
        role: "author".into(),
    };

    // Call the actual update handler
    let result = update(
        State(state),
        Extension(user),
        Path(("restricted".into(), "general".into(), "my-post".into())),
        Json(UpdatePost {
            title: Some("Hacked Title".into()),
            slug: None,
            tags: None,
            byline: None,
            summary: None,
            draft: None,
            body: None,
            note: None,
            date: None,
            publish_at: None,
            reschedule: None,
            expected_state: None,
            visibility: None,
            sticky: None,
            parent_category: None,
            parent_slug: None,
            license: None,
            cover: None,
        }),
    )
    .await;

    let err = result.err().expect("should be rejected");
    assert_eq!(
        err.0,
        axum::http::StatusCode::FORBIDDEN,
        "update must return 403 for restricted space, got {}",
        err.0
    );
}

/// Prove that `move_post` does NOT enforce space write permissions
/// on the target space.
///
/// An author moves their own post from "allowed" to "restricted".
/// The handler should return 403 for the target space but doesn't.
#[tokio::test]
async fn move_post_bypasses_target_space_write_permission() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // Both spaces exist; the author holds a role only in "allowed".
    create_public_space_in_db(&state.pool, "allowed").await;
    create_public_space_in_db(&state.pool, "restricted").await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "author2",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "allowed", "author")
        .await
        .unwrap();

    // Post in "allowed" (source) — user has permission here
    create_post_on_disk(tmp.path(), "allowed", "general", "moveme");
    create_post_in_db(&state.pool, "allowed", "general", "moveme", user_id).await;

    // Target space "restricted" exists on disk but user has no permission
    let target_dir = tmp
        .path()
        .join("content")
        .join("restricted")
        .join("general");
    std::fs::create_dir_all(&target_dir).unwrap();

    let user = AuthUser {
        id: user_id,
        username: "author2".into(),
        role: "author".into(),
    };

    let result = move_post(
        State(state),
        Extension(user),
        Path(("allowed".into(), "general".into(), "moveme".into())),
        HeaderMap::new(),
        Json(MovePost {
            target_space: "restricted".into(),
            target_category: "general".into(),
        }),
    )
    .await;

    let err = result.err().expect("should be rejected");
    assert_eq!(
        err.0,
        axum::http::StatusCode::FORBIDDEN,
        "move_post must return 403 for restricted target space, got {}",
        err.0
    );
}

/// Prove that `delete` does NOT enforce space write permissions.
///
/// An author deletes their own post in a space they're denied
/// access to. Handler should return 403 but doesn't.
#[tokio::test]
async fn delete_bypasses_space_write_permission() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // Both spaces exist; the author holds a role only in "allowed".
    create_public_space_in_db(&state.pool, "allowed").await;
    create_public_space_in_db(&state.pool, "restricted").await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "author3",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "allowed", "author")
        .await
        .unwrap();

    create_post_on_disk(tmp.path(), "restricted", "general", "doomed");
    create_post_in_db(&state.pool, "restricted", "general", "doomed", user_id).await;

    // Create .trash dir (delete handler moves files there)
    std::fs::create_dir_all(tmp.path().join(".trash")).unwrap();

    let user = AuthUser {
        id: user_id,
        username: "author3".into(),
        role: "author".into(),
    };

    let result = delete(
        State(state),
        Extension(user),
        Path(("restricted".into(), "general".into(), "doomed".into())),
        HeaderMap::new(),
    )
    .await;

    let err = result.expect_err("should be rejected");
    assert_eq!(
        err.0,
        axum::http::StatusCode::FORBIDDEN,
        "delete must return 403 for restricted space, got {}",
        err.0
    );
}

/// Insert a space row into the DB so that `require_space_read` can resolve it.
/// Tests that call `get_one` on a space MUST call this first (or `create_private_space_in_db`).
pub(crate) async fn create_public_space_in_db(pool: &sakka_db::Pool, slug: &str) {
    let _ = sakka_db::spaces::insert(
        pool,
        &sakka_db::spaces::SpaceRow {
            slug: slug.into(),
            name: slug.into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: None,
            visibility: "public".parse().unwrap(),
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
    .await;
}

// -----------------------------------------------------------------------
// Backlinks endpoint integration tests
// -----------------------------------------------------------------------

/// Write a minimal `sakka.toml` so `SiteConfig::load` succeeds.
// ── pagination clamp (negative limit must not disable the cap) ─────────
//
// `?limit=-1` must clamp to the floor (1), not fall through to SQLite's
// negative-LIMIT-means-unbounded behavior. Mirrors the fix-round tests
// in firewall_handler.rs.

#[tokio::test]
async fn list_all_clamps_negative_limit() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "docs").await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "pager1",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();

    for i in 0..5u8 {
        let slug = format!("pub-post-{i}");
        create_post_on_disk(tmp.path(), "docs", "general", &slug);
        create_post_in_db(&state.pool, "docs", "general", &slug, user_id).await;
    }

    let query = Query(PaginationParams {
        limit: Some(-1),
        offset: Some(-1),
    });
    let Json(posts) = list_all(State(state), query).await.unwrap();
    assert_eq!(
        posts.len(),
        1,
        "negative limit must clamp to the floor (1), not disable the cap"
    );
}

#[tokio::test]
async fn list_in_space_clamps_negative_limit() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "docs").await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "pager2",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();

    for i in 0..5u8 {
        let slug = format!("space-post-{i}");
        create_post_on_disk(tmp.path(), "docs", "general", &slug);
        create_post_in_db(&state.pool, "docs", "general", &slug, user_id).await;
    }

    let user = AuthUser {
        id: user_id,
        username: "pager2".into(),
        role: "user".into(),
    };
    let query = Query(PaginationParams {
        limit: Some(-1),
        offset: Some(-1),
    });
    let filter = Query(InventoryFilter::default());
    let docs = Path("docs".into());
    let Json(posts) = list_in_space(State(state), Extension(user), docs, query, filter)
        .await
        .unwrap();
    assert_eq!(
        posts.len(),
        1,
        "negative limit must clamp to the floor (1), not disable the cap"
    );
}

#[tokio::test]
async fn list_readable_clamps_negative_limit() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "docs").await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "pager3",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();

    for i in 0..5u8 {
        let slug = format!("readable-post-{i}");
        create_post_on_disk(tmp.path(), "docs", "general", &slug);
        create_post_in_db(&state.pool, "docs", "general", &slug, user_id).await;
    }

    let user = AuthUser {
        id: user_id,
        username: "pager3".into(),
        role: "user".into(),
    };
    let query = Query(PaginationParams {
        limit: Some(-1),
        offset: Some(-1),
    });
    let filter = Query(InventoryFilter::default());
    let Json(posts) = list_readable(State(state), Extension(user), query, filter)
        .await
        .unwrap();
    assert_eq!(
        posts.len(),
        1,
        "negative limit must clamp to the floor (1), not disable the cap"
    );
}

mod access;
mod contributors;
mod left_out;
mod left_out_trash;
mod left_out_writes;
mod legacy_trash;
mod listing;
mod navigation_mutations;
mod pagination;
mod parents;
mod record_deletes;
mod record_moves;
mod record_writes;
mod slug_limits;
mod visibility;

mod managed;
