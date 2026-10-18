use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use axum::Extension;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use rand::RngExt;
use serde::{Deserialize, Serialize};
use totp_rs::{Algorithm, Secret, TOTP};

use crate::serve::AppState;
use sakka_auth::{classify_ip, mac::MacDecision};

/// Tracks recently used TOTP codes to prevent replay within the ~90s
/// validity window.  Key = (user_id, code), value = time of first use.
/// Entries older than 90 seconds are pruned on every check.
static USED_CODES: LazyLock<tokio::sync::Mutex<HashMap<(i64, String), Instant>>> =
    LazyLock::new(|| tokio::sync::Mutex::new(HashMap::new()));

use super::auth::{SESSION_TTL_SECS, build_auth_response, generate_token, session_cookie};
use super::{ApiError, ClientIp, auth::AuthUser};
use axum::http::{HeaderValue, header};
use axum::response::IntoResponse;

// ---------------------------------------------------------------------------
// Request types
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct VerifyRequest {
    mfa_token: String,
    code: String,
}

#[derive(Deserialize)]
pub struct ConfirmRequest {
    code: String,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct TotpStatusResponse {
    pub enabled: bool,
    /// Unix-seconds timestamp TOTP was enrolled at (`user_totp.created_at`).
    /// `None` iff `enabled` is `false`.
    pub enrolled_at: Option<i64>,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct TotpSetupResponse {
    pub secret: String,
    pub otpauth_uri: String,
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
    let challenge = {
        let mut map = state.mfa_pending.lock().await;
        let cutoff = Instant::now()
            .checked_sub(std::time::Duration::from_secs(300))
            .unwrap_or(Instant::now());
        match map.remove(&body.mfa_token) {
            Some(challenge) if challenge.created_at > cutoff => challenge,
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
    let user_id = challenge.user_id;

    let user = sakka_db::users::find_by_id(&state.pool, user_id)
        .await?
        .filter(|user| user.password_hash == challenge.credential_hash.as_str())
        .ok_or_else(|| {
            ApiError(
                StatusCode::UNAUTHORIZED,
                "Credentials changed; sign in again.".into(),
            )
        })?;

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

    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("mfa", &user.username).await;

    // --- MAC zone check (re-evaluate in case policy changed since login) ---
    let mac_config = sakka_db::mac::load_config(&state.pool)
        .await
        .unwrap_or_default();
    let zone = classify_ip(ip.as_deref().unwrap_or("0.0.0.0"));
    if let MacDecision::Deny = mac_config.evaluate(user.id, &user.role, zone) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            format!("login from {zone} is not allowed for this account"),
        ));
    }

    let token = generate_token();
    if !sakka_db::sessions::create_if_credentials_current(
        &state.pool,
        &token,
        user_id,
        &challenge.credential_hash,
        &user.role,
        SESSION_TTL_SECS,
    )
    .await?
    {
        return Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Credentials changed; sign in again.".into(),
        ));
    }

    let cookie = session_cookie(&token, state.is_https);
    Ok((
        [(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap())],
        Json(build_auth_response(token, &user)),
    )
        .into_response())
}

/// `GET /auth/totp/status`
///
/// Returns whether the current user has TOTP enrolled, and (when enrolled)
/// the timestamp it was configured at.
pub async fn status(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<TotpStatusResponse>, ApiError> {
    let enrolled_at = sakka_db::totp::enrolled_at(&state.pool, auth_user.id).await?;
    Ok(Json(TotpStatusResponse {
        enabled: enrolled_at.is_some(),
        enrolled_at,
    }))
}

/// `POST /auth/totp/setup/start`
///
/// Generates a new TOTP secret for the authenticated user and stores it
/// temporarily (pending confirmation). Returns the base32 secret and
/// an otpauth:// URI for authenticator app provisioning.
pub async fn setup_start(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<TotpSetupResponse>, ApiError> {
    if sakka_db::totp::has_totp(&state.pool, auth_user.id).await? {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "an authenticator is already enrolled".into(),
        ));
    }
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
        if map.len() >= 100 {
            return Err(ApiError::too_many_requests());
        }
        map.insert(auth_user.id, (zeroize::Zeroizing::new(base32.clone()), now));
    }

    Ok(Json(TotpSetupResponse {
        secret: base32,
        otpauth_uri,
    }))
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
    if !sakka_db::totp::enroll_secret(&state.pool, auth_user.id, &secret).await? {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "an authenticator is already enrolled".into(),
        ));
    }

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
    let valid =
        tokio::task::spawn_blocking(move || super::auth::verify_password(&pw, &password_hash))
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
            &pool,
            Some(uid),
            "user.totp.remove",
            Some("totp"),
            None,
            None,
            None,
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
    use std::time::Duration;
    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    fn make_auth_user(id: i64) -> AuthUser {
        AuthUser {
            id,
            username: "testuser".to_string(),
            role: "admin".to_string(),
        }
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
                code: "000000".to_string(),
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
        state.mfa_pending.lock().await.insert(
            "expired_token".to_string(),
            crate::serve::MfaChallenge {
                user_id: 42,
                credential_hash: zeroize::Zeroizing::new("expired".into()),
                created_at: past,
            },
        );

        let err = verify(
            State(state),
            Extension(crate::api::ClientIp(None)),
            Json(VerifyRequest {
                mfa_token: "expired_token".to_string(),
                code: "000000".to_string(),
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
        assert!(!resp.0.enabled);
        assert_eq!(
            resp.0.enrolled_at, None,
            "disabled must not report a timestamp"
        );
    }

    #[tokio::test]
    async fn test_status_with_totp() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state).await;
        let before = chrono::Utc::now().timestamp();
        sakka_db::totp::set_secret(&state.pool, uid, "JBSWY3DPEHPK3PXP")
            .await
            .unwrap();
        let after = chrono::Utc::now().timestamp();

        let resp = status(State(state), Extension(make_auth_user(uid)))
            .await
            .unwrap();
        assert!(resp.0.enabled);
        let ts = resp
            .0
            .enrolled_at
            .expect("enabled user must report an enrolment timestamp");
        assert!(ts >= before && ts <= after);
    }

    #[tokio::test]
    async fn test_setup_start_stores_pending() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state).await;

        let resp = setup_start(State(state.clone()), Extension(make_auth_user(uid)))
            .await
            .unwrap();
        assert!(!resp.0.secret.is_empty());
        assert!(resp.0.otpauth_uri.starts_with("otpauth://"));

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
            Json(ConfirmRequest {
                code: "000000".to_string(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn setup_confirm_enrolls_a_first_authenticator() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state).await;
        let Json(setup) = setup_start(State(state.clone()), Extension(make_auth_user(uid)))
            .await
            .unwrap();
        let code = totp_from_base32(&setup.secret)
            .unwrap()
            .generate_current()
            .unwrap();
        let result = setup_confirm(
            State(state.clone()),
            Extension(make_auth_user(uid)),
            Json(ConfirmRequest { code }),
        )
        .await
        .unwrap();
        assert_eq!(result, StatusCode::OK);
        assert_eq!(
            sakka_db::totp::get_secret(&state.pool, uid)
                .await
                .unwrap()
                .as_deref(),
            Some(setup.secret.as_str())
        );
    }

    #[tokio::test]
    async fn setup_start_cannot_replace_an_enrolled_authenticator() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state).await;
        let original = "JBSWY3DPEHPK3PXP";
        sakka_db::totp::set_secret(&state.pool, uid, original)
            .await
            .unwrap();

        // A stolen session must not suffice to replace an enrolled second
        // factor with a secret controlled by the session holder.
        let result = setup_start(State(state.clone()), Extension(make_auth_user(uid))).await;
        assert!(
            matches!(
                result,
                Err(ApiError(StatusCode::FORBIDDEN | StatusCode::CONFLICT, _))
            ),
            "an enrolled account must reject a fresh setup without reauthentication"
        );
        assert_eq!(
            sakka_db::totp::get_secret(&state.pool, uid)
                .await
                .unwrap()
                .as_deref(),
            Some(original)
        );
    }

    #[tokio::test]
    async fn setup_confirm_cannot_overwrite_an_enrollment_created_after_start() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state).await;
        let Json(setup) = setup_start(State(state.clone()), Extension(make_auth_user(uid)))
            .await
            .unwrap();
        let original = "JBSWY3DPEHPK3PXP";
        sakka_db::totp::set_secret(&state.pool, uid, original)
            .await
            .unwrap();
        let code = totp_from_base32(&setup.secret)
            .unwrap()
            .generate_current()
            .unwrap();

        let result = setup_confirm(
            State(state.clone()),
            Extension(make_auth_user(uid)),
            Json(ConfirmRequest { code }),
        )
        .await;
        assert!(
            matches!(
                result,
                Err(ApiError(StatusCode::FORBIDDEN | StatusCode::CONFLICT, _))
            ),
            "a pending setup must not overwrite an already-enrolled factor"
        );
        assert_eq!(
            sakka_db::totp::get_secret(&state.pool, uid)
                .await
                .unwrap()
                .as_deref(),
            Some(original)
        );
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
            Json(DeleteTotpRequest {
                password: "password12345".to_string(),
            }),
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
            Json(DeleteTotpRequest {
                password: "wrong-password".to_string(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::UNAUTHORIZED);
        // TOTP must still be enrolled after a failed delete attempt
        assert!(sakka_db::totp::has_totp(&state.pool, uid).await.unwrap());
    }
}
