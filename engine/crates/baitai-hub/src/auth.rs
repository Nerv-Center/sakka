//! Hub API-key auth: a bearer token is hashed and matched against the hub's own
//! `baitai_api_keys`, requiring a specific role per plane. The authenticated
//! key id is injected as `KeyId`. The worker plane additionally enforces a
//! per-key rate limit after authenticating.

use std::sync::Arc;

use axum::extract::State;
use axum::http::{Request, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::{HubState, RETRY_AFTER_SECS};

/// The authenticated key's id, injected by the auth middleware.
#[derive(Clone, Copy)]
pub struct KeyId(pub i64);

/// SHA-256 hex digest (the stored `key_hash` form).
pub fn sha256_hex(input: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(input.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn bearer(req: &Request<axum::body::Body>) -> Option<String> {
    req.headers()
        .get("authorization")?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(|s| s.to_string())
}

fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        serde_json::json!({ "error": "invalid or missing baitai key" }).to_string(),
    )
        .into_response()
}

/// `429 Too Many Requests` with a `Retry-After` header and a JSON body. The
/// header is the ergonomic half of the rate limit: a client reads it and backs
/// off the right amount instead of hammering a closed door.
fn too_many_requests(retry_after_secs: u64) -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(
            axum::http::header::RETRY_AFTER,
            retry_after_secs.to_string(),
        )],
        serde_json::json!({
            "error": "baitai API rate limit exceeded for this key",
            "retry_after_secs": retry_after_secs,
        })
        .to_string(),
    )
        .into_response()
}

/// Authenticate the bearer against the hub's keys, requiring `role`. On success
/// touches `last_used_at`, injects `KeyId`, and (when `rate_limited`) enforces
/// the worker-plane per-key budget before running the rest of the stack.
async fn auth_role(
    role: &'static str,
    rate_limited: bool,
    state: Arc<HubState>,
    mut req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let Some(token) = bearer(&req) else {
        return unauthorized();
    };
    let hash = sha256_hex(&token);
    match crate::db::keys::find_by_hash(&state.pool, &hash).await {
        Ok(Some(k)) if k.role == role => {
            let id = k.id;
            // Worker plane: enforce the per-key rate limit in one place so every
            // worker route is covered. Over budget → 429 + Retry-After.
            if rate_limited && !state.limiter.check(id) {
                return too_many_requests(RETRY_AFTER_SECS);
            }
            let pool = state.pool.clone();
            tokio::spawn(async move {
                let _ = crate::db::keys::touch_last_used(&pool, id).await;
            });
            req.extensions_mut().insert(KeyId(id));
            next.run(req).await
        }
        _ => unauthorized(),
    }
}

/// Require a `submit`-role key (control plane).
pub async fn submit_auth(
    State(s): State<Arc<HubState>>,
    req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    auth_role("submit", false, s, req, next).await
}

/// Require a `worker`-role key (worker plane), then enforce the per-key rate
/// limit so every worker route (claim, progress, complete, fail) is covered.
pub async fn worker_auth(
    State(s): State<Arc<HubState>>,
    req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    auth_role("worker", true, s, req, next).await
}

/// Require an `admin`-role key (admin plane).
pub async fn admin_auth(
    State(s): State<Arc<HubState>>,
    req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    auth_role("admin", false, s, req, next).await
}
