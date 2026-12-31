//! Handler for `GET /api/spaces/:space/:category/posts/:slug/contributors`.
//!
//! Returns the contributor list for one post, filtered by:
//!   1. Post RBAC (viewer must be able to read the post — same gate as
//!      `get_one`, including share-token support for published-private
//!      posts).
//!   2. Per-user opt-in (local users with `public_contributions = false` are
//!      hidden).
//!
//! The response is the full filtered list plus a `last_editor` head that
//! matches the same value `PostInfo.last_editor` exposes — clients that fetch
//! the contributors list separately from the post body can rely on the head
//! field instead of re-deriving it.

use axum::{
    Json,
    extract::{Path, State},
};
use serde::Serialize;
use std::sync::Arc;

use super::ApiError;
use crate::api::access::VisiblePost;
use crate::api::posts::Contributor;
use crate::serve::AppState;

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ContributorsResponse {
    pub contributors: Vec<Contributor>,
    pub last_editor: Option<Contributor>,
}

pub async fn list_for_post(
    State(state): State<Arc<AppState>>,
    Path((space, category, slug)): Path<(String, String, String)>,
    // The same read rule as the post itself, share links included.
    _post: VisiblePost,
) -> Result<Json<ContributorsResponse>, ApiError> {
    // Fetch all contributor rows.
    let rows = sakka_db::post_contributors::list_for_post(&state.pool, &space, &category, &slug)
        .await
        .map_err(|e| ApiError::internal(format!("contributors fetch failed: {}", e)))?;

    // Resolve every local contributor's opt-in status in a single query
    // instead of an `is_public_contributor` call per row.  The returned set
    // holds exactly the opted-in user ids (deny by default for the rest), so a
    // duplicate user_id row resolves identically to the others — preserving the
    // dedup the old per-request cache provided.
    let uids: Vec<i64> = rows.iter().filter_map(|r| r.user_id).collect();
    let public_ids = sakka_db::users::public_contributor_ids(&state.pool, &uids)
        .await
        .unwrap_or_default();

    let mut visible: Vec<Contributor> = Vec::new();
    for r in rows {
        let public = match r.user_id {
            Some(uid) => public_ids.contains(&uid),
            None => true, // git-only — visible by default
        };
        if !public {
            continue;
        }
        visible.push(Contributor::from_row(r));
    }

    let last_editor = visible.first().cloned();
    Ok(Json(ContributorsResponse {
        contributors: visible,
        last_editor,
    }))
}

/// The handler with its post resolved the way the extractor resolves it.
#[cfg(test)]
pub(crate) async fn list_with(
    state: Arc<AppState>,
    Path((space, category, slug)): Path<(String, String, String)>,
    headers: axum::http::HeaderMap,
    origin: crate::api::RequestOrigin,
    axum::extract::Query(query): axum::extract::Query<crate::api::posts::PostAccessQuery>,
) -> Result<Json<ContributorsResponse>, ApiError> {
    let user = crate::api::posts::try_extract_auth(&state, origin.0, &headers).await;
    let post = VisiblePost::resolve(
        &state,
        user.as_ref(),
        &space,
        &category,
        &slug,
        query.token.as_deref(),
    )
    .await?;
    list_for_post(State(state), Path((space, category, slug)), post).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::posts::PostAccessQuery;
    use crate::api::posts::tests::{
        create_post_in_db, create_post_on_disk, create_public_space_in_db, make_state,
    };
    use axum::extract::Query;
    use tempfile::TempDir;

    /// The contributor list reads the post source without holding the runtime thread.
    #[cfg(unix)]
    #[tokio::test]
    async fn contributor_list_reads_the_source_off_the_runtime_thread() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "held-contributors").await;
        create_post_on_disk(tmp.path(), "held-contributors", "general", "held");
        let path = Path((
            "held-contributors".to_string(),
            "general".to_string(),
            "held".to_string(),
        ));
        let request = list_with(
            state,
            path,
            axum::http::HeaderMap::new(),
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
            Query(PostAccessQuery::default()),
        );
        let response = crate::test_fifo::assert_reads_off_runtime(
            &tmp.path()
                .join("content/held-contributors/general/held.typ"),
            b"---\ntitle = \"Held\"\ndate = \"2026-01-01\"\n---\n= Held\n",
            request,
        )
        .await
        .unwrap();
        assert!(response.contributors.is_empty());
    }

    #[tokio::test]
    async fn returns_visible_contributors_for_public_post() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;

        let user_id = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&state.pool, user_id, "docs", "author")
            .await
            .unwrap();
        sakka_db::users::set_public_contributions(&state.pool, user_id, true)
            .await
            .unwrap();

        create_post_on_disk(tmp.path(), "docs", "general", "p");
        create_post_in_db(&state.pool, "docs", "general", "p", user_id).await;
        sakka_db::post_contributors::record_edit(
            &state.pool,
            "docs",
            "general",
            "p",
            "alice@localhost",
            Some(user_id),
            Some("alice"),
            1000,
        )
        .await
        .unwrap();

        // anon viewer (no headers) is fine for a public post in a public space
        let headers = axum::http::HeaderMap::new();
        let res = list_with(
            state.clone(),
            Path(("docs".into(), "general".into(), "p".into())),
            headers,
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
            Query(PostAccessQuery::default()),
        )
        .await
        .expect("public-post contributors should succeed for anonymous viewer");

        assert_eq!(res.0.contributors.len(), 1);
        assert_eq!(res.0.contributors[0].identity, "alice@localhost");
        assert!(res.0.last_editor.is_some());
        assert_eq!(
            res.0.last_editor.as_ref().unwrap().identity,
            "alice@localhost"
        );
    }

    #[tokio::test]
    async fn filters_out_opted_out_local_users() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;

        let user_id = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&state.pool, user_id, "docs", "author")
            .await
            .unwrap();
        // No set_public_contributions — defaults to false.

        create_post_on_disk(tmp.path(), "docs", "general", "p");
        create_post_in_db(&state.pool, "docs", "general", "p", user_id).await;
        sakka_db::post_contributors::record_edit(
            &state.pool,
            "docs",
            "general",
            "p",
            "alice@localhost",
            Some(user_id),
            Some("alice"),
            1000,
        )
        .await
        .unwrap();

        let headers = axum::http::HeaderMap::new();
        let res = list_with(
            state.clone(),
            Path(("docs".into(), "general".into(), "p".into())),
            headers,
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
            Query(PostAccessQuery::default()),
        )
        .await
        .expect("call should succeed");

        assert!(
            res.0.contributors.is_empty(),
            "opted-out user must not appear"
        );
        assert!(res.0.last_editor.is_none());
    }

    #[tokio::test]
    async fn git_only_contributor_is_visible_by_default() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;

        let viewer_id = sakka_db::users::create(
            &state.pool,
            "viewer",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&state.pool, viewer_id, "docs", "author")
            .await
            .unwrap();

        create_post_on_disk(tmp.path(), "docs", "general", "p");
        create_post_in_db(&state.pool, "docs", "general", "p", viewer_id).await;
        sakka_db::post_contributors::record_edit_from_git(
            &state.pool,
            "docs",
            "general",
            "p",
            "bob@external.com",
            Some("Bob"),
            1000,
            2000,
            3,
        )
        .await
        .unwrap();

        let headers = axum::http::HeaderMap::new();
        let res = list_with(
            state.clone(),
            Path(("docs".into(), "general".into(), "p".into())),
            headers,
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
            Query(PostAccessQuery::default()),
        )
        .await
        .expect("call should succeed");

        assert_eq!(res.0.contributors.len(), 1);
        assert_eq!(res.0.contributors[0].identity, "bob@external.com");
        assert!(!res.0.contributors[0].is_local);
        assert_eq!(res.0.contributors[0].edit_count, 3);
    }

    #[tokio::test]
    async fn draft_post_404s_for_non_author() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;

        let author_id = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&state.pool, author_id, "docs", "author")
            .await
            .unwrap();

        // Create a DRAFT post on disk.
        let post_dir = tmp.path().join("content").join("docs").join("general");
        std::fs::create_dir_all(&post_dir).unwrap();
        std::fs::write(
            post_dir.join("draft-p.typ"),
            "---\ntitle = \"Draft\"\ndate = \"2026-01-01\"\ndraft = true\n---\nbody\n",
        )
        .unwrap();
        create_post_in_db(&state.pool, "docs", "general", "draft-p", author_id).await;
        sakka_db::post_contributors::record_edit(
            &state.pool,
            "docs",
            "general",
            "draft-p",
            "alice@localhost",
            Some(author_id),
            Some("alice"),
            1000,
        )
        .await
        .unwrap();

        // Anonymous viewer (no headers) should get 404 on a draft.
        let headers = axum::http::HeaderMap::new();
        let err = list_with(
            state.clone(),
            Path(("docs".into(), "general".into(), "draft-p".into())),
            headers,
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
            Query(PostAccessQuery::default()),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn private_post_visible_via_share_token() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;

        let author_id = sakka_db::users::create(
            &state.pool,
            "author",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&state.pool, author_id, "docs", "author")
            .await
            .unwrap();
        sakka_db::users::set_public_contributions(&state.pool, author_id, true)
            .await
            .unwrap();

        // Create a published-private post.
        let post_dir = tmp.path().join("content").join("docs").join("general");
        std::fs::create_dir_all(&post_dir).unwrap();
        std::fs::write(
            post_dir.join("priv.typ"),
            "---\ntitle = \"Private\"\ndate = \"2026-01-01\"\nvisibility = \"private\"\n---\nbody\n",
        ).unwrap();
        create_post_in_db(&state.pool, "docs", "general", "priv", author_id).await;
        sakka_db::post_contributors::record_edit(
            &state.pool,
            "docs",
            "general",
            "priv",
            "author@localhost",
            Some(author_id),
            Some("author"),
            1000,
        )
        .await
        .unwrap();

        // Mint a share token using the same pattern as `posts.rs` tests
        // (see e.g. `valid_share_token_allows_private_access`):
        //   1. Ensure the post has a share nonce in `post_access`.
        //   2. Call `sakka_auth::share_token::create_share_token` with the
        //      AppState's share_secret (here: "test-share-secret"), the
        //      post path, the nonce, and an expiry.
        let nonce =
            sakka_db::post_access::ensure_share_nonce(&state.pool, "docs", "general", "priv")
                .await
                .unwrap();
        let token = sakka_auth::share_token::create_share_token(
            state.share_secret.as_bytes(),
            "docs/general/priv",
            &nonce,
            None,
            u64::MAX,
        );

        // Share-link recipient is anonymous (no auth headers).
        let res = list_with(
            state.clone(),
            Path(("docs".into(), "general".into(), "priv".into())),
            axum::http::HeaderMap::new(),
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
            Query(PostAccessQuery { token: Some(token) }),
        )
        .await
        .expect("share-token recipient should see contributors");

        assert_eq!(res.0.contributors.len(), 1);
        assert_eq!(res.0.contributors[0].identity, "author@localhost");
    }

    #[tokio::test]
    async fn private_post_404s_without_token_or_grant() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;

        let author_id = sakka_db::users::create(
            &state.pool,
            "author",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&state.pool, author_id, "docs", "author")
            .await
            .unwrap();

        // Create a published-private post.
        let post_dir = tmp.path().join("content").join("docs").join("general");
        std::fs::create_dir_all(&post_dir).unwrap();
        std::fs::write(
            post_dir.join("priv2.typ"),
            "---\ntitle = \"Private\"\ndate = \"2026-01-01\"\nvisibility = \"private\"\n---\nbody\n",
        ).unwrap();
        create_post_in_db(&state.pool, "docs", "general", "priv2", author_id).await;
        sakka_db::post_contributors::record_edit(
            &state.pool,
            "docs",
            "general",
            "priv2",
            "author@localhost",
            Some(author_id),
            Some("author"),
            1000,
        )
        .await
        .unwrap();

        // Anonymous viewer, no token, no bitfield grant: answered like a
        // post that does not exist.
        let err = list_with(
            state.clone(),
            Path(("docs".into(), "general".into(), "priv2".into())),
            axum::http::HeaderMap::new(),
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
            Query(PostAccessQuery::default()),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
    }
}
