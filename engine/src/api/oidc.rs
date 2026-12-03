//! OIDC authorization, browser-bound callbacks, and single-use session exchange.

use std::sync::Arc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Redirect};
use rand::RngExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use zeroize::Zeroizing;

use crate::serve::{AppState, OidcFlowState};
use sakka_auth::mac::{MacDecision, MfaRequirement};

use super::auth::{AuthResponse, SESSION_TTL_SECS, UserInfo, session_cookie};
use super::{ApiError, ClientIp};
use axum::http::{HeaderValue, header};

type ApiState = Arc<AppState>;

mod provision;
use provision::{AccountResolution, find_or_create_user};

// ---------------------------------------------------------------------------
// Browser binding for the OIDC exchange step (login-CSRF / session swap)
// ---------------------------------------------------------------------------

const OIDC_BIND_COOKIE_PREFIX: &str = "sakka_oidc_bind_";
const OIDC_HOST_BIND_COOKIE_PREFIX: &str = "__Host-sakka_oidc_bind_";
const OIDC_FLOW_TTL: Duration = Duration::from_secs(300);
const OIDC_EXCHANGE_TTL: Duration = Duration::from_secs(60);
const MAX_BROWSER_FLOWS: usize = 8;
const MAX_SOURCE_FLOWS: usize = 8;
const MAX_EXCHANGE_CODES_PER_USER: usize = 8;
const MAX_EXCHANGE_CODES: usize = 200;
const OIDC_PROVIDER_TIMEOUT: Duration = Duration::from_secs(5);
/// Discovery runs once at startup, and a provider whose document cannot be
/// read stays unavailable until the next restart, so it gets more time than
/// the calls made during a login.
pub(crate) const OIDC_DISCOVERY_TIMEOUT: Duration = Duration::from_secs(30);

/// A verified provider identity waiting for its browser to redeem the
/// exchange code. The session is admitted at the exchange, from the address
/// that redeems it, so an unredeemed code leaves no session behind.
pub struct OidcExchange {
    pub user_id: i64,
    pub provider: String,
    pub subject: String,
    pub created_at: Instant,
    /// The binding from the originating flow; only that browser redeems.
    pub browser_bind: String,
}

/// Bound both provider calls so a stalled IdP cannot retain a blocking worker
/// for the lifetime of an unauthenticated callback.
fn provider_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(OIDC_PROVIDER_TIMEOUT))
            .timeout_global(Some(OIDC_PROVIDER_TIMEOUT))
            .build();
        ureq::Agent::new_with_config(config)
    })
}

/// Read the body of a provider's discovery document. `timeout` covers the
/// whole call, from the DNS lookup to the end of the body.
pub(crate) fn fetch_discovery_document(
    discovery_url: &str,
    timeout: Duration,
) -> Result<String, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .build()
        .into();
    agent
        .get(discovery_url)
        .call()
        .map_err(|e| e.to_string())?
        .into_body()
        .read_to_string()
        .map_err(|e| e.to_string())
}

/// Every flow gets its own cookie name, so starting another authorization does
/// not overwrite the binding of an earlier tab. The hash identifies the cookie
/// without placing the secret binding itself in its name.
fn oidc_bind_cookie_name(binding: &str, is_https: bool) -> String {
    let digest = Sha256::digest(binding.as_bytes());
    let suffix: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    let prefix = if is_https {
        OIDC_HOST_BIND_COOKIE_PREFIX
    } else {
        OIDC_BIND_COOKIE_PREFIX
    };
    format!("{prefix}{suffix}")
}

fn oidc_bind_cookie(value: &str, is_https: bool, max_age: Duration) -> String {
    let secure = if is_https { "; Secure" } else { "" };
    let path = if is_https { "/" } else { "/api/auth/oidc" };
    format!(
        "{}={}; HttpOnly; SameSite=Lax; Path={}; Max-Age={}{}",
        oidc_bind_cookie_name(value, is_https),
        value,
        path,
        max_age.as_secs(),
        secure
    )
}

/// A separate HttpOnly cookie binds each flow to its starting browser. Check
/// before consuming state or exchange codes so unbound requests cannot burn
/// another browser's authorization or completion code.
pub(crate) fn exchange_binding_ok(
    stored: &str,
    cookie_header: Option<&str>,
    is_https: bool,
) -> bool {
    let expected_name = oidc_bind_cookie_name(stored, is_https);
    cookie_header.is_some_and(|header| {
        header.split(';').any(|pair| {
            pair.trim().split_once('=').is_some_and(|(name, value)| {
                name == expected_name && bool::from(value.as_bytes().ct_eq(stored.as_bytes()))
            })
        })
    })
}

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
        buf = (buf << 6) | u32::from(val);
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

/// Validate id_token claims (iss, aud, exp, nonce, sub).
///
/// Returns the validated subject, or a descriptive error string.
/// Skips issuer check if `expected_issuer` is None (manual OAuth2 providers
/// that don't have a configured issuer URL).
fn validate_id_token(
    id_token: &str,
    expected_issuer: Option<&str>,
    expected_audience: &str,
    expected_nonce: &str,
) -> Result<String, String> {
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
        .map_err(|e| format!("system clock is set before 1970: {e}"))?
        .as_secs();
    if exp.saturating_add(60) < now {
        return Err(format!("id_token expired: exp={exp}, now={now}"));
    }

    // nonce: must match what we sent in the auth request
    let nonce = claims["nonce"].as_str().ok_or("id_token missing nonce")?;
    if nonce != expected_nonce {
        return Err("id_token nonce mismatch".to_string());
    }

    let sub = claims["sub"].as_str().ok_or("id_token missing sub")?;
    Ok(sub.to_owned())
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
    Extension(ClientIp(source_ip)): Extension<ClientIp>,
    headers: axum::http::HeaderMap,
    Path(name): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let meta = state
        .oidc_providers
        .iter()
        .find(|p| p.name == name)
        .ok_or_else(|| ApiError::not_found(format!("unknown OIDC provider '{name}'")))?
        .clone();

    // Abandoned flows expire naturally. Keep their short-lived cookies below
    // browser per-domain limits instead of evicting another tab's live binding.
    let binding_count = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .filter(|(name, _)| {
            name.starts_with(if state.is_https {
                OIDC_HOST_BIND_COOKIE_PREFIX
            } else {
                OIDC_BIND_COOKIE_PREFIX
            })
        })
        .count();
    if binding_count >= MAX_BROWSER_FLOWS {
        return Ok(Redirect::to("/_kanri/login?oidc_error=too_many_requests").into_response());
    }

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
    let config = crate::site_config::load(&state.project_dir)
        .await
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

    // --- browser binding : tie flow + exchange code to this browser ---
    let mut bind_bytes = [0u8; 32];
    rand::rng().fill(&mut bind_bytes);
    let browser_bind = base64url_encode(&bind_bytes);

    // --- store in-flight state ---
    {
        let flow = OidcFlowState {
            provider_name: meta.name.clone(),
            source_ip: source_ip.clone(),
            pkce_verifier,
            redirect_uri,
            nonce,
            browser_bind: browser_bind.clone(),
        };
        let mut map = state.oidc_states.lock().await;
        let now = Instant::now();
        map.retain(|_, (_, ts)| now.duration_since(*ts) < OIDC_FLOW_TTL);
        if map
            .values()
            .filter(|(flow, _)| flow.source_ip == source_ip)
            .count()
            >= MAX_SOURCE_FLOWS
        {
            return Ok(Redirect::to("/_kanri/login?oidc_error=too_many_requests").into_response());
        }
        if map.len() >= 200 {
            // Keep the global memory bound while allowing a fresh source to
            // begin sign-in even if other clients filled every pending slot.
            if let Some(oldest) = map
                .iter()
                .min_by_key(|(_, (_, created_at))| *created_at)
                .map(|(key, _)| key.clone())
            {
                map.remove(&oldest);
            }
        }
        map.insert(state_key, (flow, now));
    }

    // The bind cookie rides along with the redirect to the provider; the
    // same browser then redeems the exchange code (verified in `fn exchange`).
    let bind_cookie = oidc_bind_cookie(
        &browser_bind,
        state.is_https,
        OIDC_FLOW_TTL + OIDC_EXCHANGE_TTL,
    );
    let mut resp = Redirect::to(auth_url.as_str()).into_response();
    resp.headers_mut()
        .insert(header::SET_COOKIE, HeaderValue::from_str(&bind_cookie)?);
    Ok(resp)
}

/// `GET /auth/oidc/callback` — handle the provider's redirect back.
///
/// Exchanges the authorization code for tokens, fetches userinfo,
/// finds or creates the local user, creates a session, and redirects
/// to `/_kanri/login?oidc_code=<exchange_code>`.
pub async fn callback(
    State(state): State<ApiState>,
    Extension(origin): Extension<sakka_db::admission::Origin>,
    headers: axum::http::HeaderMap,
    Query(params): Query<CallbackQuery>,
) -> axum::response::Response {
    let state_key = match &params.state {
        Some(key) if params.code.is_some() || params.error.is_some() => key,
        _ => return Redirect::to("/_kanri/login?oidc_error=missing_params").into_response(),
    };
    let flow = {
        let mut map = state.oidc_states.lock().await;
        match map.get(state_key) {
            Some((_, ts)) if ts.elapsed() >= OIDC_FLOW_TTL => {
                return Redirect::to("/_kanri/login?oidc_error=state_expired").into_response();
            }
            Some((flow, _))
                if !headers
                    .get_all(header::COOKIE)
                    .iter()
                    .filter_map(|value| value.to_str().ok())
                    .any(|value| {
                        exchange_binding_ok(&flow.browser_bind, Some(value), state.is_https)
                    }) =>
            {
                return Redirect::to("/_kanri/login?oidc_error=browser_binding").into_response();
            }
            None => return Redirect::to("/_kanri/login?oidc_error=invalid_state").into_response(),
            _ => {}
        }
        // The binding was checked while holding this lock; only its browser can
        // consume the single-use state, including a provider-side cancellation.
        map.remove(state_key).expect("flow checked under lock").0
    };
    let browser_bind = flow.browser_bind.clone();
    let result = if let Some(error) = params.error {
        tracing::info!("OIDC callback: provider error '{error}'");
        Err(Redirect::to(&format!("/_kanri/login?oidc_error={error}")))
    } else {
        complete_callback(
            &state,
            origin,
            params.code.expect("code checked above"),
            flow,
        )
        .await
    };
    let (redirect, cookie_ttl) = match result {
        Ok(exchange_code) => (
            Redirect::to(&format!("/_kanri/login?oidc_code={exchange_code}")),
            OIDC_EXCHANGE_TTL,
        ),
        Err(redirect) => (redirect, Duration::ZERO),
    };
    let mut response = redirect.into_response();
    // Provider I/O may finish after the initial cookie's lifetime. Renew at the
    // response so the browser gets the full exchange window, or clear on error.
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&oidc_bind_cookie(&browser_bind, state.is_https, cookie_ttl))
            .expect("OIDC bind cookie is a valid header value"),
    );
    response
}

async fn required_mfa_redirect(
    state: &ApiState,
    user: &sakka_db::users::UserRow,
    provider: &str,
    subject: &str,
) -> Redirect {
    let has_totp = sakka_db::totp::has_totp(&state.pool, user.id)
        .await
        .unwrap_or(false);
    if !has_totp {
        return Redirect::to("/_kanri/login?oidc_error=mfa_required");
    }
    // The TOTP redemption path rechecks current credentials, the identity
    // link and network policy.
    let mfa_token = super::auth::issue_mfa_challenge(
        state,
        user.id,
        user.password_hash.clone(),
        sakka_db::admission::FirstFactor::Oidc {
            provider: provider.to_owned(),
            subject: subject.to_owned(),
        },
    )
    .await;
    let encoded = url::form_urlencoded::byte_serialize(mfa_token.as_bytes()).collect::<String>();
    Redirect::to(&format!("/_kanri/login?oidc_mfa={encoded}"))
}

async fn complete_callback(
    state: &ApiState,
    origin: sakka_db::admission::Origin,
    code: String,
    flow: OidcFlowState,
) -> Result<String, Redirect> {
    // --- find provider metadata ---
    let Some(meta) = state
        .oidc_providers
        .iter()
        .find(|p| p.name == flow.provider_name)
        .cloned()
    else {
        return Err(Redirect::to("/_kanri/login?oidc_error=unknown_provider"));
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

            let resp = provider_agent()
                .post(&token_url)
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
            return Err(Redirect::to(
                "/_kanri/login?oidc_error=token_exchange_failed",
            ));
        }
        Err(e) => {
            tracing::error!("OIDC token exchange task panicked: {e}");
            return Err(Redirect::to("/_kanri/login?oidc_error=server_error"));
        }
    };

    let access_token = match token_doc["access_token"].as_str() {
        Some(t) => t.to_string(),
        None => {
            tracing::warn!("OIDC token response missing access_token");
            return Err(Redirect::to("/_kanri/login?oidc_error=no_access_token"));
        }
    };

    // --- validate id_token (iss, aud, exp, nonce, sub) ---
    let id_token_sub = if let Some(id_token) = token_doc["id_token"].as_str() {
        match validate_id_token(
            id_token,
            meta.issuer.as_deref(),
            &meta.client_id,
            &flow.nonce,
        ) {
            Ok(sub) => Some(sub),
            Err(e) => {
                tracing::warn!("OIDC id_token validation failed: {e}");
                return Err(Redirect::to("/_kanri/login?oidc_error=id_token_invalid"));
            }
        }
    } else if meta.issuer.is_some() {
        // Discovery-based OIDC providers MUST return an id_token when
        // openid scope is requested. Missing id_token is suspicious.
        tracing::warn!(
            "OIDC provider '{}': no id_token in token response",
            meta.name
        );
        return Err(Redirect::to("/_kanri/login?oidc_error=no_id_token"));
    } else {
        None
    };
    // Manual OAuth2 providers (no issuer) may legitimately omit id_token.

    // --- fetch userinfo (blocking HTTP) ---
    let userinfo_result = {
        let userinfo_url = meta.userinfo_url.clone();
        let bearer = access_token.clone();

        tokio::task::spawn_blocking(move || -> Result<serde_json::Value, String> {
            let resp = provider_agent()
                .get(&userinfo_url)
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
            return Err(Redirect::to("/_kanri/login?oidc_error=userinfo_failed"));
        }
        Err(e) => {
            tracing::error!("OIDC userinfo task panicked: {e}");
            return Err(Redirect::to("/_kanri/login?oidc_error=server_error"));
        }
    };

    let sub = match userinfo["sub"].as_str() {
        Some(s) => s.to_string(),
        None => {
            tracing::warn!("OIDC userinfo missing 'sub' claim");
            return Err(Redirect::to("/_kanri/login?oidc_error=no_sub"));
        }
    };
    if id_token_sub
        .as_deref()
        .is_some_and(|signed_sub| signed_sub != sub.as_str())
    {
        tracing::warn!("OIDC UserInfo subject differs from ID token subject");
        return Err(Redirect::to("/_kanri/login?oidc_error=subject_mismatch"));
    }

    // Check the role-level login policy before provisioning an unknown
    // identity. A denied callback must not leave behind a local account.
    // Existing accounts are still evaluated below with their user override.
    let mac_config = match sakka_db::mac::load_config(&state.pool).await {
        Ok(config) => config,
        Err(error) => {
            tracing::error!("OIDC MAC policy load failed: {error:#}");
            return Err(Redirect::to("/_kanri/login?oidc_error=server_error"));
        }
    };
    let zone = origin.zone();
    let new_account_roles = sakka_auth::mac::MacConfig {
        roles: mac_config.roles.clone(),
        ..Default::default()
    };
    let new_account_decision = new_account_roles.evaluate(0, "user", zone);
    let may_create_account = matches!(
        new_account_decision,
        MacDecision::Allow(MfaRequirement::Optional | MfaRequirement::Exempt)
    );

    // --- find or create local user ---
    let user_id = match find_or_create_user(
        state,
        &meta.name,
        &sub,
        &userinfo,
        may_create_account,
        origin,
    )
    .await
    {
        Ok(AccountResolution::Existing(id) | AccountResolution::Created(id)) => id,
        Ok(AccountResolution::Refused(refusal)) => {
            use sakka_db::admission::Refusal;
            let error = match refusal {
                Refusal::RegistrationClosed => "registration_closed",
                Refusal::ZoneDenied => "zone_denied",
                Refusal::MfaRequired => "mfa_required",
                Refusal::Blocked => "blocked",
                _ => "user_error",
            };
            return Err(Redirect::to(&format!("/_kanri/login?oidc_error={error}")));
        }
        Ok(AccountResolution::PreflightRefused) => {
            let reason = match new_account_decision {
                MacDecision::Deny => "/_kanri/login?oidc_error=zone_denied",
                MacDecision::Allow(MfaRequirement::Required) => {
                    "/_kanri/login?oidc_error=mfa_required"
                }
                _ => unreachable!("a permitted new account was refused"),
            };
            return Err(Redirect::to(reason));
        }
        Err(e) => {
            tracing::warn!("OIDC find/create user failed: {e}");
            return Err(Redirect::to("/_kanri/login?oidc_error=user_error"));
        }
    };

    // --- MAC enforcement ---
    let Ok(Some(user_row)) = sakka_db::users::find_by_id(&state.pool, user_id).await else {
        return Err(Redirect::to("/_kanri/login?oidc_error=user_error"));
    };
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
            return Err(Redirect::to("/_kanri/login?oidc_error=zone_denied"));
        }
        MacDecision::Allow(MfaRequirement::Required) => {
            return Err(required_mfa_redirect(state, &user_row, &meta.name, &sub).await);
        }
        _ => {}
    }

    // --- check the session; the exchange admits it ---
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("oidc-session", &user_row.username).await;
    let checked = sakka_db::admission::check(
        &state.pool,
        state.firewall_gate(),
        origin,
        sakka_db::admission::Grant::Session {
            proof: sakka_db::admission::Proof::Oidc {
                user_id,
                provider: &meta.name,
                subject: &sub,
            },
            ttl_secs: SESSION_TTL_SECS,
            audit_login: false,
        },
    )
    .await;
    match checked {
        Ok(None) => {}
        Ok(Some(refusal)) => {
            return Err(oidc_refusal_redirect(state, &user_row, &meta.name, &sub, refusal).await);
        }
        Err(error) => {
            tracing::error!("OIDC session check failed: {error:#}");
            return Err(Redirect::to("/_kanri/login?oidc_error=session_error"));
        }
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
        map.retain(|_, pending| now.duration_since(pending.created_at) < OIDC_EXCHANGE_TTL);
        while map
            .values()
            .filter(|pending| pending.user_id == user_id)
            .count()
            >= MAX_EXCHANGE_CODES_PER_USER
        {
            let oldest = map
                .iter()
                .filter(|(_, pending)| pending.user_id == user_id)
                .min_by_key(|(_, pending)| pending.created_at)
                .map(|(code, _)| code.clone())
                .expect("the account's OIDC exchange-code quota is full");
            map.remove(&oldest);
        }
        while map.len() >= MAX_EXCHANGE_CODES {
            let oldest = map
                .iter()
                .min_by_key(|(_, pending)| pending.created_at)
                .map(|(code, _)| code.clone())
                .expect("the OIDC exchange-code store is full");
            map.remove(&oldest);
        }
        // Carry the browser binding from `fn start` into the code : the
        // code is only redeemable by that browser.
        map.insert(
            exchange_code.clone(),
            OidcExchange {
                user_id,
                provider: meta.name.clone(),
                subject: sub,
                created_at: now,
                browser_bind: flow.browser_bind.clone(),
            },
        );
    }

    Ok(exchange_code)
}

/// Where the callback sends the browser when the session check refuses.
async fn oidc_refusal_redirect(
    state: &ApiState,
    user: &sakka_db::users::UserRow,
    provider: &str,
    subject: &str,
    refusal: sakka_db::admission::Refusal,
) -> Redirect {
    use sakka_db::admission::Refusal;
    match refusal {
        Refusal::MfaRequired => required_mfa_redirect(state, user, provider, subject).await,
        Refusal::Blocked => Redirect::to("/_kanri/login?oidc_error=blocked"),
        Refusal::ZoneDenied => Redirect::to("/_kanri/login?oidc_error=zone_denied"),
        _ => Redirect::to("/_kanri/login?oidc_error=user_error"),
    }
}

/// `POST /auth/oidc/exchange` — redeem a one-time exchange code for a session token.
///
/// The exchange code is generated by the callback handler after a successful
/// OIDC flow. It expires in 60 seconds and is single-use.
pub async fn exchange(
    State(state): State<ApiState>,
    Extension(origin): Extension<sakka_db::admission::Origin>,
    headers: axum::http::HeaderMap,
    Json(body): Json<ExchangeRequest>,
) -> Result<axum::response::Response, ApiError> {
    let pending = {
        let mut map = state.oidc_exchange_codes.lock().await;

        // Verify the browser binding BEFORE consuming the code so a hostile
        // redemption (login-CSRF / session swap) cannot burn the bound
        // browser's single-use code.
        let bound_ok = match map.get(&body.code) {
            Some(pending) => {
                if pending.created_at.elapsed() >= OIDC_EXCHANGE_TTL {
                    return Err(ApiError::bad_request("exchange code expired"));
                }
                headers
                    .get_all(header::COOKIE)
                    .iter()
                    .filter_map(|value| value.to_str().ok())
                    .any(|value| {
                        exchange_binding_ok(&pending.browser_bind, Some(value), state.is_https)
                    })
            }
            None => return Err(ApiError::bad_request("exchange code invalid or expired")),
        };
        if !bound_ok {
            return Err(ApiError::bad_request(
                "exchange code not bound to this browser",
            ));
        }

        match map.remove(&body.code) {
            Some(pending) => pending,
            None => return Err(ApiError::bad_request("exchange code invalid or expired")),
        }
    };
    let browser_bind = pending.browser_bind.clone();

    let admission = sakka_db::admission::admit(
        &state.pool,
        state.firewall_gate(),
        origin,
        sakka_db::admission::Grant::Session {
            proof: sakka_db::admission::Proof::Oidc {
                user_id: pending.user_id,
                provider: &pending.provider,
                subject: &pending.subject,
            },
            ttl_secs: SESSION_TTL_SECS,
            audit_login: false,
        },
    )
    .await?;
    let session = match admission.session() {
        Ok(session) => session,
        Err(refusal) => {
            return Err(super::auth::sign_in_refusal(refusal));
        }
    };

    let user = sakka_db::users::find_by_id(&state.pool, pending.user_id)
        .await?
        .ok_or_else(|| ApiError::bad_request("user no longer exists"))?;

    let token_str = session.token().to_owned();
    let cookie = session_cookie(&session, state.is_https);
    // `AppendHeaders` keeps both cookies; a plain header array inserts each
    // entry, so the second `Set-Cookie` would replace the session cookie.
    Ok((
        axum::response::AppendHeaders([
            (header::SET_COOKIE, HeaderValue::from_str(&cookie)?),
            (
                header::SET_COOKIE,
                HeaderValue::from_str(&oidc_bind_cookie(
                    &browser_bind,
                    state.is_https,
                    Duration::ZERO,
                ))?,
            ),
        ]),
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
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests;
