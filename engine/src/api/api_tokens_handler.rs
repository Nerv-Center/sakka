use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use sakka_auth::sha256_hex;

use super::ApiError;

#[derive(Debug, Serialize)]
pub struct ApiTokenEntry {
    pub id:           i64,
    pub name:         String,
    pub token_hash:   String,
    pub created_at:   i64,
    pub last_used_at: Option<i64>,
    pub expires_at:   Option<i64>,
}

impl From<sakka_db::api_tokens::ApiTokenRow> for ApiTokenEntry {
    fn from(r: sakka_db::api_tokens::ApiTokenRow) -> Self {
        ApiTokenEntry {
            id:           r.id,
            name:         r.name,
            token_hash:   r.token_hash,
            created_at:   r.created_at,
            last_used_at: r.last_used_at,
            expires_at:   r.expires_at,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct CreateTokenResponse {
    pub token:      String,   // raw token — shown once
    pub id:         i64,
    pub name:       String,
    pub created_at: i64,
    pub expires_at: Option<i64>,
}

#[derive(Deserialize)]
pub struct CreateTokenRequest {
    pub name:              String,
    pub expires_in_days:   Option<u32>,
}

/// `GET /api/auth/tokens`
///
/// Lists the current user's personal API tokens (metadata only — no raw tokens).
pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<Vec<ApiTokenEntry>>, ApiError> {
    let rows = sakka_db::api_tokens::list_for_user(&state.pool, auth_user.id).await?;
    Ok(Json(rows.into_iter().map(ApiTokenEntry::from).collect()))
}

/// `POST /api/auth/tokens`
///
/// Creates a new personal API token. Returns the raw token (shown once — store it).
pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<CreateTokenRequest>,
) -> Result<Json<CreateTokenResponse>, ApiError> {
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::bad_request("token name must not be empty"));
    }
    if name.len() > 64 {
        return Err(ApiError::bad_request("token name must be at most 64 characters"));
    }

    let raw_token = uuid::Uuid::new_v4().to_string();
    let token_hash = sha256_hex(&raw_token);

    let now = chrono::Utc::now().timestamp();
    let expires_at = payload.expires_in_days
        .map(|days| now + (days as i64) * 86400);

    let id = sakka_db::api_tokens::create(
        &state.pool,
        auth_user.id,
        &name,
        &token_hash,
        expires_at,
    ).await?;

    Ok(Json(CreateTokenResponse {
        token: raw_token,
        id,
        name,
        created_at: now,
        expires_at,
    }))
}

/// `DELETE /api/auth/tokens/:id`
///
/// Deletes one of the current user's API tokens. The user can only delete
/// their own tokens (enforced by listing and checking ownership).
pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // Verify ownership before deletion.
    let owned = sakka_db::api_tokens::list_for_user(&state.pool, auth_user.id)
        .await?
        .into_iter()
        .any(|t| t.id == id);

    if !owned {
        return Err(ApiError::not_found("token not found"));
    }

    sakka_db::api_tokens::delete(&state.pool, id).await?;
    Ok(Json(serde_json::json!({ "deleted": id })))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::auth::AuthUser;
    use axum::http::StatusCode;
    use sakka_security::rate_limit::RateLimiter;
    use sakka_media as media;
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
            api_token_hash:    None,
            instance_host:     None,
            share_secret:      "test-share-secret".into(),
            is_https:          false,
            media_backends,
            default_backend,
            rate_limiter:      RateLimiter::new(100, Duration::from_secs(60)),
            auth_rate_limiter:  RateLimiter::new(100, Duration::from_secs(60)),
            write_rate_limiter: RateLimiter::new(100, Duration::from_secs(60)),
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

    fn make_auth_user(id: i64) -> AuthUser {
        AuthUser { id, username: "testuser".to_string(), role: "admin".to_string() }
    }

    async fn create_user(state: &AppState, username: &str) -> i64 {
        let hash = crate::api::auth_core::hash_password("password12345").unwrap();
        sakka_db::users::create(&state.pool, username, &hash, sakka_db::users::Role::Admin)
            .await
            .unwrap()
    }

    // -- sha256_hex --------------------------------------------------------

    #[test]
    fn test_sha256_hex_deterministic() {
        let a = sha256_hex("hello");
        let b = sha256_hex("hello");
        assert_eq!(a, b, "same input must produce the same hash");

        let c = sha256_hex("world");
        assert_ne!(a, c, "different inputs must produce different hashes");
    }

    #[test]
    fn test_sha256_hex_length() {
        // SHA-256 produces 32 bytes → 64 hex characters
        assert_eq!(sha256_hex("").len(), 64);
        assert_eq!(sha256_hex("short").len(), 64);
        assert_eq!(sha256_hex(&"x".repeat(10_000)).len(), 64);

        // Verify all characters are valid lowercase hex
        for ch in sha256_hex("test").chars() {
            assert!(ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase());
        }
    }

    // -- list --------------------------------------------------------------

    #[tokio::test]
    async fn test_list_empty_for_new_user() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;

        let Json(entries) = list(State(state), Extension(make_auth_user(uid)))
            .await
            .unwrap();
        assert!(entries.is_empty());
    }

    // -- create ------------------------------------------------------------

    #[tokio::test]
    async fn test_create_returns_raw_token() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;

        let Json(resp) = create(
            State(state),
            Extension(make_auth_user(uid)),
            Json(CreateTokenRequest {
                name: "ci-deploy".to_string(),
                expires_in_days: None,
            }),
        )
        .await
        .unwrap();

        assert!(!resp.token.is_empty(), "raw token must be returned");
        assert_eq!(resp.name, "ci-deploy");
        assert!(resp.id > 0);
    }

    #[tokio::test]
    async fn test_create_empty_name_rejected() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;

        // Completely empty
        let err = create(
            State(state.clone()),
            Extension(make_auth_user(uid)),
            Json(CreateTokenRequest {
                name: "".to_string(),
                expires_in_days: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);

        // Whitespace-only (trimmed to empty)
        let err = create(
            State(state),
            Extension(make_auth_user(uid)),
            Json(CreateTokenRequest {
                name: "   ".to_string(),
                expires_in_days: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_create_name_too_long_rejected() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;

        let long_name = "a".repeat(65);
        let err = create(
            State(state),
            Extension(make_auth_user(uid)),
            Json(CreateTokenRequest {
                name: long_name,
                expires_in_days: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_create_with_expiry() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;

        let Json(resp) = create(
            State(state),
            Extension(make_auth_user(uid)),
            Json(CreateTokenRequest {
                name: "short-lived".to_string(),
                expires_in_days: Some(30),
            }),
        )
        .await
        .unwrap();

        let expires = resp.expires_at.expect("expires_at should be set");
        // 30 days = 2_592_000 seconds from created_at
        assert_eq!(expires - resp.created_at, 30 * 86400);
    }

    #[tokio::test]
    async fn test_create_without_expiry() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;

        let Json(resp) = create(
            State(state),
            Extension(make_auth_user(uid)),
            Json(CreateTokenRequest {
                name: "permanent".to_string(),
                expires_in_days: None,
            }),
        )
        .await
        .unwrap();

        assert!(resp.expires_at.is_none(), "no expiry requested → None");
    }

    // -- list after create -------------------------------------------------

    #[tokio::test]
    async fn test_list_after_create() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;
        let auth = make_auth_user(uid);

        let _ = create(
            State(state.clone()),
            Extension(auth.clone()),
            Json(CreateTokenRequest {
                name: "my-token".to_string(),
                expires_in_days: None,
            }),
        )
        .await
        .unwrap();

        let Json(entries) = list(State(state), Extension(auth))
            .await
            .unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "my-token");
    }

    // -- delete ------------------------------------------------------------

    #[tokio::test]
    async fn test_delete_own_token() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;
        let auth = make_auth_user(uid);

        let Json(created) = create(
            State(state.clone()),
            Extension(auth.clone()),
            Json(CreateTokenRequest {
                name: "disposable".to_string(),
                expires_in_days: None,
            }),
        )
        .await
        .unwrap();

        let Json(resp) = delete(
            State(state.clone()),
            Extension(auth.clone()),
            Path(created.id),
        )
        .await
        .unwrap();
        assert_eq!(resp["deleted"], serde_json::json!(created.id));

        // Confirm it's gone
        let Json(entries) = list(State(state), Extension(auth))
            .await
            .unwrap();
        assert!(entries.is_empty());
    }

    #[tokio::test]
    async fn test_delete_other_users_token_returns_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let uid_a = create_user(&state, "alice").await;
        let uid_b = create_user(&state, "bob").await;

        let auth_a = AuthUser { id: uid_a, username: "alice".to_string(), role: "admin".to_string() };
        let auth_b = AuthUser { id: uid_b, username: "bob".to_string(), role: "admin".to_string() };

        // Alice creates a token
        let Json(created) = create(
            State(state.clone()),
            Extension(auth_a),
            Json(CreateTokenRequest {
                name: "alice-secret".to_string(),
                expires_in_days: None,
            }),
        )
        .await
        .unwrap();

        // Bob tries to delete it → 404
        let err = delete(
            State(state),
            Extension(auth_b),
            Path(created.id),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn test_delete_nonexistent_returns_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;

        let err = delete(
            State(state),
            Extension(make_auth_user(uid)),
            Path(999),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::NOT_FOUND);
    }
}
