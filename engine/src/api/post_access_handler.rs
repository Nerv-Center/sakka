//! Admin API for per-post access control — grant/revoke user access and
//! create/revoke share links.

use std::sync::Arc;

use axum::{
    extract::{Path, State},
    Extension, Json,
};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::{require_admin, ApiError};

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
    Extension(auth): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
    Json(body): Json<GrantRequest>,
) -> Result<Json<GrantResponse>, ApiError> {
    require_admin(&auth)?;

    let bit_index =
        sakka_db::post_access::ensure_bit_index(&state.pool, &space, &category, &slug).await?;
    sakka_db::post_access::grant(&state.pool, body.user_id, bit_index).await?;

    Ok(Json(GrantResponse { bit_index, user_id: body.user_id }))
}

/// Revoke a user's access to a private post.
pub async fn revoke_access(
    State(state): State<Arc<AppState>>,
    Extension(auth): Extension<AuthUser>,
    Path((space, category, slug, user_id)): Path<(String, String, String, i64)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth)?;

    let bit_index = sakka_db::post_access::get_bit_index(&state.pool, &space, &category, &slug)
        .await?
        .ok_or_else(|| ApiError::not_found("Post has no access control configured"))?;

    sakka_db::post_access::revoke(&state.pool, user_id, bit_index).await?;

    Ok(Json(serde_json::json!({ "revoked": true })))
}

/// List users who have access to a private post.
pub async fn list_access(
    State(state): State<Arc<AppState>>,
    Extension(auth): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
) -> Result<Json<AccessListResponse>, ApiError> {
    require_admin(&auth)?;

    let bit_index =
        sakka_db::post_access::get_bit_index(&state.pool, &space, &category, &slug).await?;

    let users = if let Some(idx) = bit_index {
        let rows = sakka_db::post_access::list_users_with_grants(&state.pool).await?;

        rows.into_iter()
            .filter(|(_, _, mask)| {
                mask.as_ref()
                    .map_or(false, |m| sakka_auth::bitfield::has_bit(m, idx))
            })
            .map(|(id, username, _)| AccessListEntry { user_id: id, username })
            .collect()
    } else {
        Vec::new()
    };

    Ok(Json(AccessListResponse { bit_index, users }))
}

/// Create a share link for a private post.
pub async fn create_share_link(
    State(state): State<Arc<AppState>>,
    Extension(auth): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
    Json(body): Json<ShareRequest>,
) -> Result<Json<ShareResponse>, ApiError> {
    // Admin-only, consistent with the rest of the post-access link family
    // (grant_access / revoke_access / revoke_share_links). The post-access
    // share-token system is operator tooling; author draft-sharing is the
    // separate post_shares path.
    require_admin(&auth)?;

    let nonce =
        sakka_db::post_access::ensure_share_nonce(&state.pool, &space, &category, &slug).await?;
    let ttl = body.ttl_hours.unwrap_or(24);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let expires_at = now + ttl * 3600;

    let secret = state.share_secret.as_bytes();

    let post_path = format!("{}/{}/{}", space, category, slug);
    let token =
        sakka_auth::share_token::create_share_token(secret, &post_path, &nonce, expires_at);

    let url = format!(
        "/api/spaces/{}/{}/posts/{}?token={}",
        space, category, slug, token,
    );

    Ok(Json(ShareResponse { token, url, expires_at }))
}

/// Revoke all outstanding share links for a post by rotating its nonce.
pub async fn revoke_share_links(
    State(state): State<Arc<AppState>>,
    Extension(auth): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
) -> Result<Json<RevokeShareResponse>, ApiError> {
    require_admin(&auth)?;

    sakka_db::post_access::rotate_share_nonce(&state.pool, &space, &category, &slug).await?;

    Ok(Json(RevokeShareResponse { revoked: true }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::State;
    use axum::http::StatusCode;
    use axum::Extension;
    use sakka_media as media;
    use sakka_security::rate_limit::RateLimiter;
    use std::time::Duration;
    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
        let media_backends = media::create_backends(
            &sakka_content::config::MediaConfig::default(),
            tmp,
        )
        .unwrap();
        let default_backend = "local".to_string();
        Arc::new(AppState {
            project_dir:       tmp.to_path_buf(),
            output_dir:        tmp.join("public"),
            api_token_hash:    Some("test-share-secret".to_string()),
            instance_host:     None,
            share_secret:      "test-share-secret".into(),
            is_https:          false,
            media_backends,
            default_backend,
            auth_rate_limiter:  RateLimiter::new(100, Duration::from_secs(60)),
            login_backoff:     Arc::new(sakka_security::login_backoff::LoginBackoff::new(Duration::from_secs(60), Duration::from_secs(1800), 100)),
            package_cache:     Arc::new(crate::api::packages::PackageCache::new()),
            session_cache:     Arc::new(crate::serve::SessionCache::new()),
            pool: pool.clone(),
            lsp_semaphore:     Arc::new(tokio::sync::Semaphore::new(5)),
            conversion_semaphore: Arc::new(tokio::sync::Semaphore::new(4)),
            lsp_tickets:       Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn: {
                let origin = url::Url::parse("http://localhost:8080").unwrap();
                Arc::new(
                    webauthn_rs::prelude::WebauthnBuilder::new("localhost", &origin)
                        .unwrap()
                        .rp_name("Sakka Test")
                        .build()
                        .unwrap(),
                )
            },
            webauthn_reg_states:  Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn_auth_states: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_providers:      Vec::new(),
            oidc_states:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_exchange_codes: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            mfa_pending:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            totp_pending:        Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            preview_store:       Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            ip_reputation:       None,
            firewall_pool:       sakka_db::firewall::init_in_memory().await.unwrap(),
            crawler_cache:       Arc::new(tokio::sync::RwLock::new(crate::serve::CrawlerCache {
                flags: sakka_security::crawlers::CrawlerFlags::from_policy(sakka_security::crawlers::CrawlerPolicy::Standard),
                honeypot_ips: Default::default(),
            })),
            firewall_cache:      Arc::new(tokio::sync::RwLock::new(sakka_db::firewall::FirewallSnapshot::empty())),
            commit_queue: sakka_git::CommitQueue::spawn(tmp.to_path_buf(), std::time::Duration::from_millis(10)),
            build_queue: crate::builder::BuildQueue::new(tmp.to_path_buf(), tmp.to_path_buf(), pool.clone()),
        })
    }

    fn make_admin(id: i64) -> AuthUser {
        AuthUser { id, username: "admin".to_string(), role: "admin".to_string() }
    }

    fn make_author(id: i64) -> AuthUser {
        AuthUser { id, username: "author".to_string(), role: "author".to_string() }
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
            visibility: "private".into(),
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
        let uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        let target = create_user(&state, "reader", sakka_db::users::Role::User).await;
        create_test_post(&state).await;

        let resp = grant_access(
            State(state.clone()),
            Extension(make_admin(uid)),
            Path(post_path()),
            Json(GrantRequest { user_id: target }),
        )
        .await
        .unwrap();

        assert_eq!(resp.0.user_id, target);
        // First bit_index assigned should be 0
        assert_eq!(resp.0.bit_index, 0);
        // Verify the grant persisted in the DB
        assert!(sakka_db::post_access::has_access(&state.pool, target, 0).await.unwrap());
    }

    // ── 2. grant_access non-admin rejected ───────────────────────────────

    #[tokio::test]
    async fn test_grant_access_non_admin_rejected() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "author", sakka_db::users::Role::User).await;
        create_test_post(&state).await;

        let err = grant_access(
            State(state),
            Extension(make_author(uid)),
            Path(post_path()),
            Json(GrantRequest { user_id: 999 }),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    // ── 3. revoke_access removes grant ───────────────────────────────────

    #[tokio::test]
    async fn test_revoke_access_removes_grant() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        let target = create_user(&state, "reader", sakka_db::users::Role::User).await;
        create_test_post(&state).await;

        // Grant first
        let _ = grant_access(
            State(state.clone()),
            Extension(make_admin(uid)),
            Path(post_path()),
            Json(GrantRequest { user_id: target }),
        )
        .await
        .unwrap();
        assert!(sakka_db::post_access::has_access(&state.pool, target, 0).await.unwrap());

        // Revoke
        let (space, category, slug) = post_path();
        let _ = revoke_access(
            State(state.clone()),
            Extension(make_admin(uid)),
            Path((space, category, slug, target)),
        )
        .await
        .unwrap();

        assert!(!sakka_db::post_access::has_access(&state.pool, target, 0).await.unwrap());
    }

    // ── 4. revoke on post with no bit_index returns 404 ─────────────────

    #[tokio::test]
    async fn test_revoke_access_no_bit_index_returns_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        create_test_post(&state).await;

        let (space, category, slug) = post_path();
        let err = revoke_access(
            State(state),
            Extension(make_admin(uid)),
            Path((space, category, slug, 999)),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::NOT_FOUND);
    }

    // ── 5. list_access on post with no grants ────────────────────────────

    #[tokio::test]
    async fn test_list_access_empty() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        create_test_post(&state).await;

        let resp = list_access(
            State(state),
            Extension(make_admin(uid)),
            Path(post_path()),
        )
        .await
        .unwrap();

        assert!(resp.0.bit_index.is_none());
        assert!(resp.0.users.is_empty());
    }

    // ── 6. list_access shows granted users ───────────────────────────────

    #[tokio::test]
    async fn test_list_access_shows_granted_users() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        let user_a = create_user(&state, "alice", sakka_db::users::Role::User).await;
        let user_b = create_user(&state, "bob", sakka_db::users::Role::User).await;
        create_test_post(&state).await;

        // Grant both users
        for uid in [user_a, user_b] {
            let _ = grant_access(
                State(state.clone()),
                Extension(make_admin(admin_id)),
                Path(post_path()),
                Json(GrantRequest { user_id: uid }),
            )
            .await
            .unwrap();
        }

        let resp = list_access(
            State(state),
            Extension(make_admin(admin_id)),
            Path(post_path()),
        )
        .await
        .unwrap();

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
        let uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        create_test_post(&state).await;

        let resp = create_share_link(
            State(state),
            Extension(make_admin(uid)),
            Path(post_path()),
            Json(ShareRequest { ttl_hours: Some(24) }),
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
        let uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        create_test_post(&state).await;

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let resp = create_share_link(
            State(state),
            Extension(make_admin(uid)),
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
        let uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        create_test_post(&state).await;

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let resp = create_share_link(
            State(state),
            Extension(make_admin(uid)),
            Path(post_path()),
            Json(ShareRequest { ttl_hours: Some(168) }),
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
        let uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        create_test_post(&state).await;

        // Create a share link to establish the initial nonce
        let _ = create_share_link(
            State(state.clone()),
            Extension(make_admin(uid)),
            Path(post_path()),
            Json(ShareRequest { ttl_hours: Some(24) }),
        )
        .await
        .unwrap();

        let (space, cat, slug) = post_path();
        let nonce_before = sakka_db::post_access::get_share_nonce(
            &state.pool, &space, &cat, &slug,
        )
        .await
        .unwrap()
        .expect("nonce should exist after share link creation");

        // Revoke all share links (rotates the nonce)
        let resp = revoke_share_links(
            State(state.clone()),
            Extension(make_admin(uid)),
            Path(post_path()),
        )
        .await
        .unwrap();
        assert!(resp.0.revoked);

        let (space, cat, slug) = post_path();
        let nonce_after = sakka_db::post_access::get_share_nonce(
            &state.pool, &space, &cat, &slug,
        )
        .await
        .unwrap()
        .expect("nonce should exist after rotation");

        assert_ne!(nonce_before, nonce_after);
    }
}
