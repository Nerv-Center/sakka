//! Handler for `GET /api/users/:identity`
//!
//! Returns a user's public-facing profile, scoped to this instance.
//!
//! Local identities (`user_id IS NOT NULL` on contributor rows) render rich
//! (with `member_since`).  Non-local identities (git-only or future
//! federated) render lighter — identity + display_name + contributions list.
//!
//! Returns 404 when:
//!   - The identity has no rows in `post_contributors`.
//!   - The identity belongs to a local user who has opted out of public
//!     contributions (don't reveal the user exists).
//!
//! The post list is filtered via `can_read_post`, so drafts / private posts
//! contributed to by the identity never leak to viewers who can't read them.

use axum::{Json, extract::{Path, State}, http::HeaderMap};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;

use crate::serve::AppState;
use super::access::{can_read_post, PostMeta};
use super::posts::try_extract_auth;
use super::ApiError;

#[derive(Debug, Serialize)]
pub struct PostContribRef {
    pub space:      String,
    pub category:   String,
    pub slug:       String,
    pub title:      String,
    pub last_seen:  i64,
    pub edit_count: i64,
}

#[derive(Debug, Serialize)]
pub struct UserProfileResponse {
    pub identity:          String,
    pub user_id:           Option<i64>,
    pub display_name:      String,
    pub is_local:          bool,
    pub member_since:      Option<i64>,
    pub posts_contributed: Vec<PostContribRef>,
}

pub async fn get_profile(
    State(state): State<Arc<AppState>>,
    Path(identity): Path<String>,
    headers: HeaderMap,
) -> Result<Json<UserProfileResponse>, ApiError> {
    // axum's Path<String> extractor decodes percent-encoding automatically,
    // so the caller can use either `alice@host` or `alice%40host`.

    // Reject pathological inputs early.  Real identities are bounded: a
    // federation `user@host` rarely exceeds 256 chars (RFC 5321 caps email
    // local-part at 64 + domain at 255). Newlines / null bytes have no
    // legitimate place in an identity and pollute log lines if embedded
    // in the error message below.
    if identity.len() > 256 {
        return Err(ApiError::bad_request("Identity too long"));
    }
    if identity.contains('\n') || identity.contains('\0') {
        return Err(ApiError::bad_request("Identity contains invalid characters"));
    }

    // Optional auth — anonymous viewers can read public profiles.
    let auth_user = try_extract_auth(&state, &headers).await;

    // Fetch every contribution by this identity (most-recent first).
    let rows = sakka_db::post_contributors::list_for_identity(
        &state.pool, &identity,
    )
    .await
    .map_err(|e| ApiError::internal(format!("list_for_identity failed: {}", e)))?;

    if rows.is_empty() {
        return Err(ApiError::not_found(format!(
            "Identity not found: {}", identity
        )));
    }

    // Decide local vs non-local + apply the opt-in gate for locals.
    let local_user_id = rows.iter().find_map(|r| r.user_id);
    let (display_name, member_since) = if let Some(uid) = local_user_id {
        // Local — gated by `public_contributions`.  When not opted in we
        // 404 (don't reveal the user exists at all).
        let opted_in = sakka_db::users::is_public_contributor(&state.pool, uid)
            .await
            .unwrap_or(false);
        if !opted_in {
            return Err(ApiError::not_found(format!(
                "Identity not found: {}", identity
            )));
        }
        let urow = sakka_db::users::find_by_id(&state.pool, uid)
            .await
            .ok()
            .flatten()
            .ok_or_else(|| ApiError::not_found(format!(
                "Identity not found: {}", identity
            )))?;
        (urow.username.clone(), Some(urow.created_at))
    } else {
        // Non-local — most-recent display_name (rows are last_seen DESC),
        // falling back to the identity string when no name was captured.
        let name = rows
            .first()
            .and_then(|r| r.display_name.clone())
            .unwrap_or_else(|| identity.clone());
        (name, None)
    };

    // Bulk-look-up titles for every referenced post (one query per unique
    // post).  Acceptable for phase 3 — a typical contributor has tens of
    // contributions, not thousands.
    let titles = lookup_titles(&state, &rows).await;

    // Filter posts to ones the viewer can read.
    let mut visible_posts: Vec<PostContribRef> = Vec::new();
    for r in &rows {
        // Pull the post's RBAC metadata.  Skip rows whose post is no longer
        // in the DB (deleted, sync out of date) — they would otherwise show
        // up with no title and confuse the viewer.
        let post_meta = match sakka_db::posts::find_post_metadata(
            &state.pool, &r.space, &r.category, &r.slug,
        ).await {
            Ok(Some(m)) => m,
            _ => continue,
        };

        let pm = PostMeta {
            space_slug:    &r.space,
            category_slug: &r.category,
            slug:          &r.slug,
            author_id:     post_meta.author_id,
            visibility:    &post_meta.visibility,
            draft:         post_meta.draft,
        };
        if !can_read_post(&state, auth_user.as_ref(), &pm).await.unwrap_or(false) {
            continue;
        }

        let key = format!("{}/{}/{}", r.space, r.category, r.slug);
        let title = titles.get(&key).cloned().unwrap_or_else(|| r.slug.clone());
        visible_posts.push(PostContribRef {
            space:      r.space.clone(),
            category:   r.category.clone(),
            slug:       r.slug.clone(),
            title,
            last_seen:  r.last_seen,
            edit_count: r.edit_count,
        });
    }

    Ok(Json(UserProfileResponse {
        identity,
        user_id:          local_user_id,
        display_name,
        is_local:         local_user_id.is_some(),
        member_since,
        posts_contributed: visible_posts,
    }))
}

/// Bulk title lookup for the posts referenced by a contributor row list.
/// Deduplicates by `(space, category, slug)` so a contributor with many
/// edits on the same post incurs only one query per post.
async fn lookup_titles(
    state: &AppState,
    rows:  &[sakka_db::post_contributors::ContributorRow],
) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for r in rows {
        let key = format!("{}/{}/{}", r.space, r.category, r.slug);
        if out.contains_key(&key) { continue; }
        if let Ok(Some(title)) = sakka_db::posts::find_title(
            &state.pool, &r.space, &r.category, &r.slug,
        ).await {
            out.insert(key, title);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::posts::tests::{
        create_post_in_db, create_post_on_disk, create_public_space_in_db,
        make_state,
    };
    use tempfile::TempDir;

    #[tokio::test]
    async fn returns_profile_for_opted_in_local_user() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;

        let uid = sakka_db::users::create(
            &state.pool, "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();
        sakka_db::permissions::set(&state.pool, uid, "docs", "author").await.unwrap();
        sakka_db::users::set_public_contributions(&state.pool, uid, true).await.unwrap();

        create_post_on_disk(tmp.path(), "docs", "general", "hello");
        create_post_in_db(&state.pool, "docs", "general", "hello", uid).await;
        sakka_db::post_contributors::record_edit(
            &state.pool, "docs", "general", "hello",
            "alice@localhost", Some(uid), Some("alice"), 1000,
        ).await.unwrap();

        let headers = HeaderMap::new();
        let res = get_profile(
            State(state.clone()),
            Path("alice@localhost".into()),
            headers,
        ).await.expect("public local user profile should succeed");

        assert!(res.0.is_local);
        assert_eq!(res.0.identity, "alice@localhost");
        assert_eq!(res.0.user_id, Some(uid));
        assert_eq!(res.0.posts_contributed.len(), 1);
        assert_eq!(res.0.posts_contributed[0].slug, "hello");
        assert_eq!(res.0.posts_contributed[0].title, "Test Post");
        assert!(res.0.member_since.is_some());
    }

    #[tokio::test]
    async fn opted_out_local_user_returns_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;

        let uid = sakka_db::users::create(
            &state.pool, "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();
        sakka_db::permissions::set(&state.pool, uid, "docs", "author").await.unwrap();
        // No set_public_contributions — must 404.

        create_post_on_disk(tmp.path(), "docs", "general", "hello");
        create_post_in_db(&state.pool, "docs", "general", "hello", uid).await;
        sakka_db::post_contributors::record_edit(
            &state.pool, "docs", "general", "hello",
            "alice@localhost", Some(uid), Some("alice"), 1000,
        ).await.unwrap();

        let headers = HeaderMap::new();
        let err = get_profile(
            State(state.clone()),
            Path("alice@localhost".into()),
            headers,
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn unknown_identity_returns_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let headers = HeaderMap::new();
        let err = get_profile(
            State(state.clone()),
            Path("ghost@nowhere.example".into()),
            headers,
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn rejects_identity_longer_than_256_chars() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let long = "a".repeat(257) + "@example.com";  // > 256 chars total
        let err = get_profile(
            State(state.clone()),
            Path(long),
            HeaderMap::new(),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn rejects_identity_with_newline() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let err = get_profile(
            State(state.clone()),
            Path("alice@evil.com\nLog Injection Attempt".to_string()),
            HeaderMap::new(),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn git_only_identity_returns_lighter_profile() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;

        let author_id = sakka_db::users::create(
            &state.pool, "viewer",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();
        sakka_db::permissions::set(&state.pool, author_id, "docs", "author").await.unwrap();

        create_post_on_disk(tmp.path(), "docs", "general", "post1");
        create_post_in_db(&state.pool, "docs", "general", "post1", author_id).await;
        sakka_db::post_contributors::record_edit_from_git(
            &state.pool, "docs", "general", "post1",
            "bob@external.com", Some("Bob"),
            1000, 2000, 5,
        ).await.unwrap();

        let headers = HeaderMap::new();
        let res = get_profile(
            State(state.clone()),
            Path("bob@external.com".into()),
            headers,
        ).await.expect("git-only profile should succeed");

        assert!(!res.0.is_local);
        assert_eq!(res.0.identity, "bob@external.com");
        assert_eq!(res.0.user_id, None);
        assert_eq!(res.0.display_name, "Bob");
        assert!(res.0.member_since.is_none());
        assert_eq!(res.0.posts_contributed.len(), 1);
        assert_eq!(res.0.posts_contributed[0].edit_count, 5);
    }
}
