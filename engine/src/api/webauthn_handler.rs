use std::sync::Arc;
use std::time::Instant;

use crate::api::auth::{
    AuthUser, LoginResult, MfaRequiredResponse, build_auth_response, session_cookie,
};
use crate::api::responses::DeletedId;
use crate::serve::AppState;
use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::IntoResponse;
use sakka_auth::{
    classify_ip,
    mac::{MacDecision, MfaRequirement},
};
use serde::{Deserialize, Serialize};

use super::{ApiError, ClientIp};

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// Passkey metadata returned to the client (no credential bytes).
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct PasskeyInfo {
    pub id: i64,
    pub user_id: i64,
    pub name: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

#[derive(Serialize)]
pub struct RegisterStartResponse {
    pub state_id: String,
    pub options: webauthn_rs::prelude::CreationChallengeResponse,
}

/// Schema witness for the wire shape both WebAuthn "start" endpoints share:
/// a ceremony `state_id` plus the browser-facing challenge `options` blob.
/// The handlers keep constructing `RegisterStartResponse`/
/// `AuthenticateStartResponse` (whose `options` is a concrete `webauthn_rs`
/// challenge type, serializing identically to this) — this type exists only
/// so `schemars::schema_for!` has a shape to reflect over, letting the
/// client validate `options` as opaque JSON per the free-form rule, without
/// schemars needing a `JsonSchema` impl for `webauthn_rs`'s types.
#[allow(
    dead_code,
    reason = "schema-generation witness — reflected by schemars::schema_for!, never constructed"
)]
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct StateOptions {
    pub state_id: String,
    pub options: serde_json::Value,
}

#[derive(Deserialize)]
pub struct RegisterFinishPayload {
    pub state_id: String,
    pub name: String,
    pub credential: webauthn_rs::prelude::RegisterPublicKeyCredential,
}

#[derive(Serialize)]
pub struct AuthenticateStartResponse {
    pub state_id: String,
    pub options: webauthn_rs::prelude::RequestChallengeResponse,
}

#[derive(Deserialize)]
pub struct AuthenticateFinishPayload {
    pub state_id: String,
    pub credential: webauthn_rs::prelude::PublicKeyCredential,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn new_state_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Encode a DB user id as a UUID for the WebAuthn user handle.
/// Deterministic and reversible — no extra DB column needed.
fn user_handle(user_id: i64) -> uuid::Uuid {
    uuid::Uuid::from_u128(user_id as u128)
}

/// Recover a DB user id from a WebAuthn user handle UUID.
fn user_id_from_handle(handle: uuid::Uuid) -> i64 {
    handle.as_u128() as i64
}

/// Maximum age for an in-flight challenge state (5 minutes).
const CHALLENGE_TTL_SECS: u64 = 300;
const MAX_PENDING_CEREMONIES: usize = 100;
const MAX_AUTH_CEREMONIES_PER_SOURCE: usize = 8;
const MAX_REG_CEREMONIES_PER_USER: usize = 8;

fn is_expired(created: Instant) -> bool {
    created.elapsed().as_secs() >= CHALLENGE_TTL_SECS
}

// ---------------------------------------------------------------------------
// Registration (protected — caller must be logged in)
// ---------------------------------------------------------------------------

/// `POST /api/auth/passkey/register/start`
///
/// Begins a passkey registration ceremony for the authenticated user.
/// Returns a WebAuthn challenge that the browser passes to
/// `navigator.credentials.create()`.
pub async fn register_start(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<RegisterStartResponse>, ApiError> {
    // Exclude already-registered credentials so the browser won't offer to
    // re-register a key that is already stored.
    let existing = sakka_db::passkeys::load_passkeys(&state.pool, auth_user.id).await?;
    let exclude: Vec<webauthn_rs::prelude::CredentialID> =
        existing.iter().map(|pk| pk.cred_id().clone()).collect();
    let exclude = if exclude.is_empty() {
        None
    } else {
        Some(exclude)
    };

    let user_uuid = user_handle(auth_user.id);
    let display_name = auth_user.username.clone();

    let (options, reg_state) = state
        .webauthn
        .start_passkey_registration(user_uuid, &auth_user.username, &display_name, exclude)
        .map_err(|e| ApiError::from(anyhow::anyhow!("WebAuthn registration start failed: {e}")))?;

    let state_id = new_state_id();
    {
        let mut map = state.webauthn_reg_states.lock().await;
        let now = Instant::now();
        map.retain(|_, state| {
            now.duration_since(state.created_at)
                < std::time::Duration::from_secs(CHALLENGE_TTL_SECS)
        });
        while map
            .values()
            .filter(|state| state.user_id == auth_user.id)
            .count()
            >= MAX_REG_CEREMONIES_PER_USER
        {
            let oldest = map
                .iter()
                .filter(|(_, state)| state.user_id == auth_user.id)
                .min_by_key(|(_, state)| state.created_at)
                .map(|(id, _)| id.clone())
                .expect("the account's passkey registration quota is full");
            map.remove(&oldest);
        }
        while map.len() >= MAX_PENDING_CEREMONIES {
            let oldest = map
                .iter()
                .min_by_key(|(_, state)| state.created_at)
                .map(|(id, _)| id.clone())
                .expect("the passkey registration store is full");
            map.remove(&oldest);
        }
        map.insert(
            state_id.clone(),
            crate::serve::PasskeyRegState {
                reg_state,
                created_at: now,
                user_id: auth_user.id,
            },
        );
    }

    Ok(Json(RegisterStartResponse { state_id, options }))
}

/// `POST /api/auth/passkey/register/finish`
///
/// Completes the registration ceremony. The browser sends back the new
/// credential; we verify it and store it in the database.
pub async fn register_finish(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<RegisterFinishPayload>,
) -> Result<Json<PasskeyInfo>, ApiError> {
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::bad_request("passkey name must not be empty"));
    }
    if name.len() > 64 {
        return Err(ApiError::bad_request(
            "passkey name must be at most 64 characters",
        ));
    }

    let crate::serve::PasskeyRegState {
        reg_state,
        created_at: created,
        ..
    } = state
        .webauthn_reg_states
        .lock()
        .await
        .remove(&body.state_id)
        .ok_or_else(|| ApiError::bad_request("registration state not found or already used"))?;

    if is_expired(created) {
        return Err(ApiError::bad_request(
            "registration challenge expired (5-minute limit)",
        ));
    }

    let passkey = state
        .webauthn
        .finish_passkey_registration(&body.credential, &reg_state)
        .map_err(|e| {
            ApiError::from(anyhow::anyhow!(
                "WebAuthn registration verification failed: {e}"
            ))
        })?;

    let json = serde_json::to_string(&passkey)
        .map_err(|e| anyhow::anyhow!("failed to serialize passkey: {e}"))?;

    let cred_id_hex = sakka_db::passkeys::cred_id_to_hex(passkey.cred_id().as_ref());

    let now = chrono::Utc::now().timestamp();
    let row_id =
        sakka_db::passkeys::insert(&state.pool, auth_user.id, &json, &name, &cred_id_hex).await?;

    // Fire-and-forget audit event
    let pool = state.pool.clone();
    let uid = auth_user.id;
    let name_audit = name.clone();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool,
            Some(uid),
            sakka_db::audit::actions::PASSKEY_ADD,
            Some("passkey"),
            Some(&name_audit),
            None,
            None,
        )
        .await;
    });

    Ok(Json(PasskeyInfo {
        id: row_id,
        user_id: auth_user.id,
        name,
        created_at: now,
        last_used_at: None,
    }))
}

// ---------------------------------------------------------------------------
// Authentication (public — no session required)
// ---------------------------------------------------------------------------

/// `POST /api/auth/passkey/authenticate/start`
///
/// Begins a discoverable-credential authentication ceremony.
/// No username is required — the browser will offer all matching passkeys.
pub async fn authenticate_start(
    State(state): State<Arc<AppState>>,
    Extension(ClientIp(source_ip)): Extension<ClientIp>,
) -> Result<Json<AuthenticateStartResponse>, ApiError> {
    let (options, auth_state) =
        state
            .webauthn
            .start_discoverable_authentication()
            .map_err(|e| {
                ApiError::from(anyhow::anyhow!("WebAuthn authentication start failed: {e}"))
            })?;

    let state_id = new_state_id();
    {
        let mut map = state.webauthn_auth_states.lock().await;
        let now = Instant::now();
        map.retain(|_, state| {
            now.duration_since(state.created_at) < std::time::Duration::from_secs(300)
        });
        while map
            .values()
            .filter(|state| state.source_ip == source_ip)
            .count()
            >= MAX_AUTH_CEREMONIES_PER_SOURCE
        {
            let oldest = map
                .iter()
                .filter(|(_, state)| state.source_ip == source_ip)
                .min_by_key(|(_, state)| state.created_at)
                .map(|(id, _)| id.clone())
                .expect("the source's passkey authentication quota is full");
            map.remove(&oldest);
        }
        if map.len() >= MAX_PENDING_CEREMONIES {
            let oldest = map
                .iter()
                .min_by_key(|(_, state)| state.created_at)
                .map(|(id, _)| id.clone())
                .expect("the passkey authentication store is full");
            map.remove(&oldest);
        }
        map.insert(
            state_id.clone(),
            crate::serve::PasskeyAuthState {
                auth_state,
                created_at: now,
                source_ip,
            },
        );
    }

    Ok(Json(AuthenticateStartResponse { state_id, options }))
}

/// `POST /api/auth/passkey/authenticate/finish`
///
/// Completes the authentication ceremony.
/// Returns an `AuthResponse` with a session token — same shape as
/// `POST /auth/login` — so the frontend can reuse the same token handler.
pub async fn authenticate_finish(
    State(state): State<Arc<AppState>>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    Json(body): Json<AuthenticateFinishPayload>,
) -> Result<axum::response::Response, ApiError> {
    let crate::serve::PasskeyAuthState {
        auth_state,
        created_at: created,
        ..
    } = state
        .webauthn_auth_states
        .lock()
        .await
        .remove(&body.state_id)
        .ok_or_else(|| ApiError::bad_request("authentication state not found or already used"))?;

    if is_expired(created) {
        return Err(ApiError::bad_request(
            "authentication challenge expired (5-minute limit)",
        ));
    }

    // Discover which user this credential belongs to via the user handle
    // embedded in the credential response.
    let (user_uuid, _) = state
        .webauthn
        .identify_discoverable_authentication(&body.credential)
        .map_err(|e| ApiError::from(anyhow::anyhow!("WebAuthn identify failed: {e}")))?;

    let user_id = user_id_from_handle(user_uuid);

    let user = sakka_db::users::find_by_id(&state.pool, user_id)
        .await?
        .ok_or_else(|| {
            ApiError(
                StatusCode::UNAUTHORIZED,
                "passkey user not found".to_string(),
            )
        })?;

    // Load the user's passkeys and verify the assertion.
    let discoverable = sakka_db::passkeys::load_discoverable(&state.pool, user.id).await?;

    let auth_result = state
        .webauthn
        .finish_discoverable_authentication(&body.credential, auth_state, &discoverable)
        .map_err(|_| {
            ApiError(
                StatusCode::UNAUTHORIZED,
                "passkey authentication failed".to_string(),
            )
        })?;

    // Record last_used_at for the credential that was used.
    let cred_id_bytes = auth_result.cred_id().as_ref();
    if let Ok(Some(row_id)) =
        sakka_db::passkeys::find_row_id_by_cred_id(&state.pool, user.id, cred_id_bytes).await
    {
        let _ = sakka_db::passkeys::update_last_used(&state.pool, row_id, user.id).await;
    }

    finish_verified_passkey_login(&state, &user, ip.as_deref()).await
}

/// Apply sign-in policy and issue a session only after WebAuthn verification.
/// Kept separate from the credential ceremony so policy/session behavior can
/// be exercised with real database state without manufacturing credentials.
async fn finish_verified_passkey_login(
    state: &AppState,
    user: &sakka_db::users::UserRow,
    ip: Option<&str>,
) -> Result<axum::response::Response, ApiError> {
    // --- MAC zone check ---
    let mac_config = sakka_db::mac::load_config(&state.pool).await?;
    let zone = classify_ip(ip.unwrap_or("0.0.0.0"));
    // Passkeys share the same non-local admin MFA floor as password and OIDC.
    // In particular, a per-user Exempt override cannot bypass the floor.
    let decision = super::auth::enforce_admin_wan_mfa(
        mac_config.evaluate(user.id, &user.role, zone),
        &user.role,
        zone,
    );
    match decision {
        MacDecision::Deny => {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                format!("login from {zone} is not allowed for this account"),
            ));
        }
        MacDecision::Allow(MfaRequirement::Required) => {
            let has_totp = sakka_db::totp::has_totp(&state.pool, user.id)
                .await
                .unwrap_or(false);
            if has_totp {
                // TOTP enrolled and MFA required — issue an MFA pending token
                // instead of a full session (same flow as password login).
                let mfa_token = crate::api::auth::issue_mfa_challenge(
                    &state,
                    user.id,
                    user.password_hash.clone(),
                )
                .await;
                return Ok(Json(LoginResult::MfaRequired(MfaRequiredResponse {
                    needs_totp: true,
                    mfa_token,
                }))
                .into_response());
            }
            // No TOTP enrolled but MFA required — block login.
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "MFA is required for this network zone but not enrolled. Set up MFA via localhost first.".into(),
            ));
        }
        _ => {} // Allow without MFA requirement, or MFA exempt
    }

    // Issue a session token — identical flow to password login.
    let token = crate::api::auth::generate_token();
    sakka_db::sessions::create(
        &state.pool,
        &token,
        user.id,
        crate::api::auth::SESSION_TTL_SECS,
    )
    .await?;

    let cookie = session_cookie(&token, state.is_https);
    Ok((
        [(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap())],
        Json(LoginResult::Success(build_auth_response(token, user))),
    )
        .into_response())
}

// ---------------------------------------------------------------------------
// Passkey management (protected)
// ---------------------------------------------------------------------------

/// `GET /api/auth/passkeys`
///
/// Lists the current user's registered passkeys (metadata only — no keys).
pub async fn list_passkeys(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<Vec<PasskeyInfo>>, ApiError> {
    let rows = sakka_db::passkeys::list_for_user(&state.pool, auth_user.id).await?;
    Ok(Json(
        rows.into_iter()
            .map(|r| PasskeyInfo {
                id: r.id,
                user_id: r.user_id,
                name: r.name,
                created_at: r.created_at,
                last_used_at: r.last_used_at,
            })
            .collect(),
    ))
}

/// `DELETE /api/auth/passkeys/:id`
///
/// Deletes one of the current user's passkeys.
/// Returns 404 if the passkey doesn't exist or belongs to a different user.
pub async fn delete_passkey(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<DeletedId>, ApiError> {
    let deleted = sakka_db::passkeys::delete(&state.pool, id, auth_user.id).await?;
    if !deleted {
        return Err(ApiError::not_found("passkey not found"));
    }

    // Fire-and-forget audit event
    let pool = state.pool.clone();
    let uid = auth_user.id;
    let id_str = id.to_string();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool,
            Some(uid),
            sakka_db::audit::actions::PASSKEY_DELETE,
            Some("passkey"),
            Some(&id_str),
            None,
            None,
        )
        .await;
    });

    Ok(Json(DeletedId { deleted: id }))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tempfile::TempDir;
    use tower::ServiceExt;

    async fn make_state(tmp: &std::path::Path) -> Arc<crate::serve::AppState> {
        let pool = sakka_db::test_support::pool().await;
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    fn make_auth_user(id: i64, username: &str) -> AuthUser {
        AuthUser {
            id,
            username: username.to_string(),
            role: "admin".to_string(),
        }
    }

    /// Minimal base64url-decodable dummy bytes. These satisfy the
    /// `Base64UrlSafeData` deserializer without being a real credential.
    fn dummy_register_cred() -> webauthn_rs::prelude::RegisterPublicKeyCredential {
        serde_json::from_str(
            r#"{
            "id": "AAAA",
            "rawId": "AAAA",
            "type": "public-key",
            "response": {
                "attestationObject": "AAAA",
                "clientDataJSON": "AAAA"
            }
        }"#,
        )
        .expect("dummy RegisterPublicKeyCredential should parse")
    }

    fn dummy_auth_cred() -> webauthn_rs::prelude::PublicKeyCredential {
        serde_json::from_str(
            r#"{
            "id": "AAAA",
            "rawId": "AAAA",
            "type": "public-key",
            "response": {
                "authenticatorData": "AAAA",
                "clientDataJSON": "AAAA",
                "signature": "AAAA"
            }
        }"#,
        )
        .expect("dummy PublicKeyCredential should parse")
    }

    // The credential has already been verified at this boundary. These tests
    // exercise the real policy lookup and session issuance, not WebAuthn crypto.
    async fn policy_user(
        state: &AppState,
        role: sakka_db::users::Role,
    ) -> sakka_db::users::UserRow {
        let id = sakka_db::users::create(&state.pool, "policy-user", "unused-test-hash", role)
            .await
            .unwrap();
        sakka_db::users::find_by_id(&state.pool, id)
            .await
            .unwrap()
            .unwrap()
    }

    #[tokio::test]
    async fn passkey_admin_nonlocal_mfa_floor_blocks_unenrolled_accounts() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let user = policy_user(&state, sakka_db::users::Role::Admin).await;
        for mfa in [MfaRequirement::Optional, MfaRequirement::Exempt] {
            let mut config = sakka_auth::mac::MacConfig::default();
            let mut zones = sakka_auth::mac::ZonePolicies::default();
            zones.lan.mfa = mfa;
            zones.wan.mfa = mfa;
            config.users.insert(user.id, zones);
            sakka_db::mac::save_config(&state.pool, &config)
                .await
                .unwrap();
            for ip in ["10.0.0.20", "203.0.113.20"] {
                let result = finish_verified_passkey_login(&state, &user, Some(ip)).await;
                assert!(
                    matches!(result, Err(ApiError(axum::http::StatusCode::FORBIDDEN, _))),
                    "admin with {mfa:?} at {ip} must not receive a session without MFA enrollment"
                );
            }
        }
    }

    #[tokio::test]
    async fn passkey_admin_nonlocal_mfa_floor_challenges_enrolled_accounts() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let user = policy_user(&state, sakka_db::users::Role::Admin).await;
        sakka_db::totp::set_secret(&state.pool, user.id, "JBSWY3DPEHPK3PXP")
            .await
            .unwrap();
        let response = finish_verified_passkey_login(&state, &user, Some("203.0.113.20"))
            .await
            .unwrap();
        assert!(response.headers().get(header::SET_COOKIE).is_none());
        let body = axum::body::to_bytes(response.into_body(), 8192)
            .await
            .unwrap();
        let payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(payload["needs_totp"], true);
        assert!(payload["mfa_token"].as_str().is_some());
        assert_eq!(state.mfa_pending.lock().await.len(), 1);
    }

    #[tokio::test]
    async fn passkey_local_admin_and_regular_user_keep_configured_access() {
        for (role, ip) in [
            (sakka_db::users::Role::Admin, "127.0.0.1"),
            (sakka_db::users::Role::User, "203.0.113.20"),
        ] {
            let tmp = TempDir::new().unwrap();
            let state = make_state(tmp.path()).await;
            let user = policy_user(&state, role).await;
            let response = finish_verified_passkey_login(&state, &user, Some(ip))
                .await
                .unwrap();
            assert!(response.headers().get(header::SET_COOKIE).is_some());
        }
    }

    #[tokio::test]
    async fn invalid_mac_policy_cannot_issue_a_passkey_session() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let user = policy_user(&state, sakka_db::users::Role::User).await;
        sakka_db::settings::set(&state.pool, sakka_db::settings::MAC_CONFIG, "{")
            .await
            .unwrap();
        let result = finish_verified_passkey_login(&state, &user, Some("203.0.113.20")).await;
        assert!(matches!(
            result,
            Err(ApiError(axum::http::StatusCode::INTERNAL_SERVER_ERROR, _))
        ));
        let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE user_id = $1")
            .bind(user.id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
        assert_eq!(sessions, 0);
    }

    #[tokio::test]
    async fn passkey_blocked_zone_still_denies_an_enrolled_admin() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let user = policy_user(&state, sakka_db::users::Role::Admin).await;
        sakka_db::totp::set_secret(&state.pool, user.id, "JBSWY3DPEHPK3PXP")
            .await
            .unwrap();
        let mut config = sakka_auth::mac::MacConfig::default();
        let mut zones = sakka_auth::mac::ZonePolicies::default();
        zones.wan.allowed = false;
        config.users.insert(user.id, zones);
        sakka_db::mac::save_config(&state.pool, &config)
            .await
            .unwrap();
        let result = finish_verified_passkey_login(&state, &user, Some("203.0.113.20")).await;
        assert!(matches!(
            result,
            Err(ApiError(axum::http::StatusCode::FORBIDDEN, _))
        ));
        assert!(state.mfa_pending.lock().await.is_empty());
    }

    // --- authenticate_start ---

    #[tokio::test]
    async fn distributed_passkey_starts_cannot_block_a_fresh_browser() {
        let temporary = TempDir::new().unwrap();
        let state = make_state(temporary.path()).await;
        let app = crate::api::router(state.clone());

        for source in 1..=25 {
            for _ in 0..4 {
                let source_app = app
                    .clone()
                    .layer(Extension(crate::api::ClientIp(Some(format!(
                        "203.0.113.{source}"
                    )))));
                let request = Request::builder()
                    .method("POST")
                    .uri("/auth/passkey/authenticate/start")
                    .body(Body::empty())
                    .unwrap();
                let response = source_app.oneshot(request).await.unwrap();
                assert_eq!(response.status(), StatusCode::OK, "source {source}");
            }
        }

        let fresh_app = app
            .clone()
            .layer(Extension(crate::api::ClientIp(Some("198.51.100.9".into()))));
        let request = Request::builder()
            .method("POST")
            .uri("/auth/passkey/authenticate/start")
            .body(Body::empty())
            .unwrap();
        let response = fresh_app.oneshot(request).await.unwrap();
        println!(
            "fresh passkey browser after 100 starts: {}",
            response.status()
        );
        assert_eq!(response.status(), StatusCode::OK);
        assert!(state.webauthn_auth_states.lock().await.len() <= 100);

        for _ in 0..10 {
            let source_app = app
                .clone()
                .layer(Extension(crate::api::ClientIp(Some("192.0.2.55".into()))));
            let request = Request::builder()
                .method("POST")
                .uri("/auth/passkey/authenticate/start")
                .body(Body::empty())
                .unwrap();
            assert_eq!(
                source_app.oneshot(request).await.unwrap().status(),
                StatusCode::OK
            );
        }
        let pending = state.webauthn_auth_states.lock().await;
        assert!(
            pending
                .values()
                .filter(|ceremony| ceremony.source_ip.as_deref() == Some("192.0.2.55"))
                .count()
                <= 8
        );
    }

    #[tokio::test]
    async fn test_authenticate_start_returns_challenge() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let result = authenticate_start(State(state), Extension(crate::api::ClientIp(None))).await;
        assert!(result.is_ok());
        let json = result.unwrap().0;
        assert!(!json.state_id.is_empty());
    }

    #[tokio::test]
    async fn test_authenticate_start_challenge_stored() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let result =
            authenticate_start(State(state.clone()), Extension(crate::api::ClientIp(None)))
                .await
                .unwrap();
        let state_id = result.0.state_id.clone();

        let map = state.webauthn_auth_states.lock().await;
        assert!(map.contains_key(&state_id));
    }

    // --- register_start ---

    #[tokio::test]
    async fn one_account_cannot_exhaust_passkey_registration_states() {
        let temporary = TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let mut application = crate::serve::test_app_state(temporary.path(), pool.clone()).await;
        application.api_token_hash =
            Some(crate::api::auth::hash_password("synthetic-token").unwrap());
        let state = Arc::new(application);
        let app = crate::api::router(state.clone());

        let mut sessions = Vec::new();
        let mut users = Vec::new();
        for name in ["reg-flooder", "reg-victim"] {
            let id = sakka_db::users::create(
                &pool,
                name,
                "unused-password-hash",
                sakka_db::users::Role::User,
            )
            .await
            .unwrap();
            let token = sakka_auth::generate_token();
            sakka_db::sessions::create(&pool, &token, id, 3600)
                .await
                .unwrap();
            users.push(id);
            sessions.push(token);
        }

        for index in 0..100 {
            let request = Request::builder()
                .method("POST")
                .uri("/auth/passkey/register/start")
                .header("cookie", format!("sakka_session={}", sessions[0]))
                .body(Body::empty())
                .unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK, "attacker start {index}");
        }
        let request = Request::builder()
            .method("POST")
            .uri("/auth/passkey/register/start")
            .header("cookie", format!("sakka_session={}", sessions[1]))
            .body(Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        println!(
            "victim registration after 100 attacker starts: {}",
            response.status()
        );
        assert_eq!(response.status(), StatusCode::OK);
        let pending = state.webauthn_reg_states.lock().await;
        assert!(pending.len() <= 100);
        assert!(
            pending
                .values()
                .filter(|ceremony| ceremony.user_id == users[0])
                .count()
                <= 8
        );
        assert_eq!(
            pending
                .values()
                .filter(|ceremony| ceremony.user_id == users[1])
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn test_register_start_returns_challenge() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let result = register_start(State(state), Extension(make_auth_user(1, "alice"))).await;
        assert!(result.is_ok());
        assert!(!result.unwrap().0.state_id.is_empty());
    }

    #[tokio::test]
    async fn test_register_start_challenge_stored() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let result = register_start(State(state.clone()), Extension(make_auth_user(1, "alice")))
            .await
            .unwrap();
        let state_id = result.0.state_id.clone();

        let map = state.webauthn_reg_states.lock().await;
        assert!(map.contains_key(&state_id));
    }

    // --- register_finish validation (fires before credential is touched) ---

    #[tokio::test]
    async fn test_register_finish_empty_name() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = register_finish(
            State(state),
            Extension(make_auth_user(1, "alice")),
            Json(RegisterFinishPayload {
                state_id: "irrelevant".to_string(),
                name: "   ".to_string(),
                credential: dummy_register_cred(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_register_finish_name_too_long() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = register_finish(
            State(state),
            Extension(make_auth_user(1, "alice")),
            Json(RegisterFinishPayload {
                state_id: "irrelevant".to_string(),
                name: "x".repeat(65),
                credential: dummy_register_cred(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_register_finish_invalid_state_id() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = register_finish(
            State(state),
            Extension(make_auth_user(1, "alice")),
            Json(RegisterFinishPayload {
                state_id: "no-such-state".to_string(),
                name: "My Key".to_string(),
                credential: dummy_register_cred(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    // --- authenticate_finish validation ---

    #[tokio::test]
    async fn test_authenticate_finish_invalid_state_id() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = authenticate_finish(
            State(state),
            Extension(crate::api::ClientIp(None)),
            Json(AuthenticateFinishPayload {
                state_id: "no-such-state".to_string(),
                credential: dummy_auth_cred(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    // --- list_passkeys ---

    #[tokio::test]
    async fn test_list_passkeys_empty_for_new_user() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let result = list_passkeys(State(state), Extension(make_auth_user(99, "bob"))).await;
        assert!(result.is_ok());
        assert!(result.unwrap().0.is_empty());
    }

    // --- delete_passkey ---

    #[tokio::test]
    async fn test_delete_nonexistent_passkey() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = delete_passkey(
            State(state),
            Extension(make_auth_user(1, "alice")),
            Path(999_i64),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
    }
}
