//! Database admission for anonymous authentication routes.
//!
//! The process-local governor rejects obvious excess first. This short shared
//! transaction applies the same client budget across server processes.

use std::time::Duration;

use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;
use tower_governor::key_extractor::KeyExtractor;

use super::{ApiState, RealClientIp};

const PERIOD: Duration = Duration::from_secs(90);
const CLEANUP_PERIOD: Duration = Duration::from_secs(600);
const CLEANUP_BATCH: i64 = 256;

fn unavailable() -> Response {
    Response::builder()
        .status(StatusCode::SERVICE_UNAVAILABLE)
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from("Authentication quota unavailable"))
        .expect("static auth quota response")
}

/// Spend a database-backed auth slot using the same client IP as the governor.
pub(super) async fn admit(
    State((state, burst)): State<(ApiState, u32)>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let ip = match RealClientIp(state.trusted_proxies.clone()).extract(&request) {
        Ok(ip) => ip,
        Err(error) => {
            tracing::error!(%error, "auth quota client IP resolution failed");
            return unavailable();
        }
    };
    match sakka_db::auth_quota::spend(&state.pool, ip, burst, PERIOD).await {
        Ok(sakka_db::auth_quota::Admission::Allowed) => next.run(request).await,
        Ok(sakka_db::auth_quota::Admission::Limited { retry_after }) => {
            let seconds = retry_after.as_secs() + u64::from(retry_after.subsec_nanos() != 0);
            Response::builder()
                .status(StatusCode::TOO_MANY_REQUESTS)
                .header(header::CACHE_CONTROL, "no-store")
                .header(header::RETRY_AFTER, seconds.to_string())
                .header("x-ratelimit-after", seconds.to_string())
                .body(Body::from("Too Many Requests"))
                .expect("static auth quota response")
        }
        Err(error) => {
            tracing::error!(%error, "auth quota database admission failed");
            unavailable()
        }
    }
}

/// Delete one bounded batch per interval under the server's shutdown owner.
pub(super) fn cleanup(pool: sakka_db::Pool) -> app_web::server::Maintenance {
    app_web::server::Maintenance::new(CLEANUP_PERIOD, true, move || {
        let pool = pool.clone();
        async move {
            if let Err(error) = sakka_db::auth_quota::prune_idle(&pool, CLEANUP_BATCH).await {
                tracing::warn!(%error,"auth quota cleanup failed");
            }
        }
    })
    .expect("nonzero auth quota cleanup interval")
}

#[cfg(test)]
mod tests;
