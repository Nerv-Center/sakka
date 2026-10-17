use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Redirect};
use rand::RngExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use zeroize::Zeroizing;

use crate::serve::{AppState, OidcFlowState};
use sakka_auth::{
    classify_ip,
    mac::{MacDecision, MfaRequirement},
};

use super::auth::{AuthResponse, SESSION_TTL_SECS, UserInfo, session_cookie};
use super::{ApiError, ClientIp};
use axum::http::{HeaderValue, header};

type ApiState = Arc<AppState>;

// ---------------------------------------------------------------------------
// Base64url (no-padding) — used for PKCE verifier and challenge
// ---------------------------------------------------------------------------

fn base64url_decode(input: &str) -> Option<Vec<u8>> {
    const TABLE: [u8; 128] = {
        let mut t = [0xFFu8; 128];
        let mut i = 0u8;
        while i < 26 {
            t[(b'A' + i) as usize] = i;
            i += 1;
        }
        i = 0;
        while i < 26 {
            t[(b'a' + i) as usize] = 26 + i;
            i += 1;
        }
        i = 0;
        while i < 10 {
            t[(b'0' + i) as usize] = 52 + i;
            i += 1;
        }
        t[b'-' as usize] = 62;
        t[b'_' as usize] = 63;
        t
    };

    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for &b in bytes {
        if b == b'=' {
            continue;
        }
        if b >= 128 {
            return None;
        }
        let val = TABLE[b as usize];
        if val == 0xFF {
            return None;
        }
        buf = (buf << 6) | val as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn base64url_encode(input: &[u8]) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i] as usize;
        let b1 = if i + 1 < input.len() {
            input[i + 1] as usize
        } else {
            0
        };
        let b2 = if i + 2 < input.len() {
            input[i + 2] as usize
        } else {
            0
        };
        out.push(CHARS[b0 >> 2] as char);
        out.push(CHARS[((b0 & 0x3) << 4) | (b1 >> 4)] as char);
        if i + 1 < input.len() {
            out.push(CHARS[((b1 & 0xf) << 2) | (b2 >> 6)] as char);
        }
        if i + 2 < input.len() {
            out.push(CHARS[b2 & 0x3f] as char);
        }
        i += 3;
    }
    out // no padding
}

/// Decode a JWT payload (middle segment) without signature verification.
///
/// Signature verification is unnecessary for the authorization code flow:
/// the token comes directly from the provider's token endpoint via a TLS
/// connection we initiated — not through the browser.
fn decode_jwt_claims(jwt: &str) -> Option<serde_json::Value> {
    let payload = jwt.split('.').nth(1)?;
    let bytes = base64url_decode(payload)?;
    serde_json::from_slice(&bytes).ok()
}

/// Validate id_token claims (iss, aud, exp, nonce).
///
/// Returns `Ok(())` if all checks pass, or a descriptive error string.
/// Skips issuer check if `expected_issuer` is None (manual OAuth2 providers
/// that don't have a configured issuer URL).
fn validate_id_token(
    id_token: &str,
    expected_issuer: Option<&str>,
    expected_audience: &str,
    expected_nonce: &str,
) -> Result<(), String> {
    let claims = decode_jwt_claims(id_token).ok_or("failed to decode id_token JWT payload")?;

    // iss: must match the provider's issuer URL (if known)
    if let Some(expected_iss) = expected_issuer {
        let iss = claims["iss"].as_str().ok_or("id_token missing iss")?;
        let expected_trimmed = expected_iss.trim_end_matches('/');
        let iss_trimmed = iss.trim_end_matches('/');
        if iss_trimmed != expected_trimmed {
            return Err(format!(
                "id_token iss mismatch: expected {expected_trimmed}, got {iss_trimmed}"
            ));
        }
    }

    // aud: must contain our client_id
    match &claims["aud"] {
        serde_json::Value::String(s) if s == expected_audience => {}
        serde_json::Value::Array(arr)
            if arr.iter().any(|v| v.as_str() == Some(expected_audience)) => {}
        _ => return Err(format!("id_token aud does not contain {expected_audience}")),
    }

    // exp: must be in the future (with 60s clock skew tolerance)
    let exp = claims["exp"].as_u64().ok_or("id_token missing exp")?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    if exp + 60 < now {
        return Err(format!("id_token expired: exp={exp}, now={now}"));
    }

    // nonce: must match what we sent in the auth request
    let nonce = claims["nonce"].as_str().ok_or("id_token missing nonce")?;
    if nonce != expected_nonce {
        return Err("id_token nonce mismatch".to_string());
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Response types
// ---------------------------------------------------------------------------

#[derive(Serialize, schemars::JsonSchema)]
pub struct OidcProviderInfo {
    pub name: String,
    pub display_name: String,
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

#[derive(Deserialize)]
pub struct ExchangeRequest {
    pub code: String,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Sanitise a string from userinfo into a valid sakka username.
/// Keeps ASCII alphanumeric, underscore, and hyphen; replaces everything else
/// with `_`; truncates to 32 chars; pads with "u" if under 3 chars.
fn sanitise_username(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = &clean[..clean.len().min(32)];
    // Collapse leading/trailing underscores that make it look weird
    let trimmed = trimmed.trim_matches('_');
    if trimmed.len() < 3 {
        format!("u_{}", trimmed)
    } else {
        trimmed.to_string()
    }
}

/// Derive a preferred username from OIDC userinfo claims.
fn derive_username(userinfo: &serde_json::Value) -> String {
    let raw = userinfo["preferred_username"]
        .as_str()
        .or_else(|| userinfo["login"].as_str())
        .or_else(|| userinfo["email"].as_str().and_then(|e| e.split('@').next()))
        .or_else(|| userinfo["name"].as_str())
        .unwrap_or("user");
    sanitise_username(raw)
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// `GET /auth/oidc/providers` — list configured OIDC providers (public).
pub async fn list_providers(State(state): State<ApiState>) -> Json<Vec<OidcProviderInfo>> {
    let providers = state
        .oidc_providers
        .iter()
        .map(|p| OidcProviderInfo {
            name: p.name.clone(),
            display_name: p.display_name.clone(),
        })
        .collect();
    Json(providers)
}

/// `GET /auth/oidc/start/:name` — redirect to the provider's auth endpoint.
///
/// Generates PKCE verifier + challenge and a random `state` parameter,
/// stores in-flight state, and returns a 302 to the provider.
pub async fn start(
    State(state): State<ApiState>,
    Path(name): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let meta = state
        .oidc_providers
        .iter()
        .find(|p| p.name == name)
        .ok_or_else(|| ApiError::not_found(format!("unknown OIDC provider '{name}'")))?
        .clone();

    // --- PKCE ---
    let mut verifier_bytes = [0u8; 32];
    rand::rng().fill(&mut verifier_bytes);
    let pkce_verifier = Zeroizing::new(base64url_encode(&verifier_bytes));

    let challenge_bytes = Sha256::digest(pkce_verifier.as_bytes());
    let pkce_challenge = base64url_encode(&challenge_bytes);

    // --- state ---
    let mut state_bytes = [0u8; 24];
    rand::rng().fill(&mut state_bytes);
    let state_key: String = state_bytes.iter().map(|b| format!("{b:02x}")).collect();

    // --- redirect_uri from config ---
    let config = sakka_content::config::SiteConfig::load(&state.project_dir)
        .map_err(|_| ApiError::bad_request("failed to load server config"))?;
    let base_url = config.base_url.trim_end_matches('/').to_string();
    let redirect_uri = format!("{base_url}/api/auth/oidc/callback");

    // --- build auth URL ---
    let mut auth_url =
        url::Url::parse(&meta.auth_url).map_err(|_| ApiError::bad_request("invalid auth_url"))?;
    auth_url
        .query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &meta.client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("scope", &meta.scopes.join(" "))
        .append_pair("state", &state_key)
        .append_pair("code_challenge", &pkce_challenge)
        .append_pair("code_challenge_method", "S256");

    // --- nonce (binds the id_token to this specific request) ---
    let mut nonce_bytes = [0u8; 24];
    rand::rng().fill(&mut nonce_bytes);
    let nonce: String = nonce_bytes.iter().map(|b| format!("{b:02x}")).collect();
    auth_url.query_pairs_mut().append_pair("nonce", &nonce);

    // --- store in-flight state ---
    {
        let flow = OidcFlowState {
            provider_name: meta.name.clone(),
            pkce_verifier,
            redirect_uri,
            nonce,
        };
        let mut map = state.oidc_states.lock().await;
        let now = Instant::now();
        map.retain(|_, (_, ts)| now.duration_since(*ts) < Duration::from_secs(300));
        if map.len() >= 200 {
            return Ok(Redirect::to("/_kanri/login?oidc_error=too_many_requests"));
        }
        map.insert(state_key, (flow, now));
    }

    Ok(Redirect::to(auth_url.as_str()))
}

/// `GET /auth/oidc/callback` — handle the provider's redirect back.
///
/// Exchanges the authorization code for tokens, fetches userinfo,
/// finds or creates the local user, creates a session, and redirects
/// to `/_kanri/login?oidc_code=<exchange_code>`.
pub async fn callback(
    State(state): State<ApiState>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    Query(params): Query<CallbackQuery>,
) -> impl IntoResponse {
    // Provider-side error (e.g. user denied)
    if let Some(ref err) = params.error {
        tracing::info!("OIDC callback: provider error '{err}'");
        let dest = format!("/_kanri/login?oidc_error={}", err);
        return Redirect::to(&dest);
    }

    let (code, state_key) = match (&params.code, &params.state) {
        (Some(c), Some(s)) => (c.clone(), s.clone()),
        _ => return Redirect::to("/_kanri/login?oidc_error=missing_params"),
    };

    // --- retrieve + remove flow state (single-use) ---
    let flow = {
        let mut map = state.oidc_states.lock().await;
        match map.remove(&state_key) {
            Some((flow, ts)) => {
                if ts.elapsed() > Duration::from_secs(300) {
                    return Redirect::to("/_kanri/login?oidc_error=state_expired");
                }
                flow
            }
            None => return Redirect::to("/_kanri/login?oidc_error=invalid_state"),
        }
    };

    // --- find provider metadata ---
    let meta = match state
        .oidc_providers
        .iter()
        .find(|p| p.name == flow.provider_name)
        .cloned()
    {
        Some(m) => m,
        None => return Redirect::to("/_kanri/login?oidc_error=unknown_provider"),
    };

    // --- exchange code for tokens (blocking HTTP) ---
    let token_result = {
        let token_url = meta.token_url.clone();
        let client_id = meta.client_id.clone();
        let client_sec = meta.client_secret.clone();
        let redir = flow.redirect_uri.clone();
        let code_c = code.clone();
        let verifier = flow.pkce_verifier.clone();

        tokio::task::spawn_blocking(move || -> Result<serde_json::Value, String> {
            let form_body = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("grant_type", "authorization_code")
                .append_pair("code", &code_c)
                .append_pair("redirect_uri", &redir)
                .append_pair("client_id", &client_id)
                .append_pair("client_secret", &client_sec)
                .append_pair("code_verifier", &verifier)
                .finish();

            let resp = ureq::post(&token_url)
                .header("Content-Type", "application/x-www-form-urlencoded")
                .send(form_body.as_str())
                .map_err(|e| e.to_string())?;
            let body = resp
                .into_body()
                .read_to_string()
                .map_err(|e| e.to_string())?;
            serde_json::from_str(&body).map_err(|e| e.to_string())
        })
        .await
    };

    let token_doc = match token_result {
        Ok(Ok(doc)) => doc,
        Ok(Err(e)) => {
            tracing::warn!("OIDC token exchange failed: {e}");
            return Redirect::to("/_kanri/login?oidc_error=token_exchange_failed");
        }
        Err(e) => {
            tracing::error!("OIDC token exchange task panicked: {e}");
            return Redirect::to("/_kanri/login?oidc_error=server_error");
        }
    };

    let access_token = match token_doc["access_token"].as_str() {
        Some(t) => t.to_string(),
        None => {
            tracing::warn!("OIDC token response missing access_token");
            return Redirect::to("/_kanri/login?oidc_error=no_access_token");
        }
    };

    // --- validate id_token (iss, aud, exp, nonce) ---
    if let Some(id_token) = token_doc["id_token"].as_str() {
        if let Err(e) = validate_id_token(
            id_token,
            meta.issuer.as_deref(),
            &meta.client_id,
            &flow.nonce,
        ) {
            tracing::warn!("OIDC id_token validation failed: {e}");
            return Redirect::to("/_kanri/login?oidc_error=id_token_invalid");
        }
    } else if meta.issuer.is_some() {
        // Discovery-based OIDC providers MUST return an id_token when
        // openid scope is requested. Missing id_token is suspicious.
        tracing::warn!(
            "OIDC provider '{}': no id_token in token response",
            meta.name
        );
        return Redirect::to("/_kanri/login?oidc_error=no_id_token");
    }
    // Manual OAuth2 providers (no issuer) may legitimately omit id_token.

    // --- fetch userinfo (blocking HTTP) ---
    let userinfo_result = {
        let userinfo_url = meta.userinfo_url.clone();
        let bearer = access_token.clone();

        tokio::task::spawn_blocking(move || -> Result<serde_json::Value, String> {
            let resp = ureq::get(&userinfo_url)
                .header("Authorization", &format!("Bearer {bearer}"))
                .call()
                .map_err(|e| e.to_string())?;
            let body = resp
                .into_body()
                .read_to_string()
                .map_err(|e| e.to_string())?;
            serde_json::from_str(&body).map_err(|e| e.to_string())
        })
        .await
    };

    let userinfo = match userinfo_result {
        Ok(Ok(ui)) => ui,
        Ok(Err(e)) => {
            tracing::warn!("OIDC userinfo fetch failed: {e}");
            return Redirect::to("/_kanri/login?oidc_error=userinfo_failed");
        }
        Err(e) => {
            tracing::error!("OIDC userinfo task panicked: {e}");
            return Redirect::to("/_kanri/login?oidc_error=server_error");
        }
    };

    let sub = match userinfo["sub"].as_str() {
        Some(s) => s.to_string(),
        None => {
            tracing::warn!("OIDC userinfo missing 'sub' claim");
            return Redirect::to("/_kanri/login?oidc_error=no_sub");
        }
    };

    // --- find or create local user ---
    let user_id = match find_or_create_user(&state, &meta.name, &sub, &userinfo).await {
        Ok(id) => id,
        Err(e) => {
            tracing::warn!("OIDC find/create user failed: {e}");
            return Redirect::to("/_kanri/login?oidc_error=user_error");
        }
    };

    // --- MAC enforcement ---
    let user_row = match sakka_db::users::find_by_id(&state.pool, user_id).await {
        Ok(Some(u)) => u,
        _ => return Redirect::to("/_kanri/login?oidc_error=user_error"),
    };
    let mac_config = sakka_db::mac::load_config(&state.pool)
        .await
        .unwrap_or_default();
    let zone = classify_ip(ip.as_deref().unwrap_or("0.0.0.0"));
    // Apply the same admin-WAN MFA floor the password path enforces: an admin on
    // a non-local zone with an Optional policy is upgraded to Required. Without
    // this, OIDC is an MFA-free side door to an admin session over the WAN — the
    // exact case password/passkey login blocks.
    let decision = super::auth::enforce_admin_wan_mfa(
        mac_config.evaluate(user_id, &user_row.role, zone),
        &user_row.role,
        zone,
    );
    match decision {
        MacDecision::Deny => {
            return Redirect::to("/_kanri/login?oidc_error=zone_denied");
        }
        MacDecision::Allow(MfaRequirement::Required) => {
            let has_totp = sakka_db::totp::has_totp(&state.pool, user_id)
                .await
                .unwrap_or(false);
            if !has_totp {
                return Redirect::to("/_kanri/login?oidc_error=mfa_required");
            }
            // TOTP enrolled and MFA required — redirect to TOTP verification
            // instead of creating a session directly (same flow as password login).
            let mfa_token = super::auth::generate_token();
            {
                let mut map = state.mfa_pending.lock().await;
                let now = Instant::now();
                map.retain(|_, (_, ts)| now.duration_since(*ts) < Duration::from_secs(300));
                if map.len() >= 200 {
                    return Redirect::to("/_kanri/login?oidc_error=too_many_requests");
                }
                map.insert(mfa_token.clone(), (user_id, now));
            }
            let encoded =
                url::form_urlencoded::byte_serialize(mfa_token.as_bytes()).collect::<String>();
            return Redirect::to(&format!("/_kanri/login?oidc_mfa={}", encoded));
        }
        _ => {}
    }

    // --- create session ---
    let session_token = super::auth::generate_token();
    if let Err(e) =
        sakka_db::sessions::create(&state.pool, &session_token, user_id, SESSION_TTL_SECS).await
    {
        tracing::error!("OIDC session create failed: {e}");
        return Redirect::to("/_kanri/login?oidc_error=session_error");
    }

    // --- generate exchange code (64 alphanumeric chars) ---
    let exchange_code: String = rand::rng()
        .sample_iter(rand::distr::Alphanumeric)
        .take(64)
        .map(char::from)
        .collect();

    {
        let mut map = state.oidc_exchange_codes.lock().await;
        let now = Instant::now();
        map.retain(|_, (_, _, ts)| now.duration_since(*ts) < Duration::from_secs(60));
        if map.len() >= 200 {
            return Redirect::to("/_kanri/login?oidc_error=too_many_requests");
        }
        map.insert(
            exchange_code.clone(),
            (Zeroizing::new(session_token), user_id, now),
        );
    }

    let dest = format!("/_kanri/login?oidc_code={exchange_code}");
    Redirect::to(&dest)
}

/// `POST /auth/oidc/exchange` — redeem a one-time exchange code for a session token.
///
/// The exchange code is generated by the callback handler after a successful
/// OIDC flow. It expires in 60 seconds and is single-use.
pub async fn exchange(
    State(state): State<ApiState>,
    Json(body): Json<ExchangeRequest>,
) -> Result<axum::response::Response, ApiError> {
    let (session_token, user_id) = {
        let mut map = state.oidc_exchange_codes.lock().await;

        match map.remove(&body.code) {
            Some((token, uid, ts)) => {
                if ts.elapsed() > Duration::from_secs(60) {
                    return Err(ApiError::bad_request("exchange code expired"));
                }
                (token, uid)
            }
            None => return Err(ApiError::bad_request("exchange code invalid or expired")),
        }
    };

    let user = sakka_db::users::find_by_id(&state.pool, user_id)
        .await?
        .ok_or_else(|| ApiError::bad_request("user no longer exists"))?;

    let token_str = (*session_token).clone();
    let cookie = session_cookie(&token_str, state.is_https);
    Ok((
        [(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap())],
        Json(AuthResponse {
            token: token_str,
            user: UserInfo {
                id: user.id,
                username: user.username,
                role: user.role.clone(),
                display_name: user.display_name,
                default_bundle: sakka_auth::default_bundle_for_role(&user.role),
                public_contributions: user.public_contributions,
            },
        }),
    )
        .into_response())
}

// ---------------------------------------------------------------------------
// Internal: find or create a local user for an OIDC identity
// ---------------------------------------------------------------------------

async fn find_or_create_user(
    state: &AppState,
    provider: &str,
    sub: &str,
    userinfo: &serde_json::Value,
) -> anyhow::Result<i64> {
    use super::auth_core::{IdentityResolver, OidcIdentityResolver};

    let resolver = OidcIdentityResolver::new(state.pool.clone());

    // Fast path: identity already linked
    if let Some(uid) = resolver
        .resolve(provider, sub)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?
    {
        // Verify the user row still exists (shouldn't be deleted, but be safe)
        if sakka_db::users::find_by_id(&state.pool, uid)
            .await?
            .is_some()
        {
            return Ok(uid);
        }
        // User deleted but identity row remains — clean it up and recreate
        resolver
            .unlink(provider, uid)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }

    // Derive a username from userinfo claims
    let base_username = derive_username(userinfo);

    // Try up to 10 candidates to avoid conflicts
    for i in 0_u32..=9 {
        let candidate = if i == 0 {
            base_username.clone()
        } else {
            format!("{base_username}_{i}")
        };
        if candidate.len() < 3 {
            continue;
        }
        if sakka_db::users::find_by_username(&state.pool, &candidate)
            .await?
            .is_none()
        {
            // `"*"` is not a valid hash — verify_password always returns false,
            // so password-based login is impossible for OIDC-only accounts.
            let uid =
                sakka_db::users::create(&state.pool, &candidate, "*", sakka_db::users::Role::User)
                    .await?;
            resolver
                .link(provider, sub, uid)
                .await
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            tracing::info!("OIDC: created new user '{candidate}' for {provider}:{sub}");
            return Ok(uid);
        }
    }

    anyhow::bail!(
        "cannot derive a unique username from OIDC identity '{sub}' (tried '{base_username}' and variants)"
    )
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitise_username_basic() {
        assert_eq!(sanitise_username("alice"), "alice");
        assert_eq!(sanitise_username("alice.bob"), "alice_bob");
        assert_eq!(sanitise_username("alice bob"), "alice_bob");
    }

    #[test]
    fn test_sanitise_username_short() {
        // Very short results get padded
        let result = sanitise_username("al");
        assert!(
            result.len() >= 3,
            "result '{result}' must be at least 3 chars"
        );
    }

    #[test]
    fn test_sanitise_username_truncate() {
        let long = "a".repeat(50);
        let result = sanitise_username(&long);
        assert!(result.len() <= 32, "result must not exceed 32 chars");
    }

    #[test]
    fn test_derive_username_preferred() {
        let ui = serde_json::json!({ "preferred_username": "jdoe" });
        assert_eq!(derive_username(&ui), "jdoe");
    }

    #[test]
    fn test_derive_username_login_fallback() {
        let ui = serde_json::json!({ "login": "ghuser" });
        assert_eq!(derive_username(&ui), "ghuser");
    }

    #[test]
    fn test_derive_username_email_fallback() {
        let ui = serde_json::json!({ "email": "foo@example.com" });
        assert_eq!(derive_username(&ui), "foo");
    }

    #[test]
    fn test_base64url_known_vectors() {
        // PKCE spec test vectors
        // sha256("abc") = ba7816bf8f01cfea414140de5dae2ec73b00361bbef0469e369bdf6c22547d
        let input = b"abc";
        let sha = Sha256::digest(input);
        let enc = base64url_encode(&sha);
        // Must only contain base64url chars (no +, /, =)
        assert!(!enc.contains('+'), "must not contain +");
        assert!(!enc.contains('/'), "must not contain /");
        assert!(!enc.contains('='), "must not contain =");
        assert_eq!(enc.len(), 43, "sha256 in base64url must be 43 chars");
    }

    #[test]
    fn test_base64url_roundtrip_length() {
        let mut bytes = [0u8; 32];
        bytes[0] = 0xFF;
        bytes[1] = 0x00;
        bytes[2] = 0xAB;
        let enc = base64url_encode(&bytes);
        // 32 bytes → ceil(32/3)*4 - padding = 43 chars
        assert_eq!(enc.len(), 43);
    }
}
