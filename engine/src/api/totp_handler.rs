use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use axum::extract::State;
use axum::http::StatusCode;
use axum::Extension;
use axum::Json;
use rand::RngExt;
use serde::Deserialize;
use totp_rs::{Algorithm, Secret, TOTP};

use crate::serve::AppState;
use sakka_auth::{classify_ip, mac::MacDecision};

/// Tracks recently used TOTP codes to prevent replay within the ~90s
/// validity window.  Key = (user_id, code), value = time of first use.
/// Entries older than 90 seconds are pruned on every check.
static USED_CODES: LazyLock<tokio::sync::Mutex<HashMap<(i64, String), Instant>>> =
    LazyLock::new(|| tokio::sync::Mutex::new(HashMap::new()));

use axum::http::{header, HeaderValue};
use axum::response::IntoResponse;
use super::auth::{generate_token, SESSION_TTL_SECS, build_auth_response, session_cookie};
use super::{ApiError, ClientIp, auth::AuthUser};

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

/// Constant-time TOTP code verification.
///
/// Replaces `totp.check_current()` which uses non-constant-time `==`.
/// Generates codes for the current period and +-1 (skew=1) and compares
/// each with `subtle::ConstantTimeEq` to prevent timing side-channels.
fn ct_check_totp(totp: &TOTP, code: &str) -> Result<bool, ApiError> {
    use subtle::ConstantTimeEq;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| ApiError::bad_request(format!("Time error: {e}")))?
        .as_secs();

    let step = totp.step;
    let current = now / step;
    let code_bytes = code.as_bytes();

    // Check current period and +-1 for clock skew (matches totp-rs skew=1).
    // Bitwise OR ensures all three comparisons always execute (no short-circuit).
    let mut valid = 0u8;
    for period in [current.saturating_sub(1), current, current + 1] {
        let expected = totp.generate(period * step);
        if expected.len() == code.len() {
            valid |= expected.as_bytes().ct_eq(code_bytes).unwrap_u8();
        }
    }
    Ok(valid != 0)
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
    Extension(ClientIp(ip)): Extension<ClientIp>,
    Json(body): Json<VerifyRequest>,
) -> Result<axum::response::Response, ApiError> {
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

    // --- Verify the provided code (constant-time) ---
    let totp = totp_from_base32(&secret)?;
    let valid = ct_check_totp(&totp, &body.code)?;

    if !valid {
        return Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Invalid authenticator code".to_string(),
        ));
    }

    // --- Replay protection: reject codes already used in this window ---
    {
        let mut used = USED_CODES.lock().await;
        let cutoff = Instant::now()
            .checked_sub(std::time::Duration::from_secs(90))
            .unwrap_or(Instant::now());
        used.retain(|_, ts| *ts > cutoff);
        let key = (user_id, body.code.clone());
        if used.contains_key(&key) {
            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "TOTP code already used".to_string(),
            ));
        }
        used.insert(key, Instant::now());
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

    // --- MAC zone check (re-evaluate in case policy changed since login) ---
    let mac_config = sakka_db::mac::load_config(&state.pool).await.unwrap_or_default();
    let zone = classify_ip(ip.as_deref().unwrap_or("0.0.0.0"));
    if let MacDecision::Deny = mac_config.evaluate(user.id, &user.role, zone) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            format!("login from {zone} is not allowed for this account"),
        ));
    }

    let token = generate_token();
    sakka_db::sessions::create(&state.pool, &token, user_id, SESSION_TTL_SECS).await?;

    let cookie = session_cookie(&token, state.is_https);
    Ok((
        [(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap())],
        Json(build_auth_response(token, &user)),
    ).into_response())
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
        map.insert(auth_user.id, (zeroize::Zeroizing::new(base32.clone()), now));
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

    // --- Verify code (constant-time) ---
    let totp = totp_from_base32(&secret)?;
    let valid = ct_check_totp(&totp, &body.code)?;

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
/// Removes TOTP enrolment for the current user.  Requires the current
/// password to prevent MFA downgrade attacks (e.g. via session theft).
#[derive(Deserialize)]
pub struct DeleteTotpRequest {
    password: String,
}

pub async fn delete_totp(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<DeleteTotpRequest>,
) -> Result<StatusCode, ApiError> {
    // Verify current password before allowing MFA removal
    let user = sakka_db::users::find_by_id(&state.pool, auth_user.id)
        .await?
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "user not found".into()))?;
    let password_hash = user.password_hash.clone();
    let pw = body.password.clone();
    let valid = tokio::task::spawn_blocking(move || {
        super::auth::verify_password(&pw, &password_hash)
    })
    .await
    .unwrap_or(false);
    if !valid {
        return Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "invalid password".into(),
        ));
    }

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

    async fn create_user(state: &AppState) -> i64 {
        let hash = crate::api::auth_core::hash_password("password12345").unwrap();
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
            Extension(crate::api::ClientIp(None)),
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
            Extension(crate::api::ClientIp(None)),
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

        let status_code = delete_totp(
            State(state.clone()),
            Extension(make_auth_user(uid)),
            Json(DeleteTotpRequest { password: "password12345".to_string() }),
        )
        .await
        .unwrap();
        assert_eq!(status_code, StatusCode::OK);
        assert!(!sakka_db::totp::has_totp(&state.pool, uid).await.unwrap());
    }

    #[tokio::test]
    async fn test_delete_totp_rejects_wrong_password() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state).await;
        sakka_db::totp::set_secret(&state.pool, uid, "JBSWY3DPEHPK3PXP")
            .await
            .unwrap();

        let err = delete_totp(
            State(state.clone()),
            Extension(make_auth_user(uid)),
            Json(DeleteTotpRequest { password: "wrong-password".to_string() }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::UNAUTHORIZED);
        // TOTP must still be enrolled after a failed delete attempt
        assert!(sakka_db::totp::has_totp(&state.pool, uid).await.unwrap());
    }
}
