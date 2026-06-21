//! Hub API-key auth: a bearer token is hashed and matched against the hub's own
//! `baitai_api_keys`, requiring a specific role per plane. The authenticated
//! key id is injected as `KeyId`.

use std::sync::Arc;

use axum::extract::State;
use axum::http::{Request, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::HubState;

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

/// Authenticate the bearer against the hub's keys, requiring `role`. On success
/// touches `last_used_at` and injects `KeyId`.
async fn auth_role(
    role: &'static str,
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
            let pool = state.pool.clone();
            let id = k.id;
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
pub async fn submit_auth(State(s): State<Arc<HubState>>, req: Request<axum::body::Body>, next: Next) -> Response {
    auth_role("submit", s, req, next).await
}

/// Require a `worker`-role key (worker plane).
pub async fn worker_auth(State(s): State<Arc<HubState>>, req: Request<axum::body::Body>, next: Next) -> Response {
    auth_role("worker", s, req, next).await
}

/// Require an `admin`-role key (admin plane).
pub async fn admin_auth(State(s): State<Arc<HubState>>, req: Request<axum::body::Body>, next: Next) -> Response {
    auth_role("admin", s, req, next).await
}
