//! Admin API for per-post access control — grant/revoke user access and
//! create/revoke share links.

use std::sync::Arc;

use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};

use crate::serve::AppState;

use super::ApiError;

// ── Request/Response types ──

#[derive(Deserialize)]
pub struct GrantRequest {
    pub user_id: i64,
}

#[derive(Debug, Serialize)]
pub struct GrantResponse {
    pub bit_index: u32,
    pub user_id: i64,
}

#[derive(Debug, Serialize)]
pub struct AccessListEntry {
    pub user_id: i64,
    pub username: String,
}

#[derive(Debug, Serialize)]
pub struct AccessListResponse {
    pub bit_index: Option<u32>,
    pub users: Vec<AccessListEntry>,
}

#[derive(Deserialize)]
pub struct ShareRequest {
    /// Hours until the link expires (default: 72)
    pub ttl_hours: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct ShareResponse {
    pub token: String,
    pub url: String,
    pub expires_at: u64,
}

#[derive(Debug, Serialize)]
pub struct RevokeShareResponse {
    pub revoked: bool,
}

// ── Handlers ──

/// Grant a user access to a private post.
pub async fn grant_access(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<crate::api::auth::AuthUser>,
    headers: HeaderMap,
    Path((space, category, slug)): Path<(String, String, String)>,
    Json(body): Json<GrantRequest>,
) -> Result<Json<GrantResponse>, ApiError> {
    let presenting_hash = if auth_user.id == 0 {
        None
    } else {
        Some(
            super::presented_credential_hash(&headers, state.is_https)
                .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?,
        )
    };
    let actor = match presenting_hash.as_deref() {
        Some(hash) => sakka_db::grant_authority::GrantActor::Personal {
            user_id: auth_user.id,
            presenting_hash: hash,
        },
        None => sakka_db::grant_authority::GrantActor::GlobalToken,
    };
    let bit_index = match sakka_db::post_access::grant_access_authorized(
        &state.pool,
        actor,
        &space,
        &category,
        &slug,
        body.user_id,
    )
    .await?
    {
        sakka_db::post_access::AccessGrantAdmission::Current(bit_index) => bit_index,
        sakka_db::post_access::AccessGrantAdmission::Missing => {
            return Err(ApiError::not_found("Post not found"));
        }
        sakka_db::post_access::AccessGrantAdmission::CredentialRevoked => {
            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "Credential revoked".into(),
            ));
        }
        sakka_db::post_access::AccessGrantAdmission::AuthorityRevoked => {
            return Err(ApiError::forbidden("Administrator permission required"));
        }
    };

    Ok(Json(GrantResponse {
        bit_index,
        user_id: body.user_id,
    }))
}

/// Revoke a user's access to a private post.
pub async fn revoke_access(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<crate::api::auth::AuthUser>,
    headers: HeaderMap,
    Path((space, category, slug, user_id)): Path<(String, String, String, i64)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("private-access-revoke", &auth_user.username)
        .await;
    let presenting_hash = if auth_user.id == 0 {
        None
    } else {
        Some(
            super::presented_credential_hash(&headers, state.is_https)
                .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?,
        )
    };
    let actor = match presenting_hash.as_deref() {
        Some(hash) => sakka_db::grant_authority::GrantActor::Personal {
            user_id: auth_user.id,
            presenting_hash: hash,
        },
        None => sakka_db::grant_authority::GrantActor::GlobalToken,
    };
    match sakka_db::post_access::revoke_access_authorized(
        &state.pool,
        actor,
        &space,
        &category,
        &slug,
        user_id,
    )
    .await?
    {
        sakka_db::post_access::AccessRevokeAdmission::Current => {}
        sakka_db::post_access::AccessRevokeAdmission::Missing => {
            return Err(ApiError::not_found("Post has no access control configured"));
        }
        sakka_db::post_access::AccessRevokeAdmission::CredentialRevoked => {
            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "Credential revoked".into(),
            ));
        }
        sakka_db::post_access::AccessRevokeAdmission::AuthorityRevoked => {
            return Err(ApiError::forbidden("Administrator permission required"));
        }
    }

    Ok(Json(serde_json::json!({ "revoked": true })))
}

/// List users who have access to a private post.
pub async fn list_access(
    State(state): State<Arc<AppState>>,
    Path((space, category, slug)): Path<(String, String, String)>,
) -> Result<Json<AccessListResponse>, ApiError> {
    let bit_index =
        sakka_db::post_access::get_bit_index(&state.pool, &space, &category, &slug).await?;

    let users = if let Some(idx) = bit_index {
        let rows = sakka_db::post_access::list_users_with_grants(&state.pool).await?;

        rows.into_iter()
            .filter(|(_, _, mask)| {
                mask.as_ref()
                    .is_some_and(|m| sakka_auth::bitfield::has_bit(m, idx))
            })
            .map(|(id, username, _)| AccessListEntry {
                user_id: id,
                username,
            })
            .collect()
    } else {
        Vec::new()
    };

    Ok(Json(AccessListResponse { bit_index, users }))
}

/// Create a share link for a private post.
pub async fn create_share_link(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<crate::api::auth::AuthUser>,
    headers: HeaderMap,
    Path((space, category, slug)): Path<(String, String, String)>,
    Json(body): Json<ShareRequest>,
) -> Result<Json<ShareResponse>, ApiError> {
    let presenting_hash = if auth_user.id == 0 {
        None
    } else {
        Some(
            super::presented_credential_hash(&headers, state.is_https)
                .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?,
        )
    };
    let actor = match presenting_hash.as_deref() {
        Some(hash) => sakka_db::grant_authority::GrantActor::Personal {
            user_id: auth_user.id,
            presenting_hash: hash,
        },
        None => sakka_db::grant_authority::GrantActor::GlobalToken,
    };
    let nonce = match sakka_db::post_access::ensure_share_nonce_authorized(
        &state.pool,
        actor,
        &space,
        &category,
        &slug,
    )
    .await?
    {
        sakka_db::post_access::ShareNonceAdmission::Current(nonce) => nonce,
        sakka_db::post_access::ShareNonceAdmission::CredentialRevoked => {
            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "Credential revoked".into(),
            ));
        }
        sakka_db::post_access::ShareNonceAdmission::AuthorityRevoked => {
            return Err(ApiError::forbidden("Administrator permission required"));
        }
    };
    let ttl = body.ttl_hours.unwrap_or(24);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| ApiError::internal_logged("System clock is set before 1970", error))?
        .as_secs();
    let expires_at = now + ttl * 3600;

    let secret = state.share_secret.as_bytes();

    let post_path = format!("{}/{}/{}", space, category, slug);
    let token = sakka_auth::share_token::create_share_token(secret, &post_path, &nonce, expires_at);

    let url = format!(
        "/api/spaces/{}/{}/posts/{}?token={}",
        space, category, slug, token,
    );

    Ok(Json(ShareResponse {
        token,
        url,
        expires_at,
    }))
}

/// Revoke all outstanding share links for a post by rotating its nonce.
pub async fn revoke_share_links(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<crate::api::auth::AuthUser>,
    headers: HeaderMap,
    Path((space, category, slug)): Path<(String, String, String)>,
) -> Result<Json<RevokeShareResponse>, ApiError> {
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("private-share-revoke", &auth_user.username)
        .await;
    let presenting_hash = if auth_user.id == 0 {
        None
    } else {
        Some(
            super::presented_credential_hash(&headers, state.is_https)
                .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?,
        )
    };
    let actor = match presenting_hash.as_deref() {
        Some(hash) => sakka_db::grant_authority::GrantActor::Personal {
            user_id: auth_user.id,
            presenting_hash: hash,
        },
        None => sakka_db::grant_authority::GrantActor::GlobalToken,
    };
    match sakka_db::post_access::rotate_share_nonce_authorized(
        &state.pool,
        actor,
        &space,
        &category,
        &slug,
    )
    .await?
    {
        sakka_db::grant_authority::GrantStatus::Current => {}
        sakka_db::grant_authority::GrantStatus::CredentialRevoked => {
            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "Credential revoked".into(),
            ));
        }
        sakka_db::grant_authority::GrantStatus::AuthorityRevoked => {
            return Err(ApiError::forbidden("Administrator permission required"));
        }
    }

    Ok(Json(RevokeShareResponse { revoked: true }))
}

#[cfg(test)]
mod inflight_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::State;
    use axum::http::StatusCode;
    use tempfile::TempDir;

    async fn grant_access(
        state: State<Arc<AppState>>,
        path: Path<(String, String, String)>,
        body: Json<GrantRequest>,
    ) -> Result<Json<GrantResponse>, ApiError> {
        super::grant_access(
            state,
            Extension(crate::api::auth::AuthUser {
                id: 0,
                username: "test-global-token".into(),
                role: "admin".into(),
            }),
            HeaderMap::new(),
            path,
            body,
        )
        .await
    }

    async fn create_share_link(
        state: State<Arc<AppState>>,
        path: Path<(String, String, String)>,
        body: Json<ShareRequest>,
    ) -> Result<Json<ShareResponse>, ApiError> {
        super::create_share_link(
            state,
            Extension(crate::api::auth::AuthUser {
                id: 0,
                username: "test-global-token".into(),
                role: "admin".into(),
            }),
            HeaderMap::new(),
            path,
            body,
        )
        .await
    }

    async fn revoke_access(
        state: State<Arc<AppState>>,
        path: Path<(String, String, String, i64)>,
    ) -> Result<Json<serde_json::Value>, ApiError> {
        super::revoke_access(
            state,
            Extension(crate::api::auth::AuthUser {
                id: 0,
                username: "test-global-token".into(),
                role: "admin".into(),
            }),
            HeaderMap::new(),
            path,
        )
        .await
    }

    async fn revoke_share_links(
        state: State<Arc<AppState>>,
        path: Path<(String, String, String)>,
    ) -> Result<Json<RevokeShareResponse>, ApiError> {
        super::revoke_share_links(
            state,
            Extension(crate::api::auth::AuthUser {
                id: 0,
                username: "test-global-token".into(),
                role: "admin".into(),
            }),
            HeaderMap::new(),
            path,
        )
        .await
    }

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        Arc::new(AppState {
            api_token_hash: Some("test-share-secret".to_string()),
            ..crate::serve::test_app_state(tmp, pool.clone()).await
        })
    }

    async fn create_user(state: &AppState, username: &str, role: sakka_db::users::Role) -> i64 {
        let hash = crate::api::auth_core::hash_password("password12345").unwrap();
        sakka_db::users::create(&state.pool, username, &hash, role)
            .await
            .unwrap()
    }

    async fn create_test_post(state: &AppState) {
        let row = sakka_db::posts::PostRow {
            space: "blog".into(),
            category: "general".into(),
            slug: "test-post".into(),
            title: "Test".into(),
            date: "2026-01-01".into(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: sakka_content::content::post_visibility::PostVisibility::Private,
            publish_at: None,
            content_type: "post".into(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".into(),
            file_mtime: 1000,
            author_id: None,
            license: None,
            cover: None,
        };
        sakka_db::posts::upsert(&state.pool, &row).await.unwrap();
    }

    fn post_path() -> (String, String, String) {
        ("blog".into(), "general".into(), "test-post".into())
    }

    // ── 1. grant_access creates bit_index ────────────────────────────────

    #[tokio::test]
    async fn test_grant_access_creates_bit_index() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let _uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        let target = create_user(&state, "reader", sakka_db::users::Role::User).await;
        create_test_post(&state).await;

        let resp = grant_access(
            State(state.clone()),
            Path(post_path()),
            Json(GrantRequest { user_id: target }),
        )
        .await
        .unwrap();

        assert_eq!(resp.0.user_id, target);
        // First bit_index assigned should be 0
        assert_eq!(resp.0.bit_index, 0);
        // Verify the grant persisted in the DB
        assert!(
            sakka_db::post_access::has_access(&state.pool, target, 0)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn test_grant_access_rejects_missing_post() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let reader = create_user(&state, "missing-post-reader", sakka_db::users::Role::User).await;
        let error = grant_access(
            State(state.clone()),
            Path(("blog".into(), "general".into(), "not-created".into())),
            Json(GrantRequest { user_id: reader }),
        )
        .await
        .expect_err("a missing post must not receive a grant");
        assert_eq!(error.0, StatusCode::NOT_FOUND);
        assert!(
            sakka_db::post_access::get_user_mask(&state.pool, reader)
                .await
                .unwrap()
                .is_empty()
        );
    }

    // test_grant_access_non_admin_rejected removed — admin gate moved to
    // enforce_policy middleware (Admin label); covered by admin_routes_reject_viewer/author.

    // ── 3. revoke_access removes grant ───────────────────────────────────

    #[tokio::test]
    async fn test_revoke_access_removes_grant() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let _uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        let target = create_user(&state, "reader", sakka_db::users::Role::User).await;
        create_test_post(&state).await;

        // Grant first
        let _ = grant_access(
            State(state.clone()),
            Path(post_path()),
            Json(GrantRequest { user_id: target }),
        )
        .await
        .unwrap();
        assert!(
            sakka_db::post_access::has_access(&state.pool, target, 0)
                .await
                .unwrap()
        );

        // Revoke
        let (space, category, slug) = post_path();
        let _ = revoke_access(State(state.clone()), Path((space, category, slug, target)))
            .await
            .unwrap();

        assert!(
            !sakka_db::post_access::has_access(&state.pool, target, 0)
                .await
                .unwrap()
        );
    }

    // ── 4. revoke on post with no bit_index returns 404 ─────────────────

    #[tokio::test]
    async fn test_revoke_access_no_bit_index_returns_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let _uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        create_test_post(&state).await;

        let (space, category, slug) = post_path();
        let err = revoke_access(State(state), Path((space, category, slug, 999)))
            .await
            .unwrap_err();

        assert_eq!(err.0, StatusCode::NOT_FOUND);
    }

    // ── 5. list_access on post with no grants ────────────────────────────

    #[tokio::test]
    async fn test_list_access_empty() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let _uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        create_test_post(&state).await;

        let resp = list_access(State(state), Path(post_path())).await.unwrap();

        assert!(resp.0.bit_index.is_none());
        assert!(resp.0.users.is_empty());
    }

    // ── 6. list_access shows granted users ───────────────────────────────

    #[tokio::test]
    async fn test_list_access_shows_granted_users() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let _admin_id = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        let user_a = create_user(&state, "alice", sakka_db::users::Role::User).await;
        let user_b = create_user(&state, "bob", sakka_db::users::Role::User).await;
        create_test_post(&state).await;

        // Grant both users
        for uid in [user_a, user_b] {
            let _ = grant_access(
                State(state.clone()),
                Path(post_path()),
                Json(GrantRequest { user_id: uid }),
            )
            .await
            .unwrap();
        }

        let resp = list_access(State(state), Path(post_path())).await.unwrap();

        assert_eq!(resp.0.bit_index, Some(0));
        let mut ids: Vec<i64> = resp.0.users.iter().map(|e| e.user_id).collect();
        ids.sort();
        assert_eq!(ids, vec![user_a, user_b]);
    }

    // ── 7. create_share_link returns non-empty token and URL ─────────────

    #[tokio::test]
    async fn test_create_share_link_returns_token() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let _uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        create_test_post(&state).await;

        let resp = create_share_link(
            State(state),
            Path(post_path()),
            Json(ShareRequest {
                ttl_hours: Some(24),
            }),
        )
        .await
        .unwrap();

        assert!(!resp.0.token.is_empty());
        assert!(resp.0.url.contains("token="));
        assert!(resp.0.url.contains("blog/general/posts/test-post"));
        assert!(resp.0.expires_at > 0);
    }

    // ── 8. create_share_link default 72h TTL ─────────────────────────────

    #[tokio::test]
    async fn test_create_share_link_default_ttl() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let _uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        create_test_post(&state).await;

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let resp = create_share_link(
            State(state),
            Path(post_path()),
            Json(ShareRequest { ttl_hours: None }),
        )
        .await
        .unwrap();

        // Default TTL is 24 hours = 86400 seconds
        let expected = now + 24 * 3600;
        // Allow 5 seconds of clock drift between now and handler execution
        assert!((resp.0.expires_at as i64 - expected as i64).unsigned_abs() < 5);
    }

    // ── 9. create_share_link custom TTL ──────────────────────────────────

    #[tokio::test]
    async fn test_create_share_link_custom_ttl() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let _uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        create_test_post(&state).await;

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let resp = create_share_link(
            State(state),
            Path(post_path()),
            Json(ShareRequest {
                ttl_hours: Some(168),
            }),
        )
        .await
        .unwrap();

        let expected = now + 168 * 3600;
        assert!((resp.0.expires_at as i64 - expected as i64).unsigned_abs() < 5);
    }

    // ── 10. revoke_share_links rotates nonce ─────────────────────────────

    #[tokio::test]
    async fn test_revoke_share_links_rotates_nonce() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let _uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        create_test_post(&state).await;

        // Create a share link to establish the initial nonce
        let _ = create_share_link(
            State(state.clone()),
            Path(post_path()),
            Json(ShareRequest {
                ttl_hours: Some(24),
            }),
        )
        .await
        .unwrap();

        let (space, cat, slug) = post_path();
        let nonce_before = sakka_db::post_access::get_share_nonce(&state.pool, &space, &cat, &slug)
            .await
            .unwrap()
            .expect("nonce should exist after share link creation");

        // Revoke all share links (rotates the nonce)
        let resp = revoke_share_links(State(state.clone()), Path(post_path()))
            .await
            .unwrap();
        assert!(resp.0.revoked);

        let (space, cat, slug) = post_path();
        let nonce_after = sakka_db::post_access::get_share_nonce(&state.pool, &space, &cat, &slug)
            .await
            .unwrap()
            .expect("nonce should exist after rotation");

        assert_ne!(nonce_before, nonce_after);
    }
}
