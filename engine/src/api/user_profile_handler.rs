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
//! The post list is filtered via the batched per-space read check, so drafts / private posts
//! contributed to by the identity never leak to viewers who can't read them.

use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;

use super::ApiError;
use super::access::{can_read_space, discoverable_post_keys_in_space};
use super::posts::try_extract_auth;
use crate::serve::AppState;

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct PostContribRef {
    pub space: String,
    pub category: String,
    pub slug: String,
    pub title: String,
    pub last_seen: i64,
    pub edit_count: i64,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct UserProfileResponse {
    pub identity: String,
    pub user_id: Option<i64>,
    pub display_name: String,
    pub is_local: bool,
    pub member_since: Option<i64>,
    pub posts_contributed: Vec<PostContribRef>,
}

pub async fn get_profile(
    State(state): State<Arc<AppState>>,
    Path(identity): Path<String>,
    headers: HeaderMap,
    origin: crate::api::RequestOrigin,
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
        return Err(ApiError::bad_request(
            "Identity contains invalid characters",
        ));
    }

    // Optional auth — anonymous viewers can read public profiles.
    let auth_user = try_extract_auth(&state, origin.0, &headers).await;

    // Fetch every contribution by this identity (most-recent first).
    let rows = sakka_db::post_contributors::list_for_identity(&state.pool, &identity)
        .await
        .map_err(|e| ApiError::internal_fault(format!("list_for_identity failed: {}", e)))?;

    if rows.is_empty() {
        return Err(ApiError::not_found(format!(
            "Identity not found: {}",
            identity
        )));
    }

    // Decide local vs non-local + apply the opt-in gate for locals.
    let local_user_id = rows.iter().find_map(|r| r.user_id);
    let (mut display_name, member_since) = if let Some(uid) = local_user_id {
        // Local — gated by `public_contributions`.  When not opted in we
        // 404 (don't reveal the user exists at all).
        let opted_in = sakka_db::users::is_public_contributor(&state.pool, uid)
            .await
            .unwrap_or(false);
        if !opted_in {
            return Err(ApiError::not_found(format!(
                "Identity not found: {}",
                identity
            )));
        }
        let urow = sakka_db::users::find_by_id(&state.pool, uid)
            .await
            .ok()
            .flatten()
            .ok_or_else(|| ApiError::not_found(format!("Identity not found: {}", identity)))?;
        (urow.username.clone(), Some(urow.created_at))
    } else {
        // Git-only names come from contribution rows. Choose one only after
        // the caller's per-space and per-post access has been checked.
        (identity.clone(), None)
    };

    // Bulk-look-up titles for every referenced post (one query per unique
    // post).  Acceptable — a typical contributor has tens of
    // contributions, not thousands.
    let titles = lookup_titles(&state, &rows).await;

    // Resolve the per-row RBAC inputs in bulk instead of per contributor row:
    //   1. one metadata query for every referenced post (visibility/draft), then
    //   2. a per-space readable-keys pass (each space resolves author + shares
    //      in two queries) — replacing find_post_metadata + can_read_post per row.
    let unique_keys: Vec<(String, String, String)> = {
        let mut seen = std::collections::HashSet::new();
        let mut v = Vec::new();
        for r in &rows {
            let key = (r.space.clone(), r.category.clone(), r.slug.clone());
            if seen.insert(key.clone()) {
                v.push(key);
            }
        }
        v
    };
    let metas = sakka_db::posts::find_post_metadata_many(&state.pool, &unique_keys)
        .await
        .unwrap_or_default();

    // Group existing posts by space, then resolve readability one space at a time.
    let mut by_space: std::collections::HashMap<
        String,
        Vec<(
            String,
            String,
            sakka_content::content::post_visibility::PostVisibility,
            bool,
        )>,
    > = std::collections::HashMap::new();
    for (space, category, slug) in &unique_keys {
        if let Some(m) = metas.get(&(space.clone(), category.clone(), slug.clone())) {
            by_space.entry(space.clone()).or_default().push((
                category.clone(),
                slug.clone(),
                m.visibility,
                m.draft
                    || sakka_content::content::publish_at::hidden_by_publish_at(
                        m.publish_at.as_deref(),
                    ),
            ));
        }
    }
    let mut readable: std::collections::HashSet<(String, String, String)> =
        std::collections::HashSet::new();
    for (space, candidates) in &by_space {
        // Gate on SPACE visibility first: a public/unlisted post that lives in a
        // PRIVATE space must not leak to a viewer with no per-space role.
        // `discoverable_post_keys_in_space` only applies the post-level discovery
        // rule and assumes the space-read gate already passed — so without this a
        // public contribution in a private space would surface in the profile.
        if !can_read_space(&state, auth_user.as_ref(), space)
            .await
            .unwrap_or(false)
        {
            continue;
        }
        let ok = discoverable_post_keys_in_space(&state, auth_user.as_ref(), space, candidates)
            .await
            .unwrap_or_default();
        for (category, slug) in ok {
            readable.insert((space.clone(), category, slug));
        }
    }

    // Filter posts to ones the viewer can read.
    let mut visible_posts: Vec<PostContribRef> = Vec::new();
    for r in &rows {
        let key = (r.space.clone(), r.category.clone(), r.slug.clone());
        // Skip rows whose post is no longer in the DB (deleted, sync out of
        // date) — they would otherwise show up with no title and confuse the
        // viewer.  Then skip posts the viewer can't read.
        if !metas.contains_key(&key) || !readable.contains(&key) {
            continue;
        }

        let title_key = format!("{}/{}/{}", r.space, r.category, r.slug);
        let title = titles
            .get(&title_key)
            .cloned()
            .unwrap_or_else(|| r.slug.clone());
        visible_posts.push(PostContribRef {
            space: r.space.clone(),
            category: r.category.clone(),
            slug: r.slug.clone(),
            title,
            last_seen: r.last_seen,
            edit_count: r.edit_count,
        });
    }

    if local_user_id.is_none() {
        let visible_identity_row = rows
            .iter()
            .find(|r| readable.contains(&(r.space.clone(), r.category.clone(), r.slug.clone())));
        let Some(row) = visible_identity_row else {
            return Err(ApiError::not_found("Identity not found"));
        };
        display_name = row.display_name.clone().unwrap_or_else(|| identity.clone());
    }

    Ok(Json(UserProfileResponse {
        identity,
        user_id: local_user_id,
        display_name,
        is_local: local_user_id.is_some(),
        member_since,
        posts_contributed: visible_posts,
    }))
}

/// Bulk title lookup for the posts referenced by a contributor row list.
/// Deduplicates by `(space, category, slug)` so a contributor with many
/// edits on the same post incurs only one query per post.
async fn lookup_titles(
    state: &AppState,
    rows: &[sakka_db::post_contributors::ContributorRow],
) -> HashMap<String, String> {
    // Deduplicate to unique posts, then resolve every title in one batched
    // query instead of a `find_title` per post.
    let mut seen = std::collections::HashSet::new();
    let mut keys: Vec<(String, String, String)> = Vec::new();
    for r in rows {
        let key = (r.space.clone(), r.category.clone(), r.slug.clone());
        if seen.insert(key.clone()) {
            keys.push(key);
        }
    }
    sakka_db::posts::find_titles(&state.pool, &keys)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|((space, category, slug), title)| (format!("{space}/{category}/{slug}"), title))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::posts::tests::{
        create_post_in_db, create_post_on_disk, create_public_space_in_db, make_state,
    };
    use axum::body::to_bytes;
    use axum::http::StatusCode;
    use tempfile::TempDir;
    use tower::ServiceExt;

    #[tokio::test]
    async fn git_only_profile_does_not_expose_private_contributor_name() {
        let tmp = TempDir::new().unwrap();
        let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
        crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "secret-space", "private")
            .await;
        let (owner, owner_token) = crate::api::rbac_http_test::create_test_user(
            &state.pool,
            "profile-owner",
            sakka_db::users::Role::User,
        )
        .await;
        create_post_on_disk(tmp.path(), "secret-space", "general", "secret");
        create_post_in_db(&state.pool, "secret-space", "general", "secret", owner).await;
        sakka_db::post_contributors::record_edit_from_git(
            &state.pool,
            "secret-space",
            "general",
            "secret",
            "private@example.invalid",
            Some("CTF{private-profile}"),
            100,
            200,
            1,
        )
        .await
        .unwrap();

        let app = crate::api::router(state.clone());
        let direct = app
            .clone()
            .oneshot(crate::api::rbac_http_test::get_request(
                "/spaces/secret-space/general/posts/secret",
                None,
            ))
            .await
            .unwrap();
        assert_eq!(direct.status(), StatusCode::NOT_FOUND);
        let hidden_profile = app
            .clone()
            .oneshot(crate::api::rbac_http_test::get_request(
                "/users/private@example.invalid",
                None,
            ))
            .await
            .unwrap();
        assert_eq!(hidden_profile.status(), StatusCode::NOT_FOUND);

        crate::api::rbac_http_test::grant_space_role(&state.pool, owner, "secret-space", "reader")
            .await;
        let owner_profile = app
            .clone()
            .oneshot(crate::api::rbac_http_test::get_request(
                "/users/private@example.invalid",
                Some(&owner_token),
            ))
            .await
            .unwrap();
        assert_eq!(owner_profile.status(), StatusCode::OK);
        let owner_body = to_bytes(owner_profile.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&owner_body).contains("CTF{private-profile}"));

        crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "public-space", "public")
            .await;
        create_post_on_disk(tmp.path(), "public-space", "general", "visible");
        create_post_in_db(&state.pool, "public-space", "general", "visible", owner).await;
        sakka_db::post_contributors::record_edit_from_git(
            &state.pool,
            "public-space",
            "general",
            "visible",
            "private@example.invalid",
            Some("Public Name"),
            50,
            50,
            1,
        )
        .await
        .unwrap();

        let visible_profile = app
            .oneshot(crate::api::rbac_http_test::get_request(
                "/users/private@example.invalid",
                None,
            ))
            .await
            .unwrap();
        assert_eq!(visible_profile.status(), StatusCode::OK);
        let body = to_bytes(visible_profile.into_body(), usize::MAX)
            .await
            .unwrap();
        let profile: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(profile["display_name"], "Public Name");
        assert_eq!(profile["posts_contributed"].as_array().unwrap().len(), 1);
        assert_eq!(profile["posts_contributed"][0]["slug"], "visible");
        assert!(!String::from_utf8_lossy(&body).contains("CTF{private-profile}"));
    }

    #[tokio::test]
    async fn returns_profile_for_opted_in_local_user() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;

        let uid = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&state.pool, uid, "docs", "author")
            .await
            .unwrap();
        sakka_db::users::set_public_contributions(&state.pool, uid, true)
            .await
            .unwrap();

        create_post_on_disk(tmp.path(), "docs", "general", "hello");
        create_post_in_db(&state.pool, "docs", "general", "hello", uid).await;
        sakka_db::post_contributors::record_edit(
            &state.pool,
            "docs",
            "general",
            "hello",
            "alice@localhost",
            Some(uid),
            Some("alice"),
            1000,
        )
        .await
        .unwrap();

        let headers = HeaderMap::new();
        let res = get_profile(
            State(state.clone()),
            Path("alice@localhost".into()),
            headers,
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        )
        .await
        .expect("public local user profile should succeed");

        assert!(res.0.is_local);
        assert_eq!(res.0.identity, "alice@localhost");
        assert_eq!(res.0.user_id, Some(uid));
        assert_eq!(res.0.posts_contributed.len(), 1);
        assert_eq!(res.0.posts_contributed[0].slug, "hello");
        assert_eq!(res.0.posts_contributed[0].title, "Test Post");
        assert!(res.0.member_since.is_some());
    }

    /// A draft / private contributed post must be filtered out of the profile
    /// for a viewer who can't read it (here: anonymous).  Exercises the batched
    /// per-space discovery check (`discoverable_post_keys_in_space`) that replaced the
    /// per-row `find_post_metadata` + `can_read_post`.
    #[tokio::test]
    async fn hides_unreadable_draft_contribution_from_anonymous_viewer() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;

        let uid = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&state.pool, uid, "docs", "author")
            .await
            .unwrap();
        sakka_db::users::set_public_contributions(&state.pool, uid, true)
            .await
            .unwrap();

        // One public post and one draft, both authored by alice.
        create_post_on_disk(tmp.path(), "docs", "general", "hello");
        create_post_in_db(&state.pool, "docs", "general", "hello", uid).await;
        sakka_db::posts::upsert(
            &state.pool,
            &sakka_db::posts::PostRow {
                space: "docs".into(),
                category: "general".into(),
                slug: "secret".into(),
                title: "Secret".into(),
                date: "2026-01-01".into(),
                summary: None,
                draft: true,
                sticky: false,
                visibility: sakka_content::content::post_visibility::PostVisibility::Private,
                publish_at: None,
                content_type: "post".into(),
                parent_category: None,
                parent_slug: None,
                tags: "[]".into(),
                file_mtime: 0,
                author_id: Some(uid),
                license: None,
                cover: None,
            },
        )
        .await
        .unwrap();
        for slug in ["hello", "secret"] {
            sakka_db::post_contributors::record_edit(
                &state.pool,
                "docs",
                "general",
                slug,
                "alice@localhost",
                Some(uid),
                Some("alice"),
                1000,
            )
            .await
            .unwrap();
        }

        // Anonymous viewer (no auth headers): the draft must be hidden.
        let res = get_profile(
            State(state.clone()),
            Path("alice@localhost".into()),
            HeaderMap::new(),
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        )
        .await
        .expect("profile should succeed");

        let slugs: Vec<&str> = res
            .0
            .posts_contributed
            .iter()
            .map(|p| p.slug.as_str())
            .collect();
        assert!(
            slugs.contains(&"hello"),
            "public contribution visible; got {slugs:?}"
        );
        assert!(
            !slugs.contains(&"secret"),
            "draft contribution hidden from anonymous; got {slugs:?}"
        );
    }

    /// A public (non-draft) post contributed inside a PRIVATE space must be
    /// hidden from a viewer with no per-space role. The post itself is
    /// non-restricted, so the post-level check passes — the SPACE-visibility
    /// gate is what must exclude it. Regression for the get_profile leak:
    /// without the `can_read_space` gate the post (and the private space's
    /// existence) leaked into any viewer's profile.
    #[tokio::test]
    async fn hides_public_post_in_private_space_from_outsider() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "open").await;
        // A PRIVATE space holding a public post.
        sakka_db::spaces::insert(
            &state.pool,
            &sakka_db::spaces::SpaceRow {
                slug: "secret-space".into(),
                name: "secret-space".into(),
                description: None,
                theme: None,
                space_type: "blog".into(),
                layout: None,
                sections_json: None,
                cover: None,
                cover_remix_id: None,
                visibility: "private".parse().unwrap(),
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

        let uid = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&state.pool, uid, "open", "author")
            .await
            .unwrap();
        sakka_db::permissions::set(&state.pool, uid, "secret-space", "author")
            .await
            .unwrap();
        sakka_db::users::set_public_contributions(&state.pool, uid, true)
            .await
            .unwrap();

        // A PUBLIC (non-draft) post in each space.
        for (space, slug) in [("open", "hello"), ("secret-space", "leaky")] {
            create_post_on_disk(tmp.path(), space, "general", slug);
            create_post_in_db(&state.pool, space, "general", slug, uid).await;
            sakka_db::post_contributors::record_edit(
                &state.pool,
                space,
                "general",
                slug,
                "alice@localhost",
                Some(uid),
                Some("alice"),
                1000,
            )
            .await
            .unwrap();
        }

        // Anonymous viewer: sees the public-space post, NOT the private-space one.
        let res = get_profile(
            State(state.clone()),
            Path("alice@localhost".into()),
            HeaderMap::new(),
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        )
        .await
        .expect("profile should succeed");

        let slugs: Vec<&str> = res
            .0
            .posts_contributed
            .iter()
            .map(|p| p.slug.as_str())
            .collect();
        assert!(
            slugs.contains(&"hello"),
            "public-space post visible; got {slugs:?}"
        );
        assert!(
            !slugs.contains(&"leaky"),
            "public post in a PRIVATE space must be hidden from an outsider; got {slugs:?}",
        );
    }

    #[tokio::test]
    async fn opted_out_local_user_returns_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;

        let uid = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&state.pool, uid, "docs", "author")
            .await
            .unwrap();
        // No set_public_contributions — must 404.

        create_post_on_disk(tmp.path(), "docs", "general", "hello");
        create_post_in_db(&state.pool, "docs", "general", "hello", uid).await;
        sakka_db::post_contributors::record_edit(
            &state.pool,
            "docs",
            "general",
            "hello",
            "alice@localhost",
            Some(uid),
            Some("alice"),
            1000,
        )
        .await
        .unwrap();

        let headers = HeaderMap::new();
        let err = get_profile(
            State(state.clone()),
            Path("alice@localhost".into()),
            headers,
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        )
        .await
        .unwrap_err();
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
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn rejects_identity_longer_than_256_chars() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let long = "a".repeat(257) + "@example.com"; // > 256 chars total
        let err = get_profile(
            State(state.clone()),
            Path(long),
            HeaderMap::new(),
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        )
        .await
        .unwrap_err();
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
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn git_only_identity_returns_lighter_profile() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;

        let author_id = sakka_db::users::create(
            &state.pool,
            "viewer",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&state.pool, author_id, "docs", "author")
            .await
            .unwrap();

        create_post_on_disk(tmp.path(), "docs", "general", "post1");
        create_post_in_db(&state.pool, "docs", "general", "post1", author_id).await;
        sakka_db::post_contributors::record_edit_from_git(
            &state.pool,
            "docs",
            "general",
            "post1",
            "bob@external.com",
            Some("Bob"),
            1000,
            2000,
            5,
        )
        .await
        .unwrap();

        let headers = HeaderMap::new();
        let res = get_profile(
            State(state.clone()),
            Path("bob@external.com".into()),
            headers,
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        )
        .await
        .expect("git-only profile should succeed");

        assert!(!res.0.is_local);
        assert_eq!(res.0.identity, "bob@external.com");
        assert_eq!(res.0.user_id, None);
        assert_eq!(res.0.display_name, "Bob");
        assert!(res.0.member_since.is_none());
        assert_eq!(res.0.posts_contributed.len(), 1);
        assert_eq!(res.0.posts_contributed[0].edit_count, 5);
    }
}
