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
const SETUP_TOKEN_HEADER: &str = "x-sakka-setup-token";

/// Build a `Set-Cookie` header value for session authentication.
pub(crate) fn session_cookie(token: &str, is_https: bool) -> String {
    let secure = if is_https { "; Secure" } else { "" };
    format!(
        "{}={}; HttpOnly; SameSite=Strict; Path=/; Max-Age={}{}",
        SESSION_COOKIE_NAME, token, SESSION_TTL_SECS, secure
    )
}

/// Build a `Set-Cookie` header value that clears the session cookie.
fn clear_session_cookie(is_https: bool) -> String {
    let secure = if is_https { "; Secure" } else { "" };
    format!(
        "{}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0{}",
        SESSION_COOKIE_NAME, secure
    )
}

/// Extract session token from the `Cookie` header.
pub(crate) fn extract_cookie_token(headers: &HeaderMap) -> Option<String> {
    let header = headers.get("cookie")?.to_str().ok()?;
    header.split("; ").find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        if name == SESSION_COOKIE_NAME {
            Some(value.to_string())
        } else {
            None
        }
    })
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
    let config = sakka_db::mac::load_config(pool).await.unwrap_or_default();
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
    // Per-username exponential backoff (complements per-IP rate limiter).
    let backoff_delay = state.login_backoff.delay_for(&body.username);
    if !backoff_delay.is_zero() {
        tokio::time::sleep(backoff_delay).await;
    }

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
            let mfa_token = generate_token();
            {
                let mut map = state.mfa_pending.lock().await;
                let now = std::time::Instant::now();
                map.retain(|_, (_, ts)| {
                    now.duration_since(*ts) < std::time::Duration::from_secs(300)
                });
                if map.len() >= 200 {
                    return Err(ApiError::too_many_requests());
                }
                map.insert(mfa_token.clone(), (user.id, now));
            }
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
    sakka_db::sessions::create(&state.pool, &token, user.id, SESSION_TTL_SECS).await?;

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
pub async fn logout(State(state): State<Arc<AppState>>, headers: HeaderMap) -> impl IntoResponse {
    // Try cookie first, then Bearer header
    let token = extract_cookie_token(&headers).or_else(|| {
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
        let _ = sakka_db::sessions::delete(&state.pool, token).await;
        state.session_cache.invalidate(&sha256_hex(token)).await;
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
    let role = if is_bootstrap {
        // First user always becomes admin.
        "admin".to_string()
    } else if let Some(ref inv) = invitation {
        inv.role.clone()
    } else {
        sakka_db::settings::default_role(pool)
            .await
            .unwrap_or_else(|_| "author".to_string())
    };

    // --- Create user ---
    let password_for_hash = zeroize::Zeroizing::new(body.password.clone());
    let password_hash = tokio::task::spawn_blocking(move || hash_password(&password_for_hash))
        .await
        .map_err(|e| anyhow::anyhow!("spawn_blocking join error: {e}"))?
        .map_err(|e| anyhow::anyhow!("argon2 error: {e}"))?;

    let role_enum = match role.as_str() {
        "admin" => sakka_db::users::Role::Admin,
        _ => sakka_db::users::Role::User,
    };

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
                match sakka_db::users::create(pool, username, &password_hash, role_enum).await {
                    Ok(id) => (id, role),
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

    // --- Create session ---
    let token = generate_token();
    sakka_db::sessions::create(pool, &token, user_id, SESSION_TTL_SECS).await?;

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
    let themes_dir = state.project_dir.join("themes");
    Json(auth_theme(&state.pool, &themes_dir, "login").await)
}

/// `GET /auth/invite-theme`
///
/// Public endpoint — returns the themed-card payload for invitation landing
/// pages. Falls back to the site-wide theme when no invitation-specific
/// assignment is set.
pub async fn invite_theme(State(state): State<Arc<AppState>>) -> Json<AuthTheme> {
    let themes_dir = state.project_dir.join("themes");
    Json(auth_theme(&state.pool, &themes_dir, "invitation").await)
}

/// Resolve the full themed-card payload for an auth page scope.
///
/// Auth pages render a themed card (login / register / invitation). The theme
/// assigned to `scope` (falling back to the site default) drives three things:
/// the animated background `effect`, the card surface `cardStyle`, and the CSS
/// design `tokens` the card colours resolve against. The frontend `AuthShell`
/// injects `tokens`, applies `cardStyle`, and starts `effect`.
async fn auth_theme(pool: &sakka_db::Pool, themes_dir: &std::path::Path, scope: &str) -> AuthTheme {
    let theme = sakka_db::theme_assignments::resolve(pool, scope)
        .await
        .unwrap_or_else(|_| "vanilla-base".to_string());

    AuthTheme {
        effect: resolve_bg_effect(pool, themes_dir, &theme).await,
        card_style: auth_card_style(pool, &theme).await,
        tokens: theme_token_css(themes_dir, &theme),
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

/// Resolve a theme's design tokens to a CSS string: a `:root { … }` block plus
/// a `[data-theme="dark"] { … }` block when the theme defines dark values.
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

/// `POST /auth/lsp-ticket` — issue a single-use, 60s ticket scoped to one space.
/// Gated on a per-space write role (admin always passes). The space is bound to
/// the ticket; the WebSocket handler scopes tinymist's root to it.
pub async fn lsp_ticket(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<LspTicketRequest>,
) -> Result<impl IntoResponse, ApiError> {
    crate::api::validate_slug(&body.space)?;
    let allowed = auth_user.role == "admin"
        || sakka_db::permissions::has_write_role_in_space(&state.pool, auth_user.id, &body.space)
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
        if tickets.len() >= 100 {
            return Err(ApiError::too_many_requests());
        }
        tickets.insert(
            hash,
            crate::api::lsp::LspTicket {
                expiry,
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
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn admin_wan_mfa_floor_upgrades_only_admin_optional_nonlocal() {
        use MacDecision::{Allow, Deny};
        use MfaRequirement::{Exempt, Optional, Required};
        use sakka_auth::NetworkZone::{Lan, Local, Wan};

        // The floor: an admin on a non-local zone is forced to Required from
        // BOTH the default Optional AND an explicit Exempt — on Wan AND Lan — so
        // an admin can't reach a non-local surface single-factor.
        assert_eq!(
            enforce_admin_wan_mfa(Allow(Optional), "admin", Wan),
            Allow(Required)
        );
        assert_eq!(
            enforce_admin_wan_mfa(Allow(Optional), "admin", Lan),
            Allow(Required)
        );
        assert_eq!(
            enforce_admin_wan_mfa(Allow(Exempt), "admin", Wan),
            Allow(Required)
        );
        assert_eq!(
            enforce_admin_wan_mfa(Allow(Exempt), "admin", Lan),
            Allow(Required)
        );
        // Local admin keeps the policy's requirement (the localhost setup path).
        assert_eq!(
            enforce_admin_wan_mfa(Allow(Optional), "admin", Local),
            Allow(Optional)
        );
        assert_eq!(
            enforce_admin_wan_mfa(Allow(Exempt), "admin", Local),
            Allow(Exempt)
        );
        // Non-admin roles are untouched on any zone — the floor is admin-only.
        assert_eq!(
            enforce_admin_wan_mfa(Allow(Optional), "user", Wan),
            Allow(Optional)
        );
        assert_eq!(
            enforce_admin_wan_mfa(Allow(Exempt), "user", Wan),
            Allow(Exempt)
        );
        // Already-Required and Deny pass through unchanged.
        assert_eq!(
            enforce_admin_wan_mfa(Allow(Required), "admin", Wan),
            Allow(Required)
        );
        assert_eq!(enforce_admin_wan_mfa(Deny, "admin", Wan), Deny);
    }

    /// Extract AuthResponse from an axum::response::Response body.
    async fn auth_response_from(resp: axum::response::Response) -> AuthResponse {
        let body = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    fn write_test_config(tmp: &std::path::Path, dev_mode: bool, setup_token: Option<&str>) {
        let setup_hash = setup_token.map(|token| hash_password(token).unwrap());
        let config = SiteConfig {
            title: "Test Site".into(),
            base_url: "http://localhost:8080".into(),
            description: None,
            default_theme: None,
            homepage_theme: None,
            api_token_hash: None,
            setup_token_hash: setup_hash,
            instance_host: None,
            trusted_proxies: Vec::new(),
            posts_per_page: None,
            locale: None,
            date_format: None,
            headers: Default::default(),
            git: Default::default(),
            media: Default::default(),
            hooks: Default::default(),
            editor: Default::default(),
            default_license: None,
            default_visibility: None,
            icon: None,
            snippets: Vec::new(),
            oidc: Vec::new(),
            footer_text: None,
            admin_bar_style: None,
            show_license_footer: true,
            show_license_badge: true,
            nav_links: Vec::new(),
            nav_pages: Vec::new(),
            logo_url: String::new(),
            logo_position: String::new(),
            logo_size: String::new(),
            show_title: true,
            security: Default::default(),
            monitoring: Default::default(),
            server: sakka_content::config::ServerConfig { dev_mode },
        };
        config.save(tmp).unwrap();
    }

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        write_test_config(tmp, true, None);
        let pool = sakka_db::test_support::pool().await;
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    /// Write a theme directory containing only `tokens.json` (the scaffold
    /// vanilla-base tokens) under `<tmp>/themes/<slug>/`, returning the
    /// `themes` dir. No `theme.toml`, so the manifest default is empty.
    fn write_tokens_theme(tmp: &std::path::Path, slug: &str) -> std::path::PathBuf {
        let themes = tmp.join("themes");
        let theme_dir = themes.join(slug);
        std::fs::create_dir_all(&theme_dir).unwrap();
        let tokens_json = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/scaffold/themes/vanilla-base/tokens.json"
        ));
        std::fs::write(theme_dir.join("tokens.json"), tokens_json).unwrap();
        themes
    }

    #[tokio::test]
    async fn auth_card_style_defaults_to_glass() {
        let pool = sakka_db::test_support::pool().await;
        // No `style/bg_effects` config row → the documented default.
        assert_eq!(
            auth_card_style(&pool, "vanilla-base").await,
            "glass-default"
        );
    }

    #[tokio::test]
    async fn auth_card_style_reads_stored_value() {
        let pool = sakka_db::test_support::pool().await;
        sakka_db::theme_configs::set(
            &pool,
            "vanilla-base",
            "style",
            "bg_effects",
            &serde_json::json!({ "_cardStyle": "solid-mondrian" }),
        )
        .await
        .unwrap();
        assert_eq!(
            auth_card_style(&pool, "vanilla-base").await,
            "solid-mondrian"
        );
    }

    #[test]
    fn theme_token_css_emits_root_block() {
        let tmp = TempDir::new().unwrap();
        let themes = write_tokens_theme(tmp.path(), "vanilla-base");
        let css = theme_token_css(&themes, "vanilla-base");
        assert!(
            css.contains(":root"),
            "must emit a :root token block; got:\n{css}"
        );
        assert!(
            css.contains("--"),
            "must emit at least one CSS custom property"
        );
    }

    #[test]
    fn theme_token_css_empty_when_no_tokens() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        std::fs::create_dir_all(themes.join("ghost")).unwrap();
        assert_eq!(
            theme_token_css(&themes, "ghost"),
            "",
            "missing tokens.json → empty string"
        );
    }

    /// The login/invite endpoints both return a four-field envelope; the
    /// frontend `AuthShell` relies on all four keys being present.
    #[tokio::test]
    async fn auth_theme_envelope_has_all_fields() {
        let tmp = TempDir::new().unwrap();
        let themes = write_tokens_theme(tmp.path(), "vanilla-base");
        let pool = sakka_db::test_support::pool().await;
        // Pin the default assignment so `resolve("login")` is deterministic.
        sakka_db::theme_assignments::set(&pool, "default", "vanilla-base")
            .await
            .unwrap();

        let env = auth_theme(&pool, &themes, "login").await;

        assert_eq!(env.theme, "vanilla-base");
        assert_eq!(env.card_style, "glass-default");
        assert!(
            env.tokens.contains(":root"),
            "tokens must carry the resolved :root block",
        );
        // No background config + no theme.toml → effect resolves to None.
        assert!(
            env.effect.is_none(),
            "effect must be None when no background is configured"
        );

        // Pin the wire guarantee itself, not just the Rust-side Option: a plain
        // Option<T> field (no skip_serializing_if) always serializes its key,
        // emitting `null` rather than omitting "effect" — the frontend
        // `AuthShell` relies on the key always being present.
        let wire = serde_json::to_value(&env).unwrap();
        assert!(
            wire.get("effect").is_some(),
            "effect key must always be present on the wire"
        );
        assert!(wire["effect"].is_null());
    }

    async fn register_user(state: Arc<AppState>, username: &str, password: &str) -> AuthResponse {
        // Enable open registration in settings
        sakka_db::settings::set(&state.pool, sakka_db::settings::REGISTRATION_OPEN, "true")
            .await
            .unwrap();

        // Use loopback IP — bootstrap requires localhost, and subsequent
        // calls go through the registration_open path (also fine with loopback).
        let resp = register(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(RegisterRequest {
                username: username.to_string(),
                password: password.to_string(),
                invitation_token: None,
                setup_token: None,
                email: None,
            }),
        )
        .await
        .unwrap();
        auth_response_from(resp).await
    }

    // --- login ---

    #[tokio::test]
    async fn test_login_success() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let _auth = register_user(state.clone(), "alice", "hunter2hunter2").await;

        let resp = login(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(LoginRequest {
                username: "alice".to_string(),
                password: "hunter2hunter2".to_string(),
            }),
        )
        .await
        .unwrap();
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["user"]["username"], "alice");
        assert!(!v["token"].as_str().unwrap_or("").is_empty());
    }

    #[tokio::test]
    async fn test_login_wrong_password() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        register_user(state.clone(), "bob", "correctpassword123").await;

        let err = login(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(LoginRequest {
                username: "bob".to_string(),
                password: "wrongpassword".to_string(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_login_nonexistent_user() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = login(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(LoginRequest {
                username: "nobody".to_string(),
                password: "somepassword".to_string(),
            }),
        )
        .await
        .unwrap_err();
        // Same error as wrong password — no user enumeration
        assert_eq!(err.0, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_login_totp_user_returns_202() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let auth = register_user(state.clone(), "mfauser", "hunter2hunter2").await;

        // Enrol TOTP for this user
        sakka_db::totp::set_secret(&state.pool, auth.user.id, "JBSWY3DPEHPK3PXP")
            .await
            .unwrap();

        let resp = login(
            State(state.clone()),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(LoginRequest {
                username: "mfauser".to_string(),
                password: "hunter2hunter2".to_string(),
            }),
        )
        .await
        .unwrap()
        .into_response();

        assert_eq!(resp.status(), StatusCode::ACCEPTED);
        let body = axum::body::to_bytes(resp.into_body(), 512).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["needs_totp"], serde_json::json!(true));
        let mfa_token = json["mfa_token"].as_str().unwrap();
        assert!(!mfa_token.is_empty());

        // The MFA token must be stored in state
        assert!(state.mfa_pending.lock().await.contains_key(mfa_token));

        // No session must have been created yet
        assert!(
            sakka_db::sessions::find_for_user(&state.pool, mfa_token)
                .await
                .unwrap()
                .is_none(),
            "session must not be created before TOTP verification"
        );
    }

    // --- logout ---

    #[tokio::test]
    async fn test_logout_invalidates_session() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let auth = register_user(state.clone(), "carol", "password12345").await;
        let token = auth.token.clone();

        // Session must be valid before logout
        assert!(
            sakka_db::sessions::find_for_user(&state.pool, &token)
                .await
                .unwrap()
                .is_some()
        );

        let mut headers = HeaderMap::new();
        headers.insert("authorization", format!("Bearer {token}").parse().unwrap());
        logout(State(state.clone()), headers).await;

        // Session must be gone after logout
        assert!(
            sakka_db::sessions::find_for_user(&state.pool, &token)
                .await
                .unwrap()
                .is_none()
        );
    }

    // --- register ---

    #[tokio::test]
    async fn test_register_bootstrap_first_user_becomes_admin() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // registration_open is 'false' by default — bootstrap must bypass it

        let resp = register(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(RegisterRequest {
                username: "first_admin".to_string(),
                password: "password12345".to_string(),
                invitation_token: None,
                setup_token: None,
                email: None,
            }),
        )
        .await
        .unwrap();
        let auth = auth_response_from(resp).await;
        assert_eq!(auth.user.username, "first_admin");
        assert_eq!(auth.user.role, "admin");
    }

    #[tokio::test]
    async fn test_register_bootstrap_rejects_non_localhost() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // No users yet — bootstrap mode. Non-loopback IP must be rejected.
        let err = register(
            State(state),
            Extension(crate::api::ClientIp(Some("203.0.113.5".to_string()))),
            Json(RegisterRequest {
                username: "remote_attacker".to_string(),
                password: "password12345".to_string(),
                invitation_token: None,
                setup_token: None,
                email: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_register_bootstrap_requires_setup_token_in_production() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        write_test_config(tmp.path(), false, None);

        let err = register(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(RegisterRequest {
                username: "first_admin".to_string(),
                password: "password12345".to_string(),
                invitation_token: None,
                setup_token: None,
                email: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_register_bootstrap_accepts_valid_setup_token_remotely() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        write_test_config(tmp.path(), false, Some("setup-secret-token"));

        let resp = register(
            State(state),
            Extension(crate::api::ClientIp(Some("203.0.113.5".to_string()))),
            Json(RegisterRequest {
                username: "token_admin".to_string(),
                password: "password12345".to_string(),
                invitation_token: None,
                setup_token: Some("setup-secret-token".to_string()),
                email: None,
            }),
        )
        .await
        .unwrap();
        let auth = auth_response_from(resp).await;
        assert_eq!(auth.user.username, "token_admin");
        assert_eq!(auth.user.role, "admin");

        let config = SiteConfig::load(tmp.path()).unwrap();
        assert!(
            config.setup_token_hash.is_none(),
            "setup token must be removed after use"
        );
    }

    #[tokio::test]
    async fn concurrent_bootstrap_requests_create_only_one_admin() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        write_test_config(tmp.path(), false, Some("single-use-setup-token"));

        let request = |state: Arc<AppState>, username: &str| {
            register(
                State(state),
                Extension(crate::api::ClientIp(Some("203.0.113.5".to_string()))),
                Json(RegisterRequest {
                    username: username.to_string(),
                    password: "password12345".to_string(),
                    invitation_token: None,
                    setup_token: Some("single-use-setup-token".to_string()),
                    email: None,
                }),
            )
        };

        let (first, second) = tokio::join!(
            request(state.clone(), "bootstrap-race-a"),
            request(state.clone(), "bootstrap-race-b"),
        );

        assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1);
        let rejected = if let Err(err) = first {
            err
        } else {
            second.unwrap_err()
        };
        assert_eq!(rejected.0, StatusCode::CONFLICT);

        let users = sakka_db::users::list(&state.pool).await.unwrap();
        assert_eq!(users.len(), 1);
        assert_eq!(users[0].role, "admin");
    }

    #[tokio::test]
    async fn test_bootstrap_status_localhost_sees_truth() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // No users — localhost should see needs_setup: true
        let Json(body) = bootstrap_status(
            State(state.clone()),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            HeaderMap::new(),
            Query(BootstrapQuery::default()),
        )
        .await;
        assert!(body.needs_setup);

        // After creating a user — localhost should see needs_setup: false
        register_user(state.clone(), "admin", "adminpass12345").await;
        let Json(body2) = bootstrap_status(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            HeaderMap::new(),
            Query(BootstrapQuery::default()),
        )
        .await;
        assert!(!body2.needs_setup);
    }

    #[tokio::test]
    async fn test_bootstrap_status_remote_always_false() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // No users — but remote callers must not learn this
        let Json(body) = bootstrap_status(
            State(state),
            Extension(crate::api::ClientIp(Some("203.0.113.5".to_string()))),
            HeaderMap::new(),
            Query(BootstrapQuery::default()),
        )
        .await;
        assert!(!body.needs_setup);
    }

    #[tokio::test]
    async fn test_bootstrap_status_requires_valid_setup_token_in_production() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        write_test_config(tmp.path(), false, Some("setup-secret-token"));

        let Json(no_token) = bootstrap_status(
            State(state.clone()),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            HeaderMap::new(),
            Query(BootstrapQuery::default()),
        )
        .await;
        assert!(!no_token.needs_setup);
        let mut headers = HeaderMap::new();
        headers.insert(
            SETUP_TOKEN_HEADER,
            HeaderValue::from_static("setup-secret-token"),
        );

        let Json(valid_token) = bootstrap_status(
            State(state),
            Extension(crate::api::ClientIp(Some("203.0.113.5".to_string()))),
            headers,
            Query(BootstrapQuery::default()),
        )
        .await;
        assert!(valid_token.needs_setup);
    }

    #[tokio::test]
    async fn test_register_when_open() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // Create a first user to get past bootstrap
        register_user(state.clone(), "admin", "adminpass12345").await;
        // registration_open is already set to true by register_user helper

        let resp = register(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(RegisterRequest {
                username: "newuser".to_string(),
                password: "password12345".to_string(),
                invitation_token: None,
                setup_token: None,
                email: None,
            }),
        )
        .await
        .unwrap();
        assert_eq!(auth_response_from(resp).await.user.username, "newuser");
    }

    #[tokio::test]
    async fn test_register_when_closed_no_invitation() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // Create admin to exit bootstrap mode (registration_open stays false)
        let pool = state.pool.clone();
        let ph = hash_password("adminpass12345").unwrap();
        sakka_db::users::create(&pool, "admin", &ph, sakka_db::users::Role::Admin)
            .await
            .unwrap();

        let err = register(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(RegisterRequest {
                username: "hacker".to_string(),
                password: "password12345".to_string(),
                invitation_token: None,
                setup_token: None,
                email: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_register_with_valid_invitation() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let pool = state.pool.clone();

        // Create admin to exit bootstrap
        let ph = hash_password("adminpass12345").unwrap();
        let admin_id = sakka_db::users::create(&pool, "admin", &ph, sakka_db::users::Role::Admin)
            .await
            .unwrap();

        // Create invitation
        let raw_token = "invitation-raw-token-12345";
        let hash = sha256_hex(raw_token);
        sakka_db::invitations::create(
            &pool,
            &sakka_db::invitations::CreateParams {
                token_hash: &hash,
                email: None,
                role: "editor",
                invited_by: Some(admin_id),
                ttl_secs: 3600,
                identity_type: None,
                identity_value: None,
                scope_type: "site",
                scope_value: None,
                max_uses: 1,
                theme: None,
                message: None,
            },
        )
        .await
        .unwrap();

        let resp = register(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(RegisterRequest {
                username: "invited".to_string(),
                password: "password12345".to_string(),
                invitation_token: Some(raw_token.to_string()),
                setup_token: None,
                email: None,
            }),
        )
        .await
        .unwrap();
        assert_eq!(auth_response_from(resp).await.user.role, "editor");

        // Invitation must be consumed
        assert!(
            sakka_db::invitations::find_valid(&pool, &hash)
                .await
                .unwrap()
                .is_none(),
            "invitation must be marked used"
        );
    }

    #[tokio::test]
    async fn test_register_duplicate_username() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        register_user(state.clone(), "taken", "password12345").await;

        let err = register(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(RegisterRequest {
                username: "taken".to_string(),
                password: "anotherpassword".to_string(),
                invitation_token: None,
                setup_token: None,
                email: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn is_unique_violation_classifies_duplicate_username() {
        // The exact error behind the registration 500: a second user INSERT with
        // a taken username. is_unique_violation must classify it, so the handler
        // maps the TOCTOU race to a clean 409 instead of a 500.
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        sakka_db::users::create(
            &state.pool,
            "dupe",
            "$argon2id$hash",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        let err = sakka_db::users::create(
            &state.pool,
            "dupe",
            "$argon2id$hash2",
            sakka_db::users::Role::User,
        )
        .await
        .expect_err("a duplicate username must error");
        assert!(
            sakka_db::is_unique_violation(&err),
            "duplicate-username error must be classified as a unique violation: {err:?}",
        );
    }

    #[tokio::test]
    async fn test_register_password_too_short() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = register(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(RegisterRequest {
                username: "newuser".to_string(),
                password: "short".to_string(),
                invitation_token: None,
                setup_token: None,
                email: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    // --- input validation ---

    #[tokio::test]
    async fn test_register_username_too_short() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let err = register(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(RegisterRequest {
                username: "ab".to_string(),
                password: "password12345".to_string(),
                invitation_token: None,
                setup_token: None,
                email: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_register_username_too_long() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let err = register(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(RegisterRequest {
                username: "a".repeat(65),
                password: "password12345".to_string(),
                invitation_token: None,
                setup_token: None,
                email: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_register_username_invalid_chars() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // Unicode lookalike (Cyrillic 'а') must be rejected.
        for bad in &["us er", "us@er", "us/er", "аdmin", "us\0er"] {
            let err = register(
                State(state.clone()),
                Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
                Json(RegisterRequest {
                    username: bad.to_string(),
                    password: "password12345".to_string(),
                    invitation_token: None,
                    setup_token: None,
                    email: None,
                }),
            )
            .await
            .unwrap_err();
            assert_eq!(
                err.0,
                StatusCode::BAD_REQUEST,
                "expected rejection of '{bad}'"
            );
        }
    }

    #[tokio::test]
    async fn test_register_password_too_long() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // 257 chars — one over the 256-char limit.
        let err = register(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(RegisterRequest {
                username: "newuser".to_string(),
                password: "p".repeat(257),
                invitation_token: None,
                setup_token: None,
                email: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    // --- lsp_ticket ---

    #[tokio::test]
    async fn test_lsp_ticket_issued_and_single_use() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // First-registered user becomes bootstrap admin — admin passes the gate.
        let auth = register_user(state.clone(), "tick-user", "password12345").await;

        let auth_user = AuthUser {
            id: auth.user.id,
            username: auth.user.username.clone(),
            role: auth.user.role.clone(),
        };

        // Issue a ticket (admin gate; space slug must be valid but need not exist in DB for admin)
        let resp = lsp_ticket(
            State(state.clone()),
            Extension(auth_user),
            Json(LspTicketRequest {
                space: "alpha".into(),
            }),
        )
        .await;
        let resp = resp.into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), 1024).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let ticket = json["ticket"].as_str().unwrap().to_string();
        assert!(!ticket.is_empty());

        // Ticket must be in the store
        let hash = sha256_hex(&ticket);
        assert!(state.lsp_tickets.lock().await.contains_key(&hash));

        // Simulate ticket redemption (as lsp_ws_handler does it)
        let redeemed = {
            let mut tickets = state.lsp_tickets.lock().await;
            let now = std::time::Instant::now();
            match tickets.get(&hash).cloned() {
                Some(t) if t.expiry > now => {
                    tickets.remove(&hash);
                    true
                }
                _ => false,
            }
        };
        assert!(redeemed, "ticket must be redeemable");

        // After redemption the ticket must be gone (single-use)
        assert!(!state.lsp_tickets.lock().await.contains_key(&hash));
    }

    // --- lsp_ticket gate: per-space write role ────────────────────────────────

    /// Seed a plain `user`-role account and grant it the given per-space role.
    /// Returns an `AuthUser` ready to pass as an `Extension` to handlers.
    async fn make_user_with_space_role(
        pool: &sakka_db::Pool,
        username: &str,
        space: &str,
        role: &str,
    ) -> AuthUser {
        let uid = sakka_db::users::create(
            pool,
            username,
            "$argon2id$dummy_hash",
            sakka_db::users::Role::User,
        )
        .await
        .expect("create user");
        sakka_db::permissions::set(pool, uid, space, role)
            .await
            .expect("set space role");
        AuthUser {
            id: uid,
            username: username.to_string(),
            role: "user".to_string(),
        }
    }

    #[tokio::test]
    async fn lsp_ticket_requires_write_role_in_the_named_space() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // A reader-only user in space "alpha".
        let reader = make_user_with_space_role(&state.pool, "rita", "alpha", "reader").await;
        let resp = lsp_ticket(
            State(state.clone()),
            Extension(reader),
            Json(LspTicketRequest {
                space: "alpha".into(),
            }),
        )
        .await;
        assert!(
            matches!(resp, Err(ref e) if e.status() == StatusCode::FORBIDDEN),
            "reader must be refused a ticket for the space"
        );

        // An author in "alpha" gets a ticket, and it records the space.
        let author = make_user_with_space_role(&state.pool, "amy", "alpha", "author").await;
        let resp = lsp_ticket(
            State(state.clone()),
            Extension(author),
            Json(LspTicketRequest {
                space: "alpha".into(),
            }),
        )
        .await
        .expect("author gets a ticket")
        .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let tickets = state.lsp_tickets.lock().await;
        assert!(
            tickets.values().any(|t| t.space == "alpha"),
            "ticket records the space"
        );
    }

    // --- LSP auth: regression tests for the session-token bypass ───────────
    //
    // Background: `/api/lsp` previously accepted any valid user session token
    // as a credential, bypassing the `require_admin` gate enforced
    // by `/api/auth/lsp-ticket`. A low-privilege viewer with a session could
    // open an LSP WebSocket and drive tinymist (read+write) over the project
    // directory. Fix: `authenticate_lsp_token` accepts only LSP tickets and
    // the operator-level API token.

    /// Build a state whose `api_token_hash` is set, so the LSP auth check
    /// does not short-circuit through the dev-mode no-auth branch.
    async fn make_state_with_auth(tmp: &std::path::Path) -> Arc<AppState> {
        let state = make_state(tmp).await;
        // SAFETY: we mutate the Arc'd state once during setup, before any
        // other tasks share it. Use Arc::get_mut for clarity.
        let mut state = state;
        Arc::get_mut(&mut state)
            .expect("unique handle during setup")
            .api_token_hash = Some("$2b$04$abcdefghijklmnopqrstuv".to_string()); // bogus token — verify_password rejects it (not argon2id)
        state
    }

    #[tokio::test]
    async fn test_lsp_auth_rejects_raw_session_token() {
        let tmp = TempDir::new().unwrap();
        let state = make_state_with_auth(tmp.path()).await;
        let auth = register_user(state.clone(), "viewer", "password12345").await;
        let session_token = auth.token.clone();

        // Sanity: the session is real and resolves to a user.
        let uid = sakka_db::sessions::find_for_user(&state.pool, &session_token)
            .await
            .unwrap();
        assert_eq!(
            uid,
            Some(auth.user.id),
            "session must be valid for this regression to be meaningful"
        );

        // Regression: the LSP handler must NOT accept a raw session token.
        let ok = crate::api::lsp::authenticate_lsp_token(&state, &session_token).await;
        assert!(
            ok.is_none(),
            "LSP must reject raw session tokens — only tickets and the API token are valid"
        );

        // And the session must still be valid afterward (not consumed).
        let uid = sakka_db::sessions::find_for_user(&state.pool, &session_token)
            .await
            .unwrap();
        assert_eq!(
            uid,
            Some(auth.user.id),
            "rejected auth must not consume the session"
        );
    }

    #[tokio::test]
    async fn test_lsp_auth_accepts_ticket_and_consumes_it() {
        let tmp = TempDir::new().unwrap();
        let state = make_state_with_auth(tmp.path()).await;

        // Issue a ticket as an admin (first-registered user is bootstrap admin).
        let auth = register_user(state.clone(), "admin", "password12345").await;
        let auth_user = AuthUser {
            id: auth.user.id,
            username: auth.user.username.clone(),
            role: auth.user.role.clone(),
        };
        let resp = lsp_ticket(
            State(state.clone()),
            Extension(auth_user),
            Json(LspTicketRequest {
                space: "alpha".into(),
            }),
        )
        .await
        .into_response();
        let body = axum::body::to_bytes(resp.into_body(), 1024).await.unwrap();
        let ticket = serde_json::from_slice::<serde_json::Value>(&body).unwrap()["ticket"]
            .as_str()
            .unwrap()
            .to_string();

        // First use accepts and must return the correct Space variant.
        match crate::api::lsp::authenticate_lsp_token(&state, &ticket).await {
            Some(crate::api::lsp::LspAuth::Space(s)) => assert_eq!(s, "alpha"),
            other => panic!("expected Space(alpha), got {:?}", other),
        }
        // Second use rejects (single-use).
        assert!(
            crate::api::lsp::authenticate_lsp_token(&state, &ticket)
                .await
                .is_none(),
            "ticket must be consumed on first use — replay must fail",
        );
    }

    #[tokio::test]
    async fn test_lsp_auth_rejects_garbage_token() {
        let tmp = TempDir::new().unwrap();
        let state = make_state_with_auth(tmp.path()).await;
        assert!(
            crate::api::lsp::authenticate_lsp_token(&state, "not-a-real-token")
                .await
                .is_none()
        );
        assert!(
            crate::api::lsp::authenticate_lsp_token(&state, "")
                .await
                .is_none()
        );
    }

    // --- me ---

    #[tokio::test]
    async fn test_me_returns_current_user() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let auth = register_user(state.clone(), "diana", "password12345").await;

        let auth_user = AuthUser {
            id: auth.user.id,
            username: auth.user.username.clone(),
            role: auth.user.role.clone(),
        };

        let resp = me(State(state), Extension(auth_user)).await.unwrap();
        assert_eq!(resp.0.username, "diana");
        assert_eq!(resp.0.id, auth.user.id);
    }

    // ── Scalability regression tests ────────────────────────────────────

    /// Scalability regression: auth state maps (mfa_pending, lsp_tickets)
    /// accept unlimited entries — there is no MAX_ENTRIES cap.
    ///
    /// An attacker spamming login attempts for TOTP-enrolled users can
    /// accumulate thousands of mfa_pending entries (each ~80 bytes)
    /// between 10-minute cleanup cycles. Same for lsp_tickets.
    ///
    /// After fix: maps will reject new entries when at capacity, matching
    /// the pattern already used by preview_store (MAX_ENTRIES = 50).
    #[tokio::test]
    async fn scalability_auth_state_maps_have_no_size_limit() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // Insert 500 entries into mfa_pending — no rejection
        {
            let mut map = state.mfa_pending.lock().await;
            for i in 0..500 {
                map.insert(format!("token_{i}"), (i, std::time::Instant::now()));
            }
            assert_eq!(
                map.len(),
                500,
                "mfa_pending accepts unlimited entries — no cap"
            );
        }

        // Insert 500 entries into lsp_tickets — no rejection
        {
            let mut tickets = state.lsp_tickets.lock().await;
            for i in 0..500 {
                tickets.insert(
                    format!("ticket_{i}"),
                    crate::api::lsp::LspTicket {
                        expiry: std::time::Instant::now(),
                        space: format!("space-{i}"),
                    },
                );
            }
            assert_eq!(
                tickets.len(),
                500,
                "lsp_tickets accepts unlimited entries — no cap"
            );
        }
    }

    /// Scalability regression: session authentication requires 2 DB
    /// round-trips on every request — `find_for_user` (token → user_id)
    /// then `find_by_id` (user_id → user record). There is no in-memory
    /// session cache.
    ///
    /// This test creates a session, validates it works, then proves a
    /// second validation also hits the DB (immediate mutation visibility,
    /// no stale-read window from caching).
    ///
    /// After fix: a SessionCache will serve repeated lookups from memory,
    /// with TTL-based expiry and explicit invalidation on logout/role
    /// change.
    #[tokio::test]
    async fn scalability_session_auth_hits_db_every_request() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let auth = register_user(state.clone(), "eve", "password12345").await;

        // Session works — 2 DB queries
        let uid = sakka_db::sessions::find_for_user(&state.pool, &auth.token)
            .await
            .unwrap();
        assert_eq!(uid, Some(auth.user.id));

        // Delete the session from DB
        sakka_db::sessions::delete(&state.pool, &auth.token)
            .await
            .unwrap();

        // Immediately invisible — proves no cache (a cache would still
        // return the session until TTL expiry)
        let uid = sakka_db::sessions::find_for_user(&state.pool, &auth.token)
            .await
            .unwrap();
        assert_eq!(
            uid, None,
            "deleted session must be immediately invisible — no cache"
        );
    }

    // --- MAC enforcement ---

    #[tokio::test]
    async fn test_mac_denies_wan_admin() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        register_user(state.clone(), "admin", "password12345").await;

        let config = sakka_auth::mac::MacConfig {
            roles: std::collections::HashMap::from([(
                "admin".to_string(),
                sakka_auth::mac::ZonePolicies {
                    wan: sakka_auth::mac::ZonePolicy {
                        allowed: false,
                        mfa: sakka_auth::mac::MfaRequirement::Optional,
                    },
                    ..Default::default()
                },
            )]),
            users: std::collections::HashMap::new(),
        };
        sakka_db::mac::save_config(&state.pool, &config)
            .await
            .unwrap();

        let err = login(
            State(state),
            Extension(crate::api::ClientIp(Some("8.8.8.8".to_string()))),
            Json(LoginRequest {
                username: "admin".to_string(),
                password: "password12345".to_string(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_mac_requires_mfa_not_enrolled() {
        // MFA required on WAN but not enrolled — hard block.
        // Initial setup must happen via localhost where MFA is Exempt.
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        register_user(state.clone(), "admin", "password12345").await;

        let config = sakka_auth::mac::MacConfig {
            roles: std::collections::HashMap::from([(
                "admin".to_string(),
                sakka_auth::mac::ZonePolicies {
                    wan: sakka_auth::mac::ZonePolicy {
                        allowed: true,
                        mfa: sakka_auth::mac::MfaRequirement::Required,
                    },
                    ..Default::default()
                },
            )]),
            users: std::collections::HashMap::new(),
        };
        sakka_db::mac::save_config(&state.pool, &config)
            .await
            .unwrap();

        let err = login(
            State(state),
            Extension(crate::api::ClientIp(Some("8.8.8.8".to_string()))),
            Json(LoginRequest {
                username: "admin".to_string(),
                password: "password12345".to_string(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_mac_default_allows_localhost() {
        // Default MAC + admin from localhost — should succeed (no MFA needed).
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        register_user(state.clone(), "admin", "password12345").await;

        let resp = login(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(LoginRequest {
                username: "admin".to_string(),
                password: "password12345".to_string(),
            }),
        )
        .await;
        assert!(resp.is_ok(), "default MAC should allow localhost logins");
    }

    #[tokio::test]
    async fn test_mac_default_blocks_admin_wan_without_mfa() {
        // Default MAC upgrades admin to MFA Required — WAN without MFA is blocked.
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        register_user(state.clone(), "admin", "password12345").await;

        let err = login(
            State(state),
            Extension(crate::api::ClientIp(Some("8.8.8.8".to_string()))),
            Json(LoginRequest {
                username: "admin".to_string(),
                password: "password12345".to_string(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_mac_admin_wan_with_mfa_gets_202() {
        // Admin + WAN + MFA enrolled — should get 202 (TOTP challenge), not 403.
        // This proves WAN access works when MFA is properly set up.
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        register_user(state.clone(), "admin", "password12345").await;

        // Enroll TOTP for admin (user_id = 1)
        sakka_db::totp::set_secret(&state.pool, 1, "JBSWY3DPEHPK3PXP")
            .await
            .unwrap();

        let resp = login(
            State(state),
            Extension(crate::api::ClientIp(Some("8.8.8.8".to_string()))),
            Json(LoginRequest {
                username: "admin".to_string(),
                password: "password12345".to_string(),
            }),
        )
        .await
        .unwrap();
        // 202 = MFA challenge issued (not 200, not 403)
        assert_eq!(resp.status(), StatusCode::ACCEPTED);
    }

    #[tokio::test]
    async fn test_mac_admin_wan_exempt_is_floored_to_required() {
        // An admin setting MFA to Exempt on WAN does NOT get an override: the
        // admin-WAN MFA floor forces Required, so a non-enrolled admin is hard-
        // blocked over the WAN despite the Exempt policy. (Enrolment happens over
        // localhost, where the floor lifts.) This is the "never weaken" invariant.
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        register_user(state.clone(), "admin", "password12345").await;

        let config = sakka_auth::mac::MacConfig {
            roles: std::collections::HashMap::from([(
                "admin".to_string(),
                sakka_auth::mac::ZonePolicies {
                    wan: sakka_auth::mac::ZonePolicy {
                        allowed: true,
                        mfa: sakka_auth::mac::MfaRequirement::Exempt,
                    },
                    ..Default::default()
                },
            )]),
            users: std::collections::HashMap::new(),
        };
        sakka_db::mac::save_config(&state.pool, &config)
            .await
            .unwrap();

        let err = login(
            State(state),
            Extension(crate::api::ClientIp(Some("8.8.8.8".to_string()))),
            Json(LoginRequest {
                username: "admin".to_string(),
                password: "password12345".to_string(),
            }),
        )
        .await
        .expect_err("admin+WAN+Exempt must be floored to Required and blocked without TOTP");
        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_mac_non_admin_wan_no_mfa_allowed() {
        // Non-admin (author) + WAN + no MFA — should succeed.
        // Only admin role gets the MFA upgrade.
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // First user is admin
        register_user(state.clone(), "admin", "password12345").await;
        // Second user is author (default for non-first)
        register_user(state.clone(), "writer", "password12345").await;

        let resp = login(
            State(state),
            Extension(crate::api::ClientIp(Some("8.8.8.8".to_string()))),
            Json(LoginRequest {
                username: "writer".to_string(),
                password: "password12345".to_string(),
            }),
        )
        .await
        .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    // --- Security regression tests ---

    /// The hardcoded default "sakka-default-share-secret" that was
    /// publicly visible in the source code must never be accepted.
    /// This is a compile-time check: grep for the string in production code.
    #[test]
    fn security_share_secret_hardcoded_default_removed() {
        // The old fallback was: .unwrap_or("sakka-default-share-secret")
        // Verify it no longer exists in the cookie/share token code paths
        let source = include_str!("post_access_handler.rs");
        assert!(
            !source.contains("sakka-default-share-secret"),
            "post_access_handler.rs must not contain the hardcoded default share secret"
        );
        let source = include_str!("posts.rs");
        assert!(
            !source.contains(r#"unwrap_or("sakka-default-share-secret")"#),
            "posts.rs must not use the hardcoded default share secret as a fallback"
        );
    }

    /// Login response must set a HttpOnly session cookie.
    #[tokio::test]
    async fn security_login_sets_session_cookie() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let _auth = register_user(state.clone(), "cookie_user", "password12345").await;

        let resp = login(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(LoginRequest {
                username: "cookie_user".to_string(),
                password: "password12345".to_string(),
            }),
        )
        .await
        .unwrap();

        let cookie = resp
            .headers()
            .get("set-cookie")
            .expect("login response must include Set-Cookie header")
            .to_str()
            .unwrap();
        assert!(
            cookie.starts_with("sakka_session="),
            "cookie must be named sakka_session"
        );
        assert!(cookie.contains("HttpOnly"), "cookie must be HttpOnly");
        assert!(
            cookie.contains("SameSite=Strict"),
            "cookie must be SameSite=Strict"
        );
        assert!(cookie.contains("Path=/"), "cookie must be scoped to /");
    }

    /// Logout must clear the session cookie with Max-Age=0.
    #[tokio::test]
    async fn security_logout_clears_cookie() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let auth = register_user(state.clone(), "logout_user", "password12345").await;

        // Logout via cookie (not Bearer) to test the new path
        let mut headers = HeaderMap::new();
        headers.insert(
            "cookie",
            format!("sakka_session={}", auth.token).parse().unwrap(),
        );
        let resp = logout(State(state.clone()), headers).await.into_response();

        let cookie = resp
            .headers()
            .get("set-cookie")
            .expect("logout must include Set-Cookie header to clear cookie")
            .to_str()
            .unwrap();
        assert!(
            cookie.contains("Max-Age=0"),
            "logout cookie must expire immediately"
        );

        // Session must actually be deleted from DB
        assert!(
            sakka_db::sessions::find_for_user(&state.pool, &auth.token)
                .await
                .unwrap()
                .is_none(),
            "session must be deleted from DB after cookie-based logout"
        );
    }

    /// Login backoff max delay must be >= 300s to limit brute-force velocity.
    #[test]
    fn security_backoff_max_delay_is_sufficient() {
        assert!(
            crate::serve::BACKOFF_MAX_DELAY_SECS >= 300,
            "backoff max delay must be at least 300s"
        );
    }

    mod proptests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn validate_username_never_panics(s in "\\PC*") {
                let _ = validate_username(&s);
            }

            #[test]
            fn validate_password_never_panics(s in "\\PC*") {
                let _ = validate_password(&s);
            }

            #[test]
            fn valid_usernames_accepted(s in "[a-zA-Z0-9_-]{3,64}") {
                prop_assert!(validate_username(&s).is_ok());
            }

            #[test]
            fn short_usernames_rejected(s in ".{0,2}") {
                prop_assert!(validate_username(&s).is_err());
            }

            #[test]
            fn valid_passwords_accepted(s in "[a-zA-Z0-9!@#$%]{8,72}") {
                prop_assert!(validate_password(&s).is_ok());
            }

            #[test]
            fn short_passwords_rejected(s in "[a-zA-Z0-9]{0,7}") {
                prop_assert!(validate_password(&s).is_err());
            }
        }
    }

    // --- Task 11: space-scoped invite grants per-space role + redemption audit ---

    /// Register a user via an optional invitation token and return the
    /// AuthResponse. Uses loopback IP and assumes a first user has already been
    /// created (so bootstrap mode is off). If no admin exists yet (user_count=0),
    /// the caller is responsible for setting up state correctly.
    async fn register_with_invite(
        state: Arc<AppState>,
        username: &str,
        invitation_token: Option<&str>,
    ) -> Result<axum::response::Response, ApiError> {
        register(
            State(state),
            Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
            Json(RegisterRequest {
                username: username.to_string(),
                password: "password12345".to_string(),
                invitation_token: invitation_token.map(str::to_string),
                setup_token: None,
                email: None,
            }),
        )
        .await
    }

    #[tokio::test]
    async fn space_scoped_invite_grants_per_space_role_and_logs_redemption() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let pool = state.pool.clone();

        // Create an admin so we are out of bootstrap mode.
        let ph = hash_password("adminpass12345").unwrap();
        sakka_db::users::create(&pool, "admin", &ph, sakka_db::users::Role::Admin)
            .await
            .unwrap();

        // A space-scoped invite for "tech" at role "author" (created directly).
        let raw = "redeem-raw-token-abc";
        let hash = sha256_hex(raw);
        sakka_db::invitations::create(
            &pool,
            &sakka_db::invitations::CreateParams {
                token_hash: &hash,
                email: None,
                role: "author",
                invited_by: None,
                ttl_secs: 3600,
                identity_type: None,
                identity_value: None,
                scope_type: "space",
                scope_value: Some("tech"),
                max_uses: 1,
                theme: None,
                message: None,
            },
        )
        .await
        .unwrap();

        // Register a new user redeeming that invite.
        let resp = register_with_invite(state.clone(), "newjoiner", Some(raw))
            .await
            .expect("registration with a valid space invite succeeds");
        let body = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let auth: AuthResponse = serde_json::from_slice(&body).unwrap();
        let new_user_id = auth.user.id;

        // 1. Per-space role granted from the invite scope.
        let perm = sakka_db::permissions::get(&pool, new_user_id, "tech")
            .await
            .unwrap()
            .expect("a per-space row must be granted");
        assert_eq!(perm.role, "author");

        // 2. Redemption recorded with the redeemer identity.
        let redemptions = sakka_db::invitations::list_redemptions(&pool, &hash)
            .await
            .unwrap();
        assert_eq!(redemptions.len(), 1);
        assert_eq!(redemptions[0].user_id, new_user_id);

        // 3. An invite.redeem audit row links creator-invite-redeemer.
        let audit = sakka_db::audit::list(&pool, 20, 0).await.unwrap();
        assert!(
            audit
                .iter()
                .any(|r| r.action == sakka_db::audit::actions::INVITE_REDEEM
                    && r.user_id == Some(new_user_id)
                    && r.resource_id.as_deref() == Some(hash.as_str())),
            "an invite.redeem audit row must link the redeemer to the invite"
        );
    }

    #[tokio::test]
    async fn non_space_invite_does_not_create_stray_space_grant() {
        // A site-scoped invite must NOT create any space_permissions row.
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let pool = state.pool.clone();

        // Create admin to exit bootstrap mode.
        let ph = hash_password("adminpass12345").unwrap();
        sakka_db::users::create(&pool, "admin", &ph, sakka_db::users::Role::Admin)
            .await
            .unwrap();

        let raw = "site-invite-token-xyz";
        let hash = sha256_hex(raw);
        sakka_db::invitations::create(
            &pool,
            &sakka_db::invitations::CreateParams {
                token_hash: &hash,
                email: None,
                role: "editor",
                invited_by: None,
                ttl_secs: 3600,
                identity_type: None,
                identity_value: None,
                scope_type: "site",
                scope_value: None,
                max_uses: 1,
                theme: None,
                message: None,
            },
        )
        .await
        .unwrap();

        let resp = register_with_invite(state.clone(), "sitejoiner", Some(raw))
            .await
            .expect("registration with a site invite succeeds");
        let body = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let auth: AuthResponse = serde_json::from_slice(&body).unwrap();
        let new_user_id = auth.user.id;

        // No stray space grant.
        let perms = sakka_db::permissions::list_for_user(&pool, new_user_id)
            .await
            .unwrap();
        assert!(
            perms.is_empty(),
            "site-scoped invite must not create any space_permissions row; got: {perms:?}"
        );
    }

    #[tokio::test]
    async fn concurrent_registrations_cannot_redeem_one_invitation_twice() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let pool = state.pool.clone();

        let ph = hash_password("adminpass12345").unwrap();
        sakka_db::users::create(&pool, "admin", &ph, sakka_db::users::Role::Admin)
            .await
            .unwrap();

        let raw = "single-use-race-token";
        let hash = sha256_hex(raw);
        sakka_db::invitations::create(
            &pool,
            &sakka_db::invitations::CreateParams {
                token_hash: &hash,
                email: None,
                role: "admin",
                invited_by: None,
                ttl_secs: 3600,
                identity_type: None,
                identity_value: None,
                scope_type: "site",
                scope_value: None,
                max_uses: 1,
                theme: None,
                message: None,
            },
        )
        .await
        .unwrap();

        let (first, second) = tokio::join!(
            register_with_invite(state.clone(), "race-admin-a", Some(raw)),
            register_with_invite(state.clone(), "race-admin-b", Some(raw)),
        );

        assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1);
        let rejected = if let Err(err) = first {
            err
        } else {
            second.unwrap_err()
        };
        assert_eq!(rejected.0, StatusCode::FORBIDDEN);

        let users = sakka_db::users::list(&pool).await.unwrap();
        let race_admins = users
            .iter()
            .filter(|user| matches!(user.username.as_str(), "race-admin-a" | "race-admin-b"))
            .collect::<Vec<_>>();
        assert_eq!(race_admins.len(), 1);
        assert_eq!(race_admins[0].role, "admin");

        let invitation = sakka_db::invitations::find_by_token_hash(&pool, &hash)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(invitation.use_count, 1);
        let redemptions = sakka_db::invitations::list_redemptions(&pool, &hash)
            .await
            .unwrap();
        assert_eq!(redemptions.len(), 1);
        assert_eq!(redemptions[0].user_id, race_admins[0].id);
    }

    // --- page_bg_effect resolution ──────────────────────────────────────────

    fn write_starfield_theme(themes: &std::path::Path) {
        let t = themes.join("cosmos");
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(
            t.join("theme.toml"),
            "name = \"Cosmos\"\n\n[background]\neffect = \"starfield\"\nstars = 600\n",
        )
        .unwrap();
    }

    /// Assigning the `login` scope → a theme whose manifest ships
    /// `[background] effect = "starfield"` must surface that effect in the
    /// `auth_theme` envelope.
    #[tokio::test]
    async fn auth_theme_uses_assigned_theme_for_login() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        write_starfield_theme(&themes);
        let pool = sakka_db::test_support::pool().await;

        // Explicitly assign the cosmos theme to the login scope.
        sakka_db::theme_assignments::set(&pool, "login", "cosmos")
            .await
            .unwrap();

        let env = auth_theme(&pool, &themes, "login").await;
        assert_eq!(env.theme, "cosmos");
        assert_eq!(
            env.effect
                .as_ref()
                .and_then(|v| v.get("effect"))
                .and_then(|v| v.as_str()),
            Some("starfield"),
            "cosmos ships effect = starfield",
        );
    }

    /// When there is no `login` assignment but `default` points to the cosmos
    /// theme, `auth_theme("login")` must fall back to cosmos and surface the
    /// starfield background.
    #[tokio::test]
    async fn auth_theme_login_falls_back_to_default_theme() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        write_starfield_theme(&themes);
        let pool = sakka_db::test_support::pool().await;

        // No login-specific assignment; default points to cosmos.
        sakka_db::theme_assignments::set(&pool, "default", "cosmos")
            .await
            .unwrap();

        let env = auth_theme(&pool, &themes, "login").await;
        assert_eq!(env.theme, "cosmos");
        assert_eq!(
            env.effect
                .as_ref()
                .and_then(|v| v.get("effect"))
                .and_then(|v| v.as_str()),
            Some("starfield"),
        );
    }
}
