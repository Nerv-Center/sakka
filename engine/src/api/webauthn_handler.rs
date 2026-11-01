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
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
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
    headers: HeaderMap,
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
        .ok_or_else(|| {
            ApiError::bad_request("Passkey setup expired or was already used. Start again.")
        })?;

    if is_expired(created) {
        return Err(ApiError::bad_request(
            "Passkey setup timed out after 5 minutes. Start again.",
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
    let presenting_hash = super::presented_credential_hash(&headers, state.is_https)
        .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "invalid or missing token".into()))?;
    let row_id = insert_verified_passkey(
        &state,
        &auth_user,
        &presenting_hash,
        &json,
        &name,
        &cred_id_hex,
    )
    .await?;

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

async fn insert_verified_passkey(
    state: &AppState,
    auth_user: &AuthUser,
    presenting_hash: &str,
    credential_json: &str,
    name: &str,
    cred_id_hex: &str,
) -> Result<i64, ApiError> {
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("passkey-enrollment", &auth_user.username).await;
    sakka_db::passkeys::insert_if_credential_active(
        &state.pool,
        auth_user.id,
        presenting_hash,
        credential_json,
        name,
        cred_id_hex,
    )
    .await?
    .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "credential revoked".into()))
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
        .ok_or_else(|| {
            ApiError::bad_request("Passkey sign-in expired or was already used. Start again.")
        })?;

    if is_expired(created) {
        return Err(ApiError::bad_request(
            "Passkey sign-in expired or was already used. Start again.",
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
    let credential_id_hex = sakka_db::passkeys::cred_id_to_hex(cred_id_bytes);
    if let Ok(Some(row_id)) =
        sakka_db::passkeys::find_row_id_by_cred_id(&state.pool, user.id, cred_id_bytes).await
    {
        let _ = sakka_db::passkeys::update_last_used(&state.pool, row_id, user.id).await;
    }

    finish_verified_passkey_login(&state, &user, &credential_id_hex, ip.as_deref()).await
}

/// Apply sign-in policy and issue a session only after WebAuthn verification.
/// Kept separate from the credential ceremony so policy/session behavior can
/// be exercised with real database state without manufacturing credentials.
async fn finish_verified_passkey_login(
    state: &AppState,
    user: &sakka_db::users::UserRow,
    credential_id_hex: &str,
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
        // Recheck both the rule and the used passkey before creating a challenge.
        MacDecision::Allow(MfaRequirement::Required) => {}
        _ => {} // Allow without MFA requirement, or MFA exempt
    }

    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("passkey-session", &user.username).await;
    let token = crate::api::auth::generate_token();
    let admission = sakka_db::sessions::create_if_passkey_current(
        &state.pool,
        &token,
        user.id,
        &user.password_hash,
        &user.role,
        credential_id_hex,
        zone,
        crate::api::auth::SESSION_TTL_SECS,
    )
    .await?;
    match admission {
        sakka_db::sessions::PasskeySessionOutcome::Created => {}
        sakka_db::sessions::PasskeySessionOutcome::CredentialsChanged
        | sakka_db::sessions::PasskeySessionOutcome::PasskeyRemoved => {
            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "passkey no longer current".into(),
            ));
        }
        sakka_db::sessions::PasskeySessionOutcome::ZoneDenied => {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                format!("login from {zone} is not allowed for this account"),
            ));
        }
        sakka_db::sessions::PasskeySessionOutcome::MfaRequired => {
            let has_totp = sakka_db::totp::has_totp(&state.pool, user.id)
                .await
                .unwrap_or(false);
            if has_totp {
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
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "MFA is required for this network zone but not enrolled. Set up MFA via localhost first.".into(),
            ));
        }
    }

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
    headers: HeaderMap,
) -> Result<Json<DeletedId>, ApiError> {
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("passkey-delete", &auth_user.username).await;
    let presenting_hash = super::presented_credential_hash(&headers, state.is_https)
        .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "credential revoked".into()))?;
    let deleted = sakka_db::passkeys::delete_if_credential_active(
        &state.pool,
        id,
        auth_user.id,
        &presenting_hash,
    )
    .await?
    .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "credential revoked".into()))?;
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

#[cfg(test)]
mod tests;
