use std::net::{IpAddr, Ipv4Addr};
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
#[cfg(test)]
use sakka_content::config::SiteConfig;

use super::auth_quota::{AttemptBudget, Refusal};
use super::{ApiError, ClientIp};

#[cfg(test)]
pub(crate) mod credential_race_tests;
#[cfg(test)]
mod lifetime_tests;
#[cfg(test)]
mod login_mac_race_tests;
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

pub(super) fn session_cookie_name(is_https: bool) -> &'static str {
    if is_https {
        HTTPS_SESSION_COOKIE_NAME
    } else {
        SESSION_COOKIE_NAME
    }
}

/// Build the `Set-Cookie` header value for an admitted session. Only
/// [`sakka_db::admission`] produces an [`AdmittedSession`], so every session
/// cookie names a row that passed admission.
///
/// [`AdmittedSession`]: sakka_db::admission::AdmittedSession
pub(crate) fn session_cookie(
    session: &sakka_db::admission::AdmittedSession,
    is_https: bool,
) -> String {
    format_session_cookie(session.token(), is_https, session.ttl_secs())
}

fn format_session_cookie(token: &str, is_https: bool, ttl_secs: i64) -> String {
    kiban::credentials::format_session_cookie(
        session_cookie_name(is_https),
        token,
        is_https,
        ttl_secs,
    )
    .expect("generated session token and configured cookie name are valid")
}

/// The cookie text for an arbitrary token, for tests of the cookie format.
#[cfg(test)]
pub(crate) fn session_cookie_text(token: &str, is_https: bool) -> String {
    format_session_cookie(token, is_https, SESSION_TTL_SECS)
}

fn clear_session_cookie(is_https: bool) -> String {
    kiban::credentials::format_session_cookie(session_cookie_name(is_https), "", is_https, 0)
        .expect("configured session cookie name is valid")
}

/// Extract the host-isolated cookie while rejecting duplicate names.
pub(crate) fn extract_cookie_token(headers: &HeaderMap, is_https: bool) -> Option<String> {
    kiban::credentials::cookie_token(headers, session_cookie_name(is_https))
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

/// Whether the first administrator can be created without a setup token: on
/// a development server, by a local request.
fn setup_needs_no_token(dev_mode: bool, ip: Option<&str>, headers: &HeaderMap) -> bool {
    dev_mode && is_loopback_ip(ip) && super::network_boundary::addressed_to_this_machine(headers)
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
    sakka_auth::mac::enforce_admin_nonlocal_mfa(decision, role, zone)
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
    Extension(origin): Extension<sakka_db::admission::Origin>,
    Json(body): Json<LoginRequest>,
) -> Result<axum::response::Response, ApiError> {
    let ip = origin.client().map(|ip| ip.to_string());
    // Registration caps usernames at 64 bytes. Reject impossible identities
    // before a failed login can retain them in the backoff map or audit log.
    validate_username(&body.username)?;
    let access_revision = sakka_db::admission::access_revision(&state.pool).await?;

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

    let (Some(user), true) = (user.filter(|user| !user.disabled), password_ok) else {
        state.login_backoff.record_failure(&body.username);
        if !failure_delay.is_zero() {
            tokio::time::sleep(failure_delay).await;
        }

        // The row is written before the refusal; a lost row would hide a
        // password-guessing run, so a failed insert answers 500.
        sakka_db::audit::log(
            &state.pool,
            None,
            sakka_db::audit::actions::USER_LOGIN_FAIL,
            Some("auth"),
            Some(&body.username),
            None,
            ip.as_deref(),
        )
        .await?;

        return Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "invalid username or password".to_string(),
        ));
    };

    #[cfg(test)]
    credential_race_tests::pause("login", &user.username).await;

    if user.access_revision > access_revision {
        return Err(sign_in_refusal(
            sakka_db::admission::Refusal::CredentialsChanged,
        ));
    }

    state.login_backoff.record_success(&body.username);

    // --- MAC enforcement ---
    let mfa_req = enforce_mac(&state.pool, user.id, &user.role, ip.as_deref()).await?;

    // --- TOTP / MFA check ---
    // The MAC policy may require MFA, exempt it, or leave it optional.
    let has_totp = sakka_db::totp::has_totp(&state.pool, user.id).await?;

    match mfa_req {
        MfaRequirement::Required if !has_totp => {
            return Err(second_factor_missing(&user.username));
        }
        MfaRequirement::Exempt => {
            // Skip MFA even if enrolled — trusted zone.
            // Fall through to session creation below.
        }
        _ if has_totp => {
            // MFA enrolled and not exempt — require TOTP verification.
            return Ok(totp_challenge(&state, &user, access_revision).await);
        }
        _ => {
            // No MFA enrolled, not required — proceed to session creation.
        }
    }

    #[cfg(test)]
    credential_race_tests::pause("login-session", &user.username).await;

    let admission = sakka_db::admission::admit(
        &state.pool,
        state.firewall_gate(),
        origin,
        sakka_db::admission::Grant::Session {
            proof: sakka_db::admission::Proof::Password {
                user_id: user.id,
                password_hash: &user.password_hash,
                role: &user.role,
            },
            ttl_secs: SESSION_TTL_SECS,
            access_revision,
        },
    )
    .await?;
    let session = match admission.session() {
        Ok(session) => session,
        Err(refusal) => {
            return match refusal {
                // An authenticator enrolled after the check above.
                sakka_db::admission::Refusal::MfaRequired
                    if sakka_db::totp::has_totp(&state.pool, user.id).await? =>
                {
                    Ok(totp_challenge(&state, &user, access_revision).await)
                }
                refusal => Err(sign_in_refusal(refusal)),
            };
        }
    };

    let cookie = session_cookie(&session, state.is_https);
    Ok((
        [(header::SET_COOKIE, HeaderValue::from_str(&cookie)?)],
        Json(LoginResult::Success(build_auth_response(
            session.token().to_owned(),
            &user,
        ))),
    )
        .into_response())
}

/// Answer a verified password with a TOTP challenge.
async fn totp_challenge(
    state: &AppState,
    user: &sakka_db::users::UserRow,
    access_revision: i64,
) -> axum::response::Response {
    let mfa_token = issue_mfa_challenge(
        state,
        user.id,
        user.password_hash.clone(),
        sakka_db::admission::FirstFactor::Password,
        access_revision,
    )
    .await;
    (
        StatusCode::ACCEPTED,
        Json(LoginResult::MfaRequired(MfaRequiredResponse {
            needs_totp: true,
            mfa_token,
        })),
    )
        .into_response()
}

/// The refusal of a sign-in that needs a second factor, for an account that
/// has none. The account cannot enroll one here, so this names the command
/// that does it on the server.
pub(super) fn second_factor_missing(username: &str) -> ApiError {
    ApiError(
        StatusCode::FORBIDDEN,
        format!(
            "This account needs two-factor authentication to sign in from this network. \
             Set it up on the server with: sakka setup totp {username}"
        ),
    )
}

/// The response for an existing credential the network policy refuses in
/// the request's zone: 401 when a second factor is missing, so the client
/// signs in again with TOTP, and 403 when the zone is denied.
pub(crate) fn access_refusal(refusal: sakka_db::admission::Refusal) -> ApiError {
    use sakka_db::admission::Refusal;
    match refusal {
        Refusal::MfaRequired => ApiError(
            StatusCode::UNAUTHORIZED,
            "MFA is required for this network zone; sign in again with TOTP.".into(),
        ),
        Refusal::ZoneDenied => ApiError(
            StatusCode::FORBIDDEN,
            "Access from this network zone is not allowed for this account.".into(),
        ),
        _ => ApiError(StatusCode::UNAUTHORIZED, "invalid or missing token".into()),
    }
}

/// The response for a sign-in the admission refused.
pub(crate) fn sign_in_refusal(refusal: sakka_db::admission::Refusal) -> ApiError {
    use sakka_db::admission::Refusal;
    match refusal {
        Refusal::Blocked => ApiError(StatusCode::FORBIDDEN, "blocked by firewall".into()),
        Refusal::ZoneDenied => ApiError(
            StatusCode::FORBIDDEN,
            "login from this network zone is not allowed for this account".into(),
        ),
        Refusal::MfaRequired => ApiError(
            StatusCode::FORBIDDEN,
            "MFA is required for this network zone; sign in again.".into(),
        ),
        Refusal::CredentialsChanged => ApiError(
            StatusCode::UNAUTHORIZED,
            "Credentials changed; sign in again.".into(),
        ),
        Refusal::FactorRemoved => ApiError(
            StatusCode::UNAUTHORIZED,
            "The sign-in method was removed; sign in again.".into(),
        ),
        Refusal::CodeReplayed => {
            ApiError(StatusCode::UNAUTHORIZED, "TOTP code already used".into())
        }
        // Account refusals; a session grant does not produce them.
        Refusal::RegistrationClosed
        | Refusal::InvitationInvalid
        | Refusal::InviterRevoked
        | Refusal::SetupClaimed => ApiError(StatusCode::FORBIDDEN, "sign-in refused".into()),
    }
}

/// `POST /auth/logout`
///
/// Invalidates the current session token. Accepts token from cookie
/// or Bearer header (dual-path for backward compat). Answers 204 for any
/// credential or none; an error only when the project gate cannot be taken
/// or the delete fails.
pub async fn logout(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> axum::response::Response {
    let _mutation =
        match crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await {
            Ok(gate) => gate,
            Err(error) => return error.into_response(),
        };
    // Try cookie first, then Bearer header
    let token = extract_cookie_token(&headers, state.is_https).or_else(|| {
        headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(|s| s.to_string())
    });

    if let Some(token) = &token {
        let pool = state.pool.clone();
        let revoked_token = token.clone();
        // The audit row commits with the delete, and only when a session was
        // removed; a session already gone answers 204 with no write.
        if let Err(error) = state
            .session_cache
            .revoke_token_after(sha256_hex(token), async move {
                sakka_db::sessions::logout(&pool, &revoked_token).await
            })
            .await
        {
            tracing::error!(%error, "Failed to delete logout session");
            return ApiError::internal("Logout failed; retry").into_response();
        }
    }

    let cookie = clear_session_cookie(state.is_https);
    (
        StatusCode::NO_CONTENT,
        [(
            header::SET_COOKIE,
            HeaderValue::from_str(&cookie).expect("cleared session cookie is a valid header value"),
        )],
    )
        .into_response()
}

mod register;
pub use register::register;

/// `GET /auth/bootstrap`
///
/// Returns whether first-time setup is currently allowed. In production,
/// callers must present the one-time setup token generated on the server;
/// loopback alone is only trusted when `[server].dev_mode = true`. A request
/// whose setup token is checked spends a sign-in attempt, as a registration
/// with one does.
pub(super) async fn bootstrap_status(
    State(state): State<Arc<AppState>>,
    Extension(ip): Extension<ClientIp>,
    Extension(attempts): Extension<AttemptBudget>,
    headers: HeaderMap,
    Query(query): Query<BootstrapQuery>,
) -> Result<Json<BootstrapStatus>, Refusal> {
    let count = sakka_db::users::count(&state.pool).await.unwrap_or(0);
    if count != 0 {
        return Ok(Json(BootstrapStatus { needs_setup: false }));
    }

    let Ok(config) = crate::site_config::load(&state.project_dir).await else {
        return Ok(Json(BootstrapStatus { needs_setup: false }));
    };

    let dev_local = setup_needs_no_token(config.server.dev_mode, ip.0.as_deref(), &headers);
    let header_token = headers
        .get(SETUP_TOKEN_HEADER)
        .and_then(|value| value.to_str().ok());
    let presented_token = header_token
        .or(query.setup_token.as_deref())
        .filter(|token| !token.trim().is_empty());
    if config.setup_token_hash.is_some() && presented_token.is_some() {
        let address = ip.0.as_deref().and_then(|ip| ip.parse().ok());
        let address = address.unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
        attempts.spend_sign_in(&state.pool, address).await?;
    }
    let token_ok = setup_token_matches(config.setup_token_hash.clone(), presented_token).await;

    Ok(Json(BootstrapStatus {
        needs_setup: dev_local || token_ok,
    }))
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
    let tokens = tokio::task::spawn_blocking({
        let (themes_dir, theme) = (themes_dir.clone(), theme.clone());
        move || theme_token_css(&themes_dir, &theme)
    })
    .await
    .unwrap_or_default();

    AuthTheme {
        effect: resolve_bg_effect(pool, &themes_dir, &theme).await,
        card_style: auth_card_style(pool, &theme).await,
        tokens,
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
    headers: HeaderMap,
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
    let credential_hash = super::presented_credential_hash(&headers, state.is_https)
        .ok_or_else(|| ApiError::from_auth(sakka_auth::AuthError::InvalidCredentials))?;
    if !sakka_db::users::credential_active(&state.pool, auth_user.id, &credential_hash).await? {
        return Err(ApiError::from_auth(
            sakka_auth::AuthError::InvalidCredentials,
        ));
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
                credential_hash,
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

#[cfg(all(test, unix))]
mod theme_tests;
