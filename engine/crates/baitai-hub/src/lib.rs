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

pub mod auth;
pub mod control;
pub mod db;

use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Router;
use baitai_types::BaitaiEvent;
use tokio::sync::broadcast;

/// Shared hub state: the DB pool + an SSE broadcast channel for job-state
/// changes (the admin plane subscribes; control/worker handlers `emit`).
pub struct HubState {
    pub pool: db::Pool,
    pub events: broadcast::Sender<BaitaiEvent>,
}

impl HubState {
    pub fn new(pool: db::Pool) -> Arc<Self> {
        let (events, _rx) = broadcast::channel(256);
        Arc::new(Self { pool, events })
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
}

impl IntoResponse for HubError {
    fn into_response(self) -> Response {
        (self.0, axum::Json(serde_json::json!({ "error": self.1 }))).into_response()
    }
}

impl From<anyhow::Error> for HubError {
    fn from(e: anyhow::Error) -> Self {
        Self::internal(e)
    }
}

/// Build the hub's HTTP router. (Worker + admin planes are merged in later tasks.)
pub fn router(state: Arc<HubState>) -> Router {
    Router::new()
        .merge(control::control_routes(state.clone()))
        .with_state(state)
}
