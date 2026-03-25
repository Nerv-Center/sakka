use std::sync::Arc;
use std::time::Instant;

use axum::extract::State;
use axum::http::StatusCode;
use axum::Extension;
use axum::Json;
use rand::RngExt;
use serde::Deserialize;
use totp_rs::{Algorithm, Secret, TOTP};

use crate::serve::AppState;

use super::auth::{generate_token, AuthResponse, UserInfo, SESSION_TTL_SECS};
use super::{ApiError, auth::AuthUser};

// ---------------------------------------------------------------------------
// Request types
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct VerifyRequest {
    mfa_token: String,
    code:      String,
}

#[derive(Deserialize)]
pub struct ConfirmRequest {
    code: String,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Build a TOTP instance from a base32-encoded secret.
fn totp_from_base32(base32: &str) -> Result<TOTP, ApiError> {
    let secret_bytes = Secret::Encoded(base32.to_string())
        .to_bytes()
        .map_err(|e| ApiError::bad_request(format!("Invalid TOTP secret: {e}")))?;
    TOTP::new(Algorithm::SHA1, 6, 1, 30, secret_bytes, None, String::new())
        .map_err(|e| ApiError::bad_request(format!("TOTP init error: {e}")))
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// `POST /auth/totp/verify`
///
/// Redeems an MFA token (issued by the login endpoint when TOTP is enrolled)
/// alongside a TOTP code. On success, creates a full session and returns
/// an AuthResponse identical to a normal login.
pub async fn verify(
    State(state): State<Arc<AppState>>,
    Json(body): Json<VerifyRequest>,
) -> Result<Json<AuthResponse>, ApiError> {
    // --- Look up and consume the MFA token (single-use) ---
    let user_id = {
        let mut map = state.mfa_pending.lock().await;
        let cutoff = Instant::now()
            .checked_sub(std::time::Duration::from_secs(300))
            .unwrap_or(Instant::now());
        match map.remove(&body.mfa_token) {
            Some((uid, ts)) if ts > cutoff => uid,
            Some(_) => {
                return Err(ApiError(
                    StatusCode::UNAUTHORIZED,
                    "MFA token expired — please sign in again".to_string(),
                ));
            }
            None => {
                return Err(ApiError(
                    StatusCode::UNAUTHORIZED,
                    "Invalid MFA token".to_string(),
                ));
            }
        }
    };

    // --- Retrieve TOTP secret for this user ---
    let secret = sakka_db::totp::get_secret(&state.pool, user_id)
        .await?
        .ok_or_else(|| {
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                "TOTP configuration not found".to_string(),
            )
        })?;

    // --- Verify the provided code ---
    let totp = totp_from_base32(&secret)?;
    let valid = totp
        .check_current(&body.code)
        .map_err(|e| ApiError::bad_request(format!("Time error: {e}")))?;

    if !valid {
        return Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Invalid authenticator code".to_string(),
        ));
    }

    // --- Issue session ---
    let user = sakka_db::users::find_by_id(&state.pool, user_id)
        .await?
        .ok_or_else(|| {
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                "User not found".to_string(),
            )
        })?;

    let token = generate_token();
    sakka_db::sessions::create(&state.pool, &token, user_id, SESSION_TTL_SECS).await?;

    Ok(Json(AuthResponse {
        token,
        user: UserInfo {
            id:           user.id,
            username:     user.username,
            role:         user.role,
            display_name: user.display_name,
        },
    }))
}

/// `GET /auth/totp/status`
///
/// Returns whether the current user has TOTP enrolled.
pub async fn status(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let enabled = sakka_db::totp::has_totp(&state.pool, auth_user.id).await?;
    Ok(Json(serde_json::json!({ "enabled": enabled })))
}

/// `POST /auth/totp/setup/start`
///
/// Generates a new TOTP secret for the authenticated user and stores it
/// temporarily (pending confirmation). Returns the base32 secret and
/// an otpauth:// URI for authenticator app provisioning.
pub async fn setup_start(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // Generate a 20-byte (160-bit) secret — same size as Google Authenticator expects
    let mut secret_bytes = [0u8; 20];
    rand::rng().fill(&mut secret_bytes);

    // Encode as base32 for storage and display
    let base32 = match Secret::Raw(secret_bytes.to_vec()).to_encoded() {
        Secret::Encoded(s) => s,
        _ => unreachable!(),
    };

    // Load site title for the otpauth URI issuer field
    let issuer = sakka_content::config::SiteConfig::load(&state.project_dir)
        .map(|c| c.title)
        .unwrap_or_else(|_| "Sakka".to_string());

    let totp = TOTP::new(
        Algorithm::SHA1,
        6,
        1,
        30,
        secret_bytes.to_vec(),
        Some(issuer),
        auth_user.username.clone(),
    )
    .map_err(|e| ApiError::bad_request(format!("TOTP setup error: {e}")))?;

    let otpauth_uri = totp.get_url();

    // Store the pending secret (overwrites any previous pending setup)
    {
        let mut map = state.totp_pending.lock().await;
        let now = Instant::now();
        map.retain(|_, (_, ts)| now.duration_since(*ts) < std::time::Duration::from_secs(600));
        if map.len() >= 100 { return Err(ApiError::too_many_requests()); }
        map.insert(auth_user.id, (base32.clone(), now));
    }

    Ok(Json(serde_json::json!({
        "secret":      base32,
        "otpauth_uri": otpauth_uri,
    })))
}

/// `POST /auth/totp/setup/confirm`
///
/// Verifies a TOTP code against the pending secret and, if valid, persists
/// the enrolment to the database.
pub async fn setup_confirm(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<ConfirmRequest>,
) -> Result<StatusCode, ApiError> {
    // --- Retrieve (and remove) pending secret ---
    let secret = {
        let mut map = state.totp_pending.lock().await;
        let cutoff = Instant::now()
            .checked_sub(std::time::Duration::from_secs(600))
            .unwrap_or(Instant::now());
        match map.remove(&auth_user.id) {
            Some((s, ts)) if ts > cutoff => s,
            Some(_) => {
                return Err(ApiError(
                    StatusCode::BAD_REQUEST,
                    "Setup session expired — please start again".to_string(),
                ));
            }
            None => {
                return Err(ApiError(
                    StatusCode::BAD_REQUEST,
                    "No pending TOTP setup found — call /auth/totp/setup/start first".to_string(),
                ));
            }
        }
    };

    // --- Verify code ---
    let totp = totp_from_base32(&secret)?;
    let valid = totp
        .check_current(&body.code)
        .map_err(|e| ApiError::bad_request(format!("Time error: {e}")))?;

    if !valid {
        // Re-insert the secret so the user can retry without restarting setup
        {
            let mut map = state.totp_pending.lock().await;
            map.insert(auth_user.id, (secret, Instant::now()));
        }
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Invalid code — check your authenticator app and try again".to_string(),
        ));
    }

    // --- Persist enrolment ---
    sakka_db::totp::set_secret(&state.pool, auth_user.id, &secret).await?;

    Ok(StatusCode::OK)
}

/// `DELETE /auth/totp`
///
/// Removes TOTP enrolment for the current user.
pub async fn delete_totp(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<StatusCode, ApiError> {
    sakka_db::totp::delete(&state.pool, auth_user.id).await?;

    // Audit log
    let pool = state.pool.clone();
    let uid = auth_user.id;
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid),
            "user.totp.remove",
            Some("totp"), None, None, None,
        )
        .await;
    });

    Ok(StatusCode::OK)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::auth::AuthUser;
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
            media_backends,
            default_backend,
            rate_limiter:      RateLimiter::new(100, Duration::from_secs(60)),
            auth_rate_limiter:  RateLimiter::new(100, Duration::from_secs(60)),
            write_rate_limiter: RateLimiter::new(100, Duration::from_secs(60)),
            package_cache:     Arc::new(crate::api::packages::PackageCache::new()),
            session_cache:     Arc::new(crate::serve::SessionCache::new()),
            pool,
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
        })
    }

    fn make_auth_user(id: i64) -> AuthUser {
        AuthUser { id, username: "testuser".to_string(), role: "admin".to_string() }
    }

    async fn create_user(state: &AppState) -> i64 {
        let hash = bcrypt::hash("password12345", bcrypt::DEFAULT_COST).unwrap();
        sakka_db::users::create(&state.pool, "testuser", &hash, sakka_db::users::Role::Admin)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn test_verify_invalid_mfa_token() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = verify(
            State(state),
            Json(VerifyRequest {
                mfa_token: "nonexistent".to_string(),
                code:      "000000".to_string(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_verify_expired_mfa_token() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // Insert a token that was created more than 5 minutes ago
        let past = Instant::now()
            .checked_sub(Duration::from_secs(400))
            .unwrap_or(Instant::now());
        state.mfa_pending.lock().await.insert("expired_token".to_string(), (42, past));

        let err = verify(
            State(state),
            Json(VerifyRequest {
                mfa_token: "expired_token".to_string(),
                code:      "000000".to_string(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_status_no_totp() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state).await;

        let resp = status(State(state), Extension(make_auth_user(uid)))
            .await
            .unwrap();
        assert_eq!(resp.0["enabled"], serde_json::json!(false));
    }

    #[tokio::test]
    async fn test_status_with_totp() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state).await;
        sakka_db::totp::set_secret(&state.pool, uid, "JBSWY3DPEHPK3PXP")
            .await
            .unwrap();

        let resp = status(State(state), Extension(make_auth_user(uid)))
            .await
            .unwrap();
        assert_eq!(resp.0["enabled"], serde_json::json!(true));
    }

    #[tokio::test]
    async fn test_setup_start_stores_pending() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state).await;

        let resp = setup_start(State(state.clone()), Extension(make_auth_user(uid)))
            .await
            .unwrap();
        assert!(resp.0["secret"].as_str().is_some());
        assert!(resp.0["otpauth_uri"].as_str().unwrap().starts_with("otpauth://"));

        // Pending secret must be stored
        assert!(state.totp_pending.lock().await.contains_key(&uid));
    }

    #[tokio::test]
    async fn test_setup_confirm_no_pending() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state).await;

        let err = setup_confirm(
            State(state),
            Extension(make_auth_user(uid)),
            Json(ConfirmRequest { code: "000000".to_string() }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_delete_totp_removes_enrolment() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state).await;
        sakka_db::totp::set_secret(&state.pool, uid, "JBSWY3DPEHPK3PXP")
            .await
            .unwrap();

        let status_code = delete_totp(State(state.clone()), Extension(make_auth_user(uid)))
            .await
            .unwrap();
        assert_eq!(status_code, StatusCode::OK);
        assert!(!sakka_db::totp::has_totp(&state.pool, uid).await.unwrap());
    }
}
