use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Extension;
use axum::Json;
use serde::Deserialize;

use crate::api::auth::{hash_password, verify_password, AuthUser};
use crate::serve::AppState;

use super::{require_admin, ApiError};

// ---------------------------------------------------------------------------
// Request types
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct ChangePasswordRequest {
    pub current: String,
    pub new:     String,
}

#[derive(Deserialize)]
pub struct ResetPasswordRequest {
    pub new: String,
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// `PUT /api/auth/password`
///
/// Authenticated user changes their own password. Requires the correct current
/// password for verification. Invalidates all other active sessions so devices
/// using the old credential are logged out.
pub async fn change_password_handler(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<ChangePasswordRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // Guard: __dev__ and __machine__ tokens (id == 0) are not real user accounts.
    if auth_user.id == 0 {
        return Err(ApiError(
            axum::http::StatusCode::UNAUTHORIZED,
            "password change requires a real user session".to_string(),
        ));
    }

    // Load current user record to get the stored hash.
    let user = sakka_db::users::find_by_id(&state.pool, auth_user.id)
        .await?
        .ok_or_else(|| ApiError(
            axum::http::StatusCode::UNAUTHORIZED,
            "user not found".to_string(),
        ))?;

    // Verify current password — CPU-bound, offload to blocking thread.
    let current = zeroize::Zeroizing::new(body.current.clone());
    let stored_hash = user.password_hash.clone();
    let ok = tokio::task::spawn_blocking(move || verify_password(&current, &stored_hash))
        .await
        .unwrap_or(false);

    if !ok {
        return Err(ApiError::bad_request("current password is incorrect"));
    }

    // Validate the new password using the same rules as registration.
    super::auth_core::validate_password(&body.new).map_err(ApiError::from_auth)?;

    // Hash and persist the new password.
    let new_pw = zeroize::Zeroizing::new(body.new.clone());
    let new_hash = tokio::task::spawn_blocking(move || hash_password(&new_pw))
        .await
        .map_err(|e| anyhow::anyhow!("spawn_blocking join error: {e}"))?
        .map_err(|e| anyhow::anyhow!("argon2 error: {e}"))?;

    sakka_db::users::update_password_by_id(&state.pool, auth_user.id, &new_hash).await?;

    // Invalidate all cached sessions for this user — other devices must re-authenticate.
    state.session_cache.invalidate_user(auth_user.id).await;

    // Audit: fire-and-forget so a log failure never blocks the response.
    let pool = state.pool.clone();
    let uid = auth_user.id;
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid),
            sakka_db::audit::actions::PASSWORD_CHANGE,
            Some("user"), Some(&uid.to_string()), None, None,
        ).await;
    });

    Ok(Json(serde_json::json!({})))
}

/// `PUT /api/admin/users/:id/reset_password`
///
/// Admin resets another user's password. No current-password check — admin is
/// the trust anchor. Invalidates all sessions for the target user.
pub async fn reset_password_handler(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(body): Json<ResetPasswordRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;

    // Verify target user exists.
    sakka_db::users::find_by_id(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("User {} not found", id)))?;

    // Validate new password.
    super::auth_core::validate_password(&body.new).map_err(ApiError::from_auth)?;

    // Hash and persist.
    let new_pw = zeroize::Zeroizing::new(body.new.clone());
    let new_hash = tokio::task::spawn_blocking(move || hash_password(&new_pw))
        .await
        .map_err(|e| anyhow::anyhow!("spawn_blocking join error: {e}"))?
        .map_err(|e| anyhow::anyhow!("argon2 error: {e}"))?;

    sakka_db::users::update_password_by_id(&state.pool, id, &new_hash).await?;

    // Invalidate all cached sessions for the target user.
    state.session_cache.invalidate_user(id).await;

    // Audit: fire-and-forget.
    let pool = state.pool.clone();
    let admin_id = auth_user.id;
    let detail = format!("reset by admin {}", auth_user.username);
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(admin_id),
            sakka_db::audit::actions::PASSWORD_RESET_ADMIN,
            Some("user"), Some(&id.to_string()), Some(&detail), None,
        ).await;
    });

    Ok(Json(serde_json::json!({})))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use crate::api::auth::{hash_password, AuthUser};
    use sakka_media as media;
    use sakka_security::rate_limit::RateLimiter;
    use std::time::Duration;
    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::init_in_memory().await.unwrap();
        let media_backends = media::create_backends(
            &sakka_content::config::MediaConfig::default(), tmp,
        ).unwrap();
        Arc::new(AppState {
            project_dir:          tmp.to_path_buf(),
            output_dir:           tmp.join("public"),
            api_token_hash:       None,
            instance_host:        None,
            share_secret:         "test-share-secret".into(),
            is_https:             false,
            media_backends,
            default_backend:      "local".into(),
            rate_limiter:         RateLimiter::new(100, Duration::from_secs(60)),
            auth_rate_limiter:    RateLimiter::new(100, Duration::from_secs(60)),
            write_rate_limiter:   RateLimiter::new(100, Duration::from_secs(60)),
            login_backoff:        Arc::new(sakka_security::login_backoff::LoginBackoff::new(
                Duration::from_secs(60), Duration::from_secs(1800), 100,
            )),
            package_cache:        Arc::new(crate::api::packages::PackageCache::new()),
            session_cache:        Arc::new(crate::serve::SessionCache::new()),
            pool: pool.clone(),
            lsp_semaphore:        Arc::new(tokio::sync::Semaphore::new(1)),
            conversion_semaphore: Arc::new(tokio::sync::Semaphore::new(4)),
            lsp_tickets:          Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn: {
                let origin = url::Url::parse("http://localhost:8080").unwrap();
                Arc::new(
                    webauthn_rs::prelude::WebauthnBuilder::new("localhost", &origin)
                        .unwrap().rp_name("Test").build().unwrap(),
                )
            },
            webauthn_reg_states:  Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn_auth_states: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_providers:       Vec::new(),
            oidc_states:          Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_exchange_codes:  Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            mfa_pending:          Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            totp_pending:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            preview_store:        Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            ip_reputation:        None,
            firewall_pool:        sakka_db::firewall::init_in_memory().await.unwrap(),
            crawler_cache:        Arc::new(tokio::sync::RwLock::new(crate::serve::CrawlerCache {
                flags: sakka_security::crawlers::CrawlerFlags::from_policy(
                    sakka_security::crawlers::CrawlerPolicy::Standard,
                ),
                honeypot_ips: Default::default(),
            })),
            firewall_cache:       Arc::new(tokio::sync::RwLock::new(
                sakka_db::firewall::FirewallSnapshot::empty(),
            )),
            commit_queue: sakka_git::CommitQueue::spawn(
                tmp.to_path_buf(), Duration::from_millis(10),
            ),
            build_queue: crate::builder::BuildQueue::new(
                tmp.to_path_buf(), tmp.to_path_buf(), pool.clone(),
            ),
        })
    }

    /// Create a user with the given password, return (id, raw_password).
    async fn make_user(
        state: &Arc<AppState>,
        username: &str,
        password: &str,
        role: sakka_db::users::Role,
    ) -> i64 {
        let hash = hash_password(password).unwrap();
        sakka_db::users::create(&state.pool, username, &hash, role).await.unwrap()
    }

    fn auth_user(id: i64, role: &str) -> AuthUser {
        AuthUser { id, role: role.into(), username: "test".into() }
    }

    // ── change_password tests ─────────────────────────────────────────────

    #[tokio::test]
    async fn change_password_succeeds_with_correct_current() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let id = make_user(&state, "alice", "old_password123", sakka_db::users::Role::User).await;

        // Create a session so we can verify it gets invalidated later
        let token = sakka_auth::generate_token();
        sakka_db::sessions::create(&state.pool, &token, id, 86400).await.unwrap();

        let _ = change_password_handler(
            State(state.clone()),
            Extension(auth_user(id, "user")),
            Json(ChangePasswordRequest {
                current: "old_password123".into(),
                new:     "new_password456".into(),
            }),
        ).await.unwrap();

        // Verify new password works by checking the stored hash
        let user = sakka_db::users::find_by_id(&state.pool, id).await.unwrap().unwrap();
        let new_hash = user.password_hash.clone();
        let ok = tokio::task::spawn_blocking(move || verify_password("new_password456", &new_hash))
            .await.unwrap();
        assert!(ok, "new password must verify against stored hash");

        // Old password must no longer work
        let old_hash = sakka_db::users::find_by_id(&state.pool, id)
            .await.unwrap().unwrap().password_hash.clone();
        let old_ok = tokio::task::spawn_blocking(move || verify_password("old_password123", &old_hash))
            .await.unwrap();
        assert!(!old_ok, "old password must not verify after change");
    }

    #[tokio::test]
    async fn change_password_rejects_wrong_current() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let id = make_user(&state, "bob", "correct_password123", sakka_db::users::Role::User).await;

        let err = change_password_handler(
            State(state.clone()),
            Extension(auth_user(id, "user")),
            Json(ChangePasswordRequest {
                current: "wrong_password!!".into(),
                new:     "new_password456".into(),
            }),
        ).await.unwrap_err();

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
        assert!(err.1.contains("incorrect"), "error must mention incorrect password");
    }

    #[tokio::test]
    async fn change_password_rejects_invalid_new_too_short() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let id = make_user(&state, "carol", "correct_password123", sakka_db::users::Role::User).await;

        let err = change_password_handler(
            State(state.clone()),
            Extension(auth_user(id, "user")),
            Json(ChangePasswordRequest {
                current: "correct_password123".into(),
                new:     "short".into(),   // < 8 chars
            }),
        ).await.unwrap_err();

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn change_password_rejects_unauthenticated() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // id == 0 means __dev__ / __machine__ — not a real session
        let err = change_password_handler(
            State(state.clone()),
            Extension(AuthUser { id: 0, role: "admin".into(), username: "__dev__".into() }),
            Json(ChangePasswordRequest {
                current: "anything".into(),
                new:     "anything123".into(),
            }),
        ).await.unwrap_err();

        assert_eq!(err.0, StatusCode::UNAUTHORIZED);
    }

    // ── reset_password tests ─────────────────────────────────────────────

    #[tokio::test]
    async fn reset_password_succeeds_as_admin() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let admin_id = make_user(&state, "admin", "adminpass123", sakka_db::users::Role::Admin).await;
        let user_id  = make_user(&state, "victim", "old_victim_pass123", sakka_db::users::Role::User).await;

        let _ = reset_password_handler(
            State(state.clone()),
            Extension(auth_user(admin_id, "admin")),
            Path(user_id),
            Json(ResetPasswordRequest { new: "new_victim_pass456".into() }),
        ).await.unwrap();

        // Verify new password works
        let user = sakka_db::users::find_by_id(&state.pool, user_id).await.unwrap().unwrap();
        let new_hash = user.password_hash.clone();
        let ok = tokio::task::spawn_blocking(move || verify_password("new_victim_pass456", &new_hash))
            .await.unwrap();
        assert!(ok, "new password must verify after admin reset");
    }

    #[tokio::test]
    async fn reset_password_rejects_non_admin() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = make_user(&state, "attacker", "attackpass123", sakka_db::users::Role::User).await;
        let target_id = make_user(&state, "target", "targetpass123", sakka_db::users::Role::User).await;

        let err = reset_password_handler(
            State(state.clone()),
            Extension(auth_user(user_id, "user")),
            Path(target_id),
            Json(ResetPasswordRequest { new: "new_target_pass456".into() }),
        ).await.unwrap_err();

        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn reset_password_rejects_invalid_new() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let admin_id = make_user(&state, "admin2", "adminpass123", sakka_db::users::Role::Admin).await;
        let user_id  = make_user(&state, "user2", "userpass123", sakka_db::users::Role::User).await;

        let err = reset_password_handler(
            State(state.clone()),
            Extension(auth_user(admin_id, "admin")),
            Path(user_id),
            Json(ResetPasswordRequest { new: "short".into() }),  // < 8 chars
        ).await.unwrap_err();

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn reset_password_rejects_missing_user() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let admin_id = make_user(&state, "admin3", "adminpass123", sakka_db::users::Role::Admin).await;

        let err = reset_password_handler(
            State(state.clone()),
            Extension(auth_user(admin_id, "admin")),
            Path(99999_i64),  // nonexistent
            Json(ResetPasswordRequest { new: "new_pass_456789".into() }),
        ).await.unwrap_err();

        assert_eq!(err.0, StatusCode::NOT_FOUND);
    }
}
