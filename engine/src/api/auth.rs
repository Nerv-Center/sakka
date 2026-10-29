use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::IntoResponse;
use serde::Deserialize;

use crate::serve::AppState;
use sakka_auth::{
    classify_ip,
    mac::{MacDecision, MfaRequirement},
};
use sakka_content::config::SiteConfig;

use super::{ApiError, ClientIp};

#[cfg(test)]
pub(crate) mod credential_race_tests;
#[cfg(test)]
mod lifetime_tests;
#[cfg(test)]
mod mfa_capacity_tests;
mod mfa_challenge;
#[cfg(test)]
mod self_registration_tests;
pub(crate) use mfa_challenge::issue_mfa_challenge;

// Re-export portable auth types from auth_core so existing `use
// crate::api::auth::AuthUser` etc. continue to work unchanged.
pub use super::auth_core::{
    AuthResponse, AuthUser, DUMMY_HASH, LoginResult, MfaRequiredResponse, SESSION_TTL_SECS,
    UserInfo, build_auth_response, generate_token, hash_password, sha256_hex, verify_password,
};

// ---------------------------------------------------------------------------
// Session cookie helpers
// ---------------------------------------------------------------------------

pub(crate) const SESSION_COOKIE_NAME: &str = "sakka_session";
const HTTPS_SESSION_COOKIE_NAME: &str = "__Host-sakka_session";
const SETUP_TOKEN_HEADER: &str = "x-sakka-setup-token";

fn session_cookie_name(is_https: bool) -> &'static str {
    if is_https {
        HTTPS_SESSION_COOKIE_NAME
    } else {
        SESSION_COOKIE_NAME
    }
}

/// Build a `Set-Cookie` header value for session authentication.
pub(crate) fn session_cookie(token: &str, is_https: bool) -> String {
    let secure = if is_https { "; Secure" } else { "" };
    format!(
        "{}={}; HttpOnly; SameSite=Strict; Path=/; Max-Age={}{}",
        session_cookie_name(is_https),
        token,
        SESSION_TTL_SECS,
        secure
    )
}

/// Build a `Set-Cookie` header value that clears the session cookie.
fn clear_session_cookie(is_https: bool) -> String {
    let secure = if is_https { "; Secure" } else { "" };
    format!(
        "{}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0{}",
        session_cookie_name(is_https),
        secure
    )
}

/// Extract session token from the `Cookie` header.
pub(crate) fn extract_cookie_token(headers: &HeaderMap, is_https: bool) -> Option<String> {
    let expected_name = session_cookie_name(is_https);
    let mut token = None;
    for header in headers.get_all(header::COOKIE) {
        for pair in header.to_str().ok()?.split(';') {
            let Some((name, value)) = pair.trim().split_once('=') else {
                continue;
            };
            if name == expected_name {
                if token.is_some() {
                    return None;
                }
                token = Some(value.to_string());
            }
        }
    }
    token
}

// ---------------------------------------------------------------------------
// Request types (handler-specific, not portable)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct RegisterRequest {
    pub username: String,
    pub password: String,
    pub invitation_token: Option<String>,
    /// One-time server-generated token required for first-admin setup.
    pub setup_token: Option<String>,
    /// Email for identity-based invitations. Required when the invitation
    /// has `identity_type = "email"`.
    pub email: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct BootstrapQuery {
    pub setup_token: Option<String>,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct BootstrapStatus {
    pub needs_setup: bool,
}

// ---------------------------------------------------------------------------
// Validation (delegates to auth_core, bridges to ApiError)
// ---------------------------------------------------------------------------

fn validate_username(username: &str) -> Result<(), ApiError> {
    super::auth_core::validate_username(username).map_err(ApiError::from_auth)
}

fn validate_password(password: &str) -> Result<(), ApiError> {
    super::auth_core::validate_password(password).map_err(ApiError::from_auth)
}

fn is_loopback_ip(ip: Option<&str>) -> bool {
    ip.and_then(|s| s.parse::<std::net::IpAddr>().ok())
        .map(|addr| addr.is_loopback())
        .unwrap_or(false)
}

async fn setup_token_matches(hash: Option<String>, token: Option<&str>) -> bool {
    let Some(hash) = hash else {
        return false;
    };
    let Some(token) = token.map(str::trim).filter(|t| !t.is_empty()) else {
        return false;
    };
    let token_owned = token.to_string();
    tokio::task::spawn_blocking(move || verify_password(&token_owned, &hash))
        .await
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// MAC enforcement
// ---------------------------------------------------------------------------

/// The admin-WAN MFA floor. An admin authenticating from a non-local zone must
/// complete MFA regardless of the MAC policy: BOTH the default `Optional` AND an
/// explicit `Exempt` are forced to `Required`. This enforces the invariant that
/// an admin can never reach a non-local surface single-factor — an admin cannot
/// weaken their own posture below it, and a mis-set or migrated policy cannot
/// silently permit it. Non-admin roles and local-zone logins keep the policy's
/// requirement unchanged (initial TOTP enrolment happens over localhost, where
/// the floor does not apply). Applied on EVERY interactive login path (password,
/// passkey, OIDC) so none becomes an MFA-free side door.
pub(crate) fn enforce_admin_wan_mfa(
    decision: MacDecision,
    role: &str,
    zone: sakka_auth::NetworkZone,
) -> MacDecision {
    match decision {
        MacDecision::Allow(MfaRequirement::Optional | MfaRequirement::Exempt)
            if role == "admin" && zone != sakka_auth::NetworkZone::Local =>
        {
            MacDecision::Allow(MfaRequirement::Required)
        }
        other => other,
    }
}

/// Enforce MAC policy. Returns the MFA requirement on success, or an
/// ApiError on denial. Call this before creating a session.
async fn enforce_mac(
    pool: &sakka_db::Pool,
    user_id: i64,
    role: &str,
    ip: Option<&str>,
) -> Result<MfaRequirement, ApiError> {
    let config = sakka_db::mac::load_config(pool).await?;
    let zone = classify_ip(ip.unwrap_or("0.0.0.0"));
    // Non-enrolled admins on a non-local zone are hard-blocked downstream (the
    // Required requirement demands an enrolled TOTP); initial setup happens via
    // localhost where MFA is Exempt by default.
    match enforce_admin_wan_mfa(config.evaluate(user_id, role, zone), role, zone) {
        MacDecision::Allow(mfa) => Ok(mfa),
        MacDecision::Deny => Err(ApiError(
            StatusCode::FORBIDDEN,
            format!("login from {zone} is not allowed for this account"),
        )),
    }
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// `POST /auth/login`
///
/// Accepts username + password. Returns a session token on success.
/// Always returns 401 on any credential failure — no differentiation between
/// "user not found" and "wrong password" to prevent user enumeration.
pub async fn login(
    State(state): State<Arc<AppState>>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    Json(body): Json<LoginRequest>,
) -> Result<axum::response::Response, ApiError> {
    // Registration caps usernames at 64 bytes. Reject impossible identities
    // before a failed login can retain them in the backoff map or audit log.
    validate_username(&body.username)?;

    // Delay failed responses, never a correct login. Otherwise anyone who
    // knows a username can slow that account's sign-in with wrong passwords.
    let failure_delay = state.login_backoff.delay_for(&body.username);

    let user_opt = sakka_db::users::find_by_username(&state.pool, &body.username).await?;

    let (user, hash) = match user_opt {
        Some(u) => {
            let h = u.password_hash.clone();
            (Some(u), h)
        }
        // Use the pre-computed dummy hash so the password verifier runs the
        // full cost regardless — prevents user enumeration via timing.
        None => (None, DUMMY_HASH.clone()),
    };

    // Password verification is CPU-bound (~100ms argon2id).
    // spawn_blocking offloads it to tokio's blocking thread pool.
    let password = zeroize::Zeroizing::new(body.password.clone());
    let hash_c = hash.clone();
    let password_ok = tokio::task::spawn_blocking({
        let pw = password.clone();
        move || verify_password(&pw, &hash_c)
    })
    .await
    .unwrap_or(false);

    let user = match (user, password_ok) {
        (Some(u), true) => u,
        _ => {
            state.login_backoff.record_failure(&body.username);
            if !failure_delay.is_zero() {
                tokio::time::sleep(failure_delay).await;
            }

            // Fire-and-forget audit event: failed login (user_id unknown)
            let pool = state.pool.clone();
            let ip_clone = ip.clone();
            let username = body.username.clone();
            tokio::spawn(async move {
                let _ = sakka_db::audit::log(
                    &pool,
                    None,
                    sakka_db::audit::actions::USER_LOGIN_FAIL,
                    Some("auth"),
                    Some(&username),
                    None,
                    ip_clone.as_deref(),
                )
                .await;
            });

            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "invalid username or password".to_string(),
            ));
        }
    };

    #[cfg(test)]
    credential_race_tests::pause("login", &user.username).await;

    state.login_backoff.record_success(&body.username);

    // --- MAC enforcement ---
    let mfa_req = enforce_mac(&state.pool, user.id, &user.role, ip.as_deref()).await?;

    // --- TOTP / MFA check ---
    // The MAC policy may require MFA, exempt it, or leave it optional.
    let has_totp = sakka_db::totp::has_totp(&state.pool, user.id).await?;

    match mfa_req {
        MfaRequirement::Required if !has_totp => {
            // Hard block — MFA is required but not enrolled. Initial setup
            // must happen via localhost (where MFA is typically Exempt/Optional).
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "MFA is required for this network zone but not enrolled. Set up MFA via localhost first.".into(),
            ));
        }
        MfaRequirement::Exempt => {
            // Skip MFA even if enrolled — trusted zone.
            // Fall through to session creation below.
        }
        _ if has_totp => {
            // MFA enrolled and not exempt — require TOTP verification.
            let mfa_token = issue_mfa_challenge(&state, user.id, user.password_hash.clone()).await;
            return Ok((
                StatusCode::ACCEPTED,
                Json(LoginResult::MfaRequired(MfaRequiredResponse {
                    needs_totp: true,
                    mfa_token,
                })),
            )
                .into_response());
        }
        _ => {
            // No MFA enrolled, not required — proceed to session creation.
        }
    }

    let token = generate_token();
    if !sakka_db::sessions::create_if_credentials_current(
        &state.pool,
        &token,
        user.id,
        &user.password_hash,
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

    // Fire-and-forget audit event: successful login
    let pool = state.pool.clone();
    let uid = user.id;
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool,
            Some(uid),
            sakka_db::audit::actions::USER_LOGIN,
            None,
            None,
            None,
            ip.as_deref(),
        )
        .await;
    });

    let cookie = session_cookie(&token, state.is_https);
    Ok((
        [(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap())],
        Json(LoginResult::Success(build_auth_response(token, &user))),
    )
        .into_response())
}

/// `POST /auth/logout`
///
/// Invalidates the current session token. Accepts token from cookie
/// or Bearer header (dual-path for backward compat).
pub async fn logout(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> axum::response::Response {
    // Try cookie first, then Bearer header
    let token = extract_cookie_token(&headers, state.is_https).or_else(|| {
        headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(|s| s.to_string())
    });

    if let Some(token) = &token {
        let user_id = sakka_db::sessions::find_for_user(&state.pool, token)
            .await
            .ok()
            .flatten();
        let pool = state.pool.clone();
        let revoked_token = token.clone();
        if let Err(error) = state
            .session_cache
            .revoke_token_after(sha256_hex(token), async move {
                sakka_db::sessions::delete(&pool, &revoked_token).await
            })
            .await
        {
            tracing::error!(%error, "Failed to delete logout session");
            return ApiError::internal("Logout failed; retry").into_response();
        }
        let _ = sakka_db::audit::log(
            &state.pool,
            user_id,
            sakka_db::audit::actions::USER_LOGOUT,
            None,
            None,
            None,
            None,
        )
        .await;
    }

    let cookie = clear_session_cookie(state.is_https);
    (
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap())],
    )
        .into_response()
}

/// `POST /auth/register`
///
/// Creates a new user account. Allowed when:
/// - The users table is empty (bootstrap — first admin setup), OR
/// - `registration_open = true` in settings, OR
/// - A valid invitation token is provided
pub async fn register(
    State(state): State<Arc<AppState>>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    Json(body): Json<RegisterRequest>,
) -> Result<axum::response::Response, ApiError> {
    let pool = &state.pool;

    // --- Bootstrap: allow first user regardless of registration settings ---
    let user_count = sakka_db::users::count(pool).await.unwrap_or(0);
    let is_bootstrap = user_count == 0;

    // --- Input validation ---
    let username = body.username.trim();
    validate_username(username)?;
    validate_password(&body.password)?;

    // --- Bootstrap setup-token guard ---
    // Production first-admin setup requires a one-time token generated on the
    // server. Loopback is only trusted when the operator explicitly enabled
    // [server].dev_mode for local development.
    if is_bootstrap {
        let config = SiteConfig::load(&state.project_dir)?;
        let dev_local = config.server.dev_mode && is_loopback_ip(ip.as_deref());
        let token_ok =
            setup_token_matches(config.setup_token_hash.clone(), body.setup_token.as_deref()).await;

        if !dev_local && !token_ok {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "initial setup requires a valid setup token generated on the server".to_string(),
            ));
        }
    }

    if is_bootstrap && body.invitation_token.is_some() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "an invitation token cannot be used during initial setup".to_string(),
        ));
    }

    // --- Invitation check (before the registration_open gate) ---
    // Validate the invitation exists and is valid, but don't consume it yet.
    // The actual claim happens after user creation succeeds.
    let inv_hash = body.invitation_token.as_ref().map(|t| sha256_hex(t));
    let invitation = if let Some(ref hash) = inv_hash {
        let inv = sakka_db::invitations::find_valid(pool, hash).await?;
        if inv.is_none() {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "invitation token is invalid or expired".to_string(),
            ));
        }
        inv
    } else {
        None
    };

    // --- Identity validation for identity-based invitations ---
    if let Some(ref inv) = invitation
        && let Some(ref id_type) = inv.identity_type
        && id_type == "email"
    {
        let expected = inv.identity_value.as_deref().unwrap_or("");
        let provided = body.email.as_deref().unwrap_or("");
        if provided.is_empty() {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                "this invitation requires an email address".to_string(),
            ));
        }
        if !provided.eq_ignore_ascii_case(expected) {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "email does not match invitation".to_string(),
            ));
        }
    }

    // --- Registration gate ---
    if !is_bootstrap && invitation.is_none() {
        let open = sakka_db::settings::registration_open(pool)
            .await
            .unwrap_or(false);
        if !open {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "registration is closed".to_string(),
            ));
        }
    }

    // --- Uniqueness check ---
    if sakka_db::users::find_by_username(pool, username)
        .await?
        .is_some()
    {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "username already taken".to_string(),
        ));
    }

    // --- Determine role ---
    // Only bootstrap and an invitation can grant a role. Open registration
    // always creates a regular user.
    let role = if is_bootstrap {
        // First user always becomes admin.
        "admin".to_string()
    } else if let Some(ref inv) = invitation {
        inv.role.clone()
    } else {
        sakka_db::users::Role::User.as_str().to_string()
    };

    let role_enum = match role.as_str() {
        "admin" => sakka_db::users::Role::Admin,
        _ => sakka_db::users::Role::User,
    };

    // Setup-token bootstrap is a separate provisioning authority. Subsequent
    // signups must pass the same role-level zone/MFA policy as login before
    // creating an account or consuming an invitation. A new account cannot
    // have a per-user MAC override yet.
    let zone = classify_ip(ip.as_deref().unwrap_or("0.0.0.0"));
    if !is_bootstrap {
        let config = sakka_db::mac::load_config(pool).await?;
        let role_config = sakka_auth::mac::MacConfig {
            roles: config.roles,
            ..Default::default()
        };
        match enforce_admin_wan_mfa(
            role_config.evaluate(0, role_enum.as_str(), zone),
            role_enum.as_str(),
            zone,
        ) {
            MacDecision::Deny => return Err(ApiError(
                StatusCode::FORBIDDEN,
                format!("login from {zone} is not allowed for this account"),
            )),
            MacDecision::Allow(MfaRequirement::Required) => return Err(ApiError(
                StatusCode::FORBIDDEN,
                "MFA is required for this network zone but not enrolled. Set up MFA via localhost first.".into(),
            )),
            MacDecision::Allow(_) => {}
        }
    }

    // --- Create user ---
    let password_for_hash = zeroize::Zeroizing::new(body.password.clone());
    let password_hash = tokio::task::spawn_blocking(move || hash_password(&password_for_hash))
        .await
        .map_err(|e| anyhow::anyhow!("spawn_blocking join error: {e}"))?
        .map_err(|e| anyhow::anyhow!("argon2 error: {e}"))?;

    #[cfg(test)]
    credential_race_tests::pause("register-open-check", username).await;

    let (user_id, role) = if is_bootstrap {
        match sakka_db::users::create_first_admin(pool, username, &password_hash).await {
            Ok(Some(id)) => (id, "admin".to_string()),
            Ok(None) => {
                return Err(ApiError(
                    StatusCode::CONFLICT,
                    "initial setup has already been completed".to_string(),
                ));
            }
            Err(e) if sakka_db::is_unique_violation(&e) => {
                return Err(ApiError(
                    StatusCode::CONFLICT,
                    "username already taken".to_string(),
                ));
            }
            Err(e) => return Err(e.into()),
        }
    } else {
        match inv_hash.as_deref() {
            Some(hash) => match sakka_db::invitations::claim_and_create_user(
                pool,
                hash,
                &role,
                username,
                &password_hash,
                is_bootstrap,
                ip.as_deref(),
            )
            .await
            {
                Ok(Some((id, claimed))) => (id, claimed.role),
                Ok(None) => {
                    return Err(ApiError(
                        StatusCode::FORBIDDEN,
                        "invitation token is invalid or expired".to_string(),
                    ));
                }
                Err(e) if sakka_db::is_unique_violation(&e) => {
                    return Err(ApiError(
                        StatusCode::CONFLICT,
                        "username already taken".to_string(),
                    ));
                }
                Err(e) => return Err(e.into()),
            },
            None => {
                match sakka_db::users::create_if_registration_open(
                    pool, username, &password_hash, zone,
                ).await
                {
                    Ok(sakka_db::users::RegistrationAdmission::Created(id)) => (id, role),
                    Ok(sakka_db::users::RegistrationAdmission::Closed) => {
                        return Err(ApiError(
                            StatusCode::FORBIDDEN,
                            "registration is closed".to_string(),
                        ));
                    }
                    Ok(sakka_db::users::RegistrationAdmission::ZoneDenied) => return Err(ApiError(
                        StatusCode::FORBIDDEN,
                        format!("login from {zone} is not allowed for this account"),
                    )),
                    Ok(sakka_db::users::RegistrationAdmission::MfaRequired) => return Err(ApiError(
                        StatusCode::FORBIDDEN,
                        "MFA is required for this network zone but not enrolled. Set up MFA via localhost first.".into(),
                    )),
                    // A concurrent registration can insert the same username between the
                    // uniqueness check above and this INSERT (TOCTOU). The DB unique
                    // constraint is the source of truth — surface the race as the same clean
                    // 409, never a 500.
                    Err(e) if sakka_db::is_unique_violation(&e) => {
                        return Err(ApiError(
                            StatusCode::CONFLICT,
                            "username already taken".to_string(),
                        ));
                    }
                    Err(e) => return Err(e.into()),
                }
            }
        }
    };

    // A setup token is only useful before the first admin exists. Remove it
    // after successful bootstrap so leaked old setup URLs cannot be replayed.
    if is_bootstrap {
        match SiteConfig::load(&state.project_dir) {
            Ok(mut config) => {
                config.setup_token_hash = None;
                if let Err(e) = config.save(&state.project_dir) {
                    tracing::warn!("failed to remove setup token after bootstrap: {e}");
                }
            }
            Err(e) => tracing::warn!("failed to load config to remove setup token: {e}"),
        }
    }

    #[cfg(test)]
    credential_race_tests::pause("register", username).await;

    // --- Create session ---
    let token = generate_token();
    if !sakka_db::sessions::create_if_credentials_current(
        pool,
        &token,
        user_id,
        &password_hash,
        role_enum.as_str(),
        SESSION_TTL_SECS,
    )
    .await?
    {
        return Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Credentials changed; sign in again.".into(),
        ));
    }

    // Fire-and-forget audit event: new user created
    let pool_clone = state.pool.clone();
    let username_owned = username.to_string();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool_clone,
            Some(user_id),
            sakka_db::audit::actions::USER_CREATE,
            Some("user"),
            Some(&username_owned),
            None,
            ip.as_deref(),
        )
        .await;
    });

    let cookie = session_cookie(&token, state.is_https);
    Ok((
        [(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap())],
        Json(AuthResponse {
            token,
            user: UserInfo {
                id: user_id,
                username: username.to_string(),
                role: role.clone(),
                display_name: None,
                default_bundle: sakka_auth::default_bundle_for_role(&role),
                // Newly-registered users start opted out per privacy default.
                public_contributions: false,
            },
        }),
    )
        .into_response())
}

/// `GET /auth/bootstrap`
///
/// Returns whether first-time setup is currently allowed. In production,
/// callers must present the one-time setup token generated on the server;
/// loopback alone is only trusted when `[server].dev_mode = true`.
pub async fn bootstrap_status(
    State(state): State<Arc<AppState>>,
    Extension(ip): Extension<ClientIp>,
    headers: HeaderMap,
    Query(query): Query<BootstrapQuery>,
) -> Json<BootstrapStatus> {
    let count = sakka_db::users::count(&state.pool).await.unwrap_or(0);
    if count != 0 {
        return Json(BootstrapStatus { needs_setup: false });
    }

    let config = match SiteConfig::load(&state.project_dir) {
        Ok(config) => config,
        Err(_) => return Json(BootstrapStatus { needs_setup: false }),
    };

    let dev_local = config.server.dev_mode && is_loopback_ip(ip.0.as_deref());
    let header_token = headers
        .get(SETUP_TOKEN_HEADER)
        .and_then(|value| value.to_str().ok());
    let presented_token = header_token.or(query.setup_token.as_deref());
    let token_ok = setup_token_matches(config.setup_token_hash.clone(), presented_token).await;

    Json(BootstrapStatus {
        needs_setup: dev_local || token_ok,
    })
}

/// The themed-card payload for an auth page (login / register / invitation):
/// the animated background `effect`, the card surface `cardStyle`, and the
/// CSS design `tokens` the card colours resolve against. `effect` is free-form
/// JSON (the animated-background config shape varies per effect) or absent
/// when the theme has none.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct AuthTheme {
    pub theme: String,
    pub effect: Option<serde_json::Value>,
    #[serde(rename = "cardStyle")]
    pub card_style: String,
    pub tokens: String,
}

/// `GET /auth/login-theme`
///
/// Public endpoint — returns the themed-card payload (background effect, auth
/// card style, and design tokens) for the login / register pages.
pub async fn login_theme(State(state): State<Arc<AppState>>) -> Json<AuthTheme> {
    Json(auth_theme(&state.pool, &state.project_dir, "login").await)
}

/// `GET /auth/invite-theme`
///
/// Public endpoint — returns the themed-card payload for invitation landing
/// pages. Falls back to the site-wide theme when no invitation-specific
/// assignment is set.
pub async fn invite_theme(State(state): State<Arc<AppState>>) -> Json<AuthTheme> {
    Json(auth_theme(&state.pool, &state.project_dir, "invitation").await)
}

/// Resolve the full themed-card payload for an auth page scope.
///
/// Auth pages render a themed card (login / register / invitation). The theme
/// assigned to `scope` (falling back to the site default theme setting) drives three things:
/// the animated background `effect`, the card surface `cardStyle`, and the CSS
/// design `tokens` the card colours resolve against. The frontend `AuthShell`
/// injects `tokens`, applies `cardStyle`, and starts `effect`.
async fn auth_theme(
    pool: &sakka_db::Pool,
    project_dir: &std::path::Path,
    scope: &str,
) -> AuthTheme {
    let theme = crate::site_themes::scope_theme(pool, project_dir, scope)
        .await
        .unwrap_or_else(|_| sakka_db::theme_assignments::BUILTIN_THEME.to_string());
    let themes_dir = project_dir.join("themes");

    AuthTheme {
        effect: resolve_bg_effect(pool, &themes_dir, &theme).await,
        card_style: auth_card_style(pool, &theme).await,
        tokens: theme_token_css(&themes_dir, &theme),
        theme,
    }
}

/// Resolve the effective background effect for an already-resolved theme.
///
/// Auth pages take the theme's site-wide (default-scope) effective background —
/// there is no per-auth-scope override surface. Returns `None` when the effect
/// is `"none"` (no animated background).
async fn resolve_bg_effect(
    pool: &sakka_db::Pool,
    themes_dir: &std::path::Path,
    theme: &str,
) -> Option<serde_json::Value> {
    let v = crate::api::themes::appearance::resolve_appearance(
        pool,
        themes_dir,
        theme,
        "default",
        crate::api::themes::appearance::BACKGROUND_KEY,
    )
    .await
    .ok()?;
    if v.get("effect")?.as_str()? == "none" {
        return None;
    }
    Some(v)
}

/// The auth card surface style (`glass-default`, `solid-mondrian`, …) chosen
/// for a theme. The theme editor stores it as `_cardStyle` in the legacy
/// `style/bg_effects` config blob; defaults to `glass-default`.
async fn auth_card_style(pool: &sakka_db::Pool, theme: &str) -> String {
    sakka_db::theme_configs::get(pool, theme, "style", "bg_effects")
        .await
        .ok()
        .flatten()
        .and_then(|v| {
            v.get("_cardStyle")
                .and_then(|s| s.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "glass-default".to_string())
}

/// Resolve a theme's design tokens to a CSS string: a `:root { … }` block plus,
/// when the theme defines dark values, the same dark rules for a saved dark
/// choice (`[data-theme="dark"]`) and for an OS that prefers dark.
///
/// This is the same token resolution the build bakes into `style.css`,
/// regenerated at request time. Returning only the token block (not the full
/// public `style.css`) keeps the auth card's `var(--accent)` colours correct
/// without leaking the public site's element selectors into the admin SPA.
/// Returns an empty string when the theme has no `tokens.json`.
fn theme_token_css(themes_dir: &std::path::Path, theme: &str) -> String {
    use sakka_content::render::manifest::ThemeManifest;
    use sakka_content::render::tokens::emit_css;

    let theme_dir = themes_dir.join(theme);
    let Ok(theme_json) = std::fs::read_to_string(theme_dir.join("tokens.json")) else {
        return String::new();
    };
    // A theme that inherits another resolves base + delta; a standalone theme
    // resolves its own tokens directly.
    let inherits = ThemeManifest::load(&theme_dir)
        .ok()
        .flatten()
        .and_then(|m| m.inherits);
    let base_json = inherits
        .as_deref()
        .and_then(|base| std::fs::read_to_string(themes_dir.join(base).join("tokens.json")).ok());
    match base_json {
        Some(ref base) => emit_css(base, Some(&theme_json)),
        None => emit_css(&theme_json, None),
    }
    .unwrap_or_default()
}

#[derive(serde::Deserialize)]
pub struct LspTicketRequest {
    pub space: String,
}

const MAX_LSP_TICKETS_PER_USER: usize = 8;

/// `POST /auth/lsp-ticket` — issue a single-use, 60s ticket scoped to one space.
/// Gated on an explicit per-space write role. The space is bound to
/// the ticket; the WebSocket handler scopes tinymist's root to it.
pub async fn lsp_ticket(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<LspTicketRequest>,
) -> Result<impl IntoResponse, ApiError> {
    crate::api::validate_slug(&body.space)?;
    crate::api::access::require_space_read(&state, Some(&auth_user), &body.space).await?;
    let allowed =
        sakka_db::permissions::has_write_role_in_space(&state.pool, auth_user.id, &body.space)
            .await
            .map_err(ApiError::internal)?;
    if !allowed {
        return Err(ApiError::forbidden("no write access to this space"));
    }
    let raw = generate_token();
    let hash = sha256_hex(&raw);
    let expiry = std::time::Instant::now() + std::time::Duration::from_secs(60);
    {
        let mut tickets = state.lsp_tickets.lock().await;
        let now = std::time::Instant::now();
        tickets.retain(|_, t| t.expiry > now);
        while tickets
            .values()
            .filter(|ticket| ticket.user_id == auth_user.id)
            .count()
            >= MAX_LSP_TICKETS_PER_USER
        {
            let oldest = tickets
                .iter()
                .filter(|(_, ticket)| ticket.user_id == auth_user.id)
                .min_by_key(|(_, ticket)| ticket.expiry)
                .map(|(hash, _)| hash.clone())
                .expect("a ticket exists while the user's quota is full");
            tickets.remove(&oldest);
        }
        if tickets.len() >= 100 {
            return Err(ApiError::too_many_requests());
        }
        tickets.insert(
            hash,
            crate::api::lsp::LspTicket {
                expiry,
                user_id: auth_user.id,
                space: body.space.clone(),
            },
        );
    }
    Ok((
        [(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store, no-cache, must-revalidate"),
        )],
        Json(serde_json::json!({ "ticket": raw })),
    ))
}

/// `GET /auth/me`
///
/// Returns current user info from the injected `AuthUser` extension.
/// Returns 401 if no AuthUser is present (machine token auth, no user).
pub async fn me(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<UserInfo>, ApiError> {
    let user = sakka_db::users::find_by_id(&state.pool, auth_user.id)
        .await?
        .ok_or_else(|| {
            ApiError(
                StatusCode::UNAUTHORIZED,
                "session user not found".to_string(),
            )
        })?;

    Ok(Json(UserInfo {
        id: user.id,
        username: user.username,
        role: user.role.clone(),
        display_name: user.display_name,
        default_bundle: sakka_auth::default_bundle_for_role(&user.role),
        public_contributions: user.public_contributions,
    }))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod mac_failure_tests;
#[cfg(test)]
mod tests;
