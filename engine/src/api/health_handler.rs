//! `GET /api/health`: `200 ok` when the database answers a query within
//! three seconds, `503 database unavailable` otherwise. It checks
//! nothing besides the database.
use crate::serve::AppState;
use axum::{extract::State, http::StatusCode};
use std::{sync::Arc, time::Duration};

/// How long the database may take to answer before the check fails.
const PING_LIMIT: Duration = Duration::from_secs(3);

pub(crate) async fn health(State(state): State<Arc<AppState>>) -> (StatusCode, &'static str) {
    match tokio::time::timeout(PING_LIMIT, sakka_db::health::ping(&state.pool)).await {
        Ok(Ok(())) => (StatusCode::OK, "ok"),
        Ok(Err(error)) => {
            tracing::warn!(%error, "health check: database query failed");
            (StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
        }
        Err(_) => {
            tracing::warn!(limit = ?PING_LIMIT, "health check: database did not answer in time");
            (StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
        }
    }
}

#[cfg(test)]
mod tests;
