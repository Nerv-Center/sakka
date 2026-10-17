//! baitai-hub — the standalone baitai job hub.
//!
//! The hub owns the job queue + its own API keys + the control/worker/admin
//! HTTP planes, backed by its own sqlite database. It is independent of Sakka
//! (it never depends on `sakka-db`): Sakka becomes a client that mints
//! capability refs and submits jobs over HTTP; the worker claims from the hub
//! and moves bytes against Sakka via those caps.
//!
//! Structured as a library (router + DB) wrapped by a thin binary, so tests
//! drive the router in-process.

pub mod admin;
pub mod auth;
pub mod control;
pub mod db;
pub mod ratelimit;
pub mod worker;

use std::sync::Arc;

use axum::Router;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use baitai_types::BaitaiEvent;
use tokio::sync::broadcast;

use crate::ratelimit::TokenBucket;

/// Worker-plane per-key rate limit: maximum burst. Generous enough for a small
/// worker fleet sharing one key and polling steadily; a tight-loop abuser
/// settles to the refill rate.
const WORKER_BURST: u32 = 30;
/// Worker-plane sustained refill, tokens/second.
const WORKER_REFILL_PER_SEC: f64 = 5.0;
/// Seconds advertised in `Retry-After` on a 429 — roughly the time to regenerate
/// one token at the refill rate, so a client backs off correctly.
pub(crate) const RETRY_AFTER_SECS: u64 = 1;

/// Shared hub state: the DB pool, an SSE broadcast channel for job-state changes
/// (the admin plane subscribes; control/worker handlers `emit`), and the
/// worker-plane per-key rate limiter.
pub struct HubState {
    pub pool: db::Pool,
    pub events: broadcast::Sender<BaitaiEvent>,
    pub limiter: TokenBucket,
}

impl HubState {
    pub fn new(pool: db::Pool) -> Arc<Self> {
        Self::new_with_limiter(pool, TokenBucket::new(WORKER_BURST, WORKER_REFILL_PER_SEC))
    }

    /// Build state with an explicit limiter (tests inject a deterministic bucket).
    pub fn new_with_limiter(pool: db::Pool, limiter: TokenBucket) -> Arc<Self> {
        let (events, _rx) = broadcast::channel(256);
        Arc::new(Self {
            pool,
            events,
            limiter,
        })
    }

    /// Broadcast a job-state change to admin SSE subscribers. No-op when there
    /// are no subscribers (send returns Err, which we ignore).
    pub fn emit(&self, job_id: i64, status: &str, progress: i64) {
        let _ = self.events.send(BaitaiEvent {
            job_id,
            status: status.to_string(),
            progress,
        });
    }
}

/// The hub's HTTP error → JSON response (mirrors Sakka's ApiError shape).
pub struct HubError(pub StatusCode, pub String);

impl HubError {
    pub fn not_found(m: impl std::fmt::Display) -> Self {
        Self(StatusCode::NOT_FOUND, m.to_string())
    }
    pub fn bad_request(m: impl std::fmt::Display) -> Self {
        Self(StatusCode::BAD_REQUEST, m.to_string())
    }
    pub fn internal(m: impl std::fmt::Display) -> Self {
        Self(StatusCode::INTERNAL_SERVER_ERROR, m.to_string())
    }
    pub fn too_many(m: impl std::fmt::Display) -> Self {
        Self(StatusCode::TOO_MANY_REQUESTS, m.to_string())
    }
}

impl IntoResponse for HubError {
    fn into_response(self) -> Response {
        (self.0, axum::Json(serde_json::json!({ "error": self.1 }))).into_response()
    }
}

impl From<anyhow::Error> for HubError {
    fn from(e: anyhow::Error) -> Self {
        // Log the full chain server-side, but return a GENERIC message: a raw
        // sqlx/anyhow string can leak schema names, SQL fragments, or paths to
        // the client. Explicit `internal(msg)` callers choose their own
        // (non-sensitive) message; this blanket `?` conversion must not.
        eprintln!("baitai-hub internal error: {e:#}");
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal error".to_string(),
        )
    }
}

/// Build the hub's HTTP router: control + worker + admin planes, each gated by
/// its own role-scoped middleware.
pub fn router(state: Arc<HubState>) -> Router {
    Router::new()
        .merge(control::control_routes(state.clone()))
        .merge(worker::worker_routes(state.clone()))
        .merge(admin::admin_routes(state.clone()))
        .with_state(state)
}
