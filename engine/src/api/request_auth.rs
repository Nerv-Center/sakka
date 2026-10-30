//! Present and authenticate request credentials against host-owned account state.
//! Session cache admission retains the existing revocation generation checks.

use crate::api::{ApiError, ApiState, auth, client_ip, csrf};
use axum::{
    extract::State,
    http::{Request, StatusCode},
    middleware::Next,
    response::IntoResponse,
};

pub(crate) fn bearer_token(req: &axum::http::Request<axum::body::Body>) -> Option<&str> {
    bearer_token_from_headers(req.headers())
}

pub(super) fn bearer_token_from_headers(headers: &axum::http::HeaderMap) -> Option<&str> {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
}

/// Fingerprint the credential the auth middleware preferred for this request.
/// Sensitive grants recheck this fingerprint in their write transaction.
pub(crate) fn presented_credential_hash(
    headers: &axum::http::HeaderMap,
    is_https: bool,
) -> Option<String> {
    let cookie = auth::extract_cookie_token(headers, is_https);
    cookie
        .as_deref()
        .or_else(|| bearer_token_from_headers(headers))
        .map(auth::sha256_hex)
}

/// Whether a personal API token of the given scope may authenticate ordinary
/// (user/session) routes. Only `"user"`-scoped tokens carry the owner's full
/// privilege; machine scopes (e.g. `"baitai"`) are valid ONLY on their own
/// sub-router and must not impersonate the owner elsewhere.
pub(super) fn token_authenticates_user_routes(scope: &str) -> bool {
    scope == "user"
}

pub(super) fn unauthorized_response() -> axum::response::Response {
    (
        StatusCode::UNAUTHORIZED,
        serde_json::json!({ "error": "invalid or missing token" }).to_string(),
    )
        .into_response()
}

pub(super) async fn auth_middleware(
    State(state): State<ApiState>,
    mut req: Request<axum::body::Body>,
    next: Next,
) -> impl IntoResponse {
    if csrf::reject_unsafe_cookie_request(&req, &state) {
        return ApiError::forbidden("Cross-origin session write is forbidden").into_response();
    }

    // Dev mode: no global token configured → pass all requests through.
    // Try to inject the real AuthUser from the session so handlers that
    // extract Extension<AuthUser> work correctly.  If no valid token is
    // present, fall back to a machine admin so those same extractors don't
    // panic with a "Missing extension" 500 — consistent with how the global
    // API token (lines below) injects __machine__ on success.
    if state.api_token_hash.is_none() {
        let mut identified = false;
        // Cookie first (browser sessions), then Bearer (API tokens / legacy)
        let token_owned = auth::extract_cookie_token(req.headers(), state.is_https);
        let token_ref = token_owned.as_deref().or_else(|| bearer_token(&req));
        if let Some(token) = token_ref {
            let token_hash = auth::sha256_hex(token);
            // Cached identity still requires a live session in the shared DB.
            let (cached_user, generation) = state
                .session_cache
                .get_verified_with_generation(&state.pool, token, &token_hash)
                .await;
            if let Some(user) = cached_user {
                req.extensions_mut().insert(user);
                identified = true;
            } else if let Ok(Some(session)) =
                sakka_db::sessions::find_active_for_user(&state.pool, token).await
                && let Ok(Some(user)) =
                    sakka_db::users::find_by_id(&state.pool, session.user_id).await
            {
                let auth_user = auth::AuthUser {
                    id: user.id,
                    username: user.username,
                    role: user.role,
                };
                if !state
                    .session_cache
                    .insert_session_if_current(
                        token_hash,
                        auth_user.clone(),
                        generation,
                        session.expires_at,
                    )
                    .await
                {
                    return unauthorized_response();
                }
                req.extensions_mut().insert(auth_user);
                identified = true;
            }
        }
        if !identified {
            req.extensions_mut().insert(auth::AuthUser {
                id: 0,
                username: "__dev__".to_string(),
                role: "admin".to_string(),
            });
        }
        return next.run(req).await;
    }

    // Cookie first (browser sessions), then Bearer (API tokens / legacy)
    let token_from_cookie = auth::extract_cookie_token(req.headers(), state.is_https);
    let token = token_from_cookie.as_deref().or_else(|| bearer_token(&req));
    let Some(token) = token else {
        return unauthorized_response();
    };

    // 1. Cached identity with a live shared-database session.
    let token_hash = auth::sha256_hex(token);
    let (cached_user, generation) = state
        .session_cache
        .get_verified_with_generation(&state.pool, token, &token_hash)
        .await;
    if let Some(user) = cached_user {
        req.extensions_mut().insert(user);
        return next.run(req).await;
    }

    // 2. Session token → DB lookup → cache + inject AuthUser
    if let Ok(Some(session)) = sakka_db::sessions::find_active_for_user(&state.pool, token).await
        && let Ok(Some(user)) = sakka_db::users::find_by_id(&state.pool, session.user_id).await
    {
        let auth_user = auth::AuthUser {
            id: user.id,
            username: user.username,
            role: user.role,
        };
        if !state
            .session_cache
            .insert_session_if_current(
                token_hash,
                auth_user.clone(),
                generation,
                session.expires_at,
            )
            .await
        {
            return unauthorized_response();
        }
        req.extensions_mut().insert(auth_user);
        return next.run(req).await;
    }

    // 2. Personal API token: sha256 DB lookup → inject AuthUser + touch last_used.
    {
        let hash = auth::sha256_hex(token);
        if let Ok(Some(tok)) = sakka_db::api_tokens::find_by_hash(&state.pool, &hash).await
            && token_authenticates_user_routes(&tok.scope)
            && let Ok(Some(user)) = sakka_db::users::find_by_id(&state.pool, tok.user_id).await
        {
            let pool = state.pool.clone();
            tokio::spawn(async move {
                let _ = sakka_db::api_tokens::touch_last_used(&pool, tok.id).await;
            });
            req.extensions_mut().insert(auth::AuthUser {
                id: user.id,
                username: user.username,
                role: user.role,
            });
            return next.run(req).await;
        }
    }

    // 3. Slow path: global API token (for CLI/scripting only).
    //    spawn_blocking: password verification is CPU-bound; blocking the async
    //    executor here would starve every other in-flight request.
    //    Browser requests are rejected — the global token is a master key meant
    //    for curl/scripts, not browser localStorage.
    //    Rate-limited via auth_rate_limiter to prevent CPU exhaustion from
    //    brute-force attempts against the argon2id-verified global token.
    if let Some(ref hash) = state.api_token_hash {
        let ua = req
            .headers()
            .get("user-agent")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let is_browser = ua.starts_with("Mozilla/");

        if !is_browser {
            // Gate the expensive verify behind the auth rate limiter
            // (10 req/15 min per IP) to prevent CPU exhaustion.
            let peer = req
                .extensions()
                .get::<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>()
                .map(|ci| ci.0.ip())
                .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
            // Key on the resolved client IP (XFF-aware) so the per-IP limit isn't
            // shared across every client behind a reverse proxy.
            let ip = client_ip::resolve(peer, req.headers(), &state.trusted_proxies);

            if !state.auth_rate_limiter.check(ip) {
                return unauthorized_response();
            }

            let token_owned = token.to_string();
            let hash_owned = hash.clone();
            let ok = tokio::task::spawn_blocking(move || {
                auth::verify_password(&token_owned, &hash_owned)
            })
            .await
            .unwrap_or(false);

            if ok {
                req.extensions_mut().insert(auth::AuthUser {
                    id: 0,
                    username: "__machine__".to_string(),
                    role: "admin".to_string(),
                });
                return next.run(req).await;
            }
        }
    }

    unauthorized_response()
}
