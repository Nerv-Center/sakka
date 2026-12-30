//! Database admission for requests that present a password, a code or a token.
//!
//! One short shared transaction applies the same client budget across server
//! processes. On the anonymous sign-in routes the process-local governor
//! rejects obvious excess first.

use std::net::IpAddr;
use std::time::Duration;

use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use mamori::rate_limit::client_key;
use sakka_db::auth_quota::Admission;
use tower_governor::key_extractor::KeyExtractor;

use super::network_boundary::known_client;
use super::{AUTH_BURST, ApiState, RealClientIp, effective_burst};
use crate::serve::AppState;

const PERIOD: Duration = Duration::from_secs(90);
const CLEANUP_PERIOD: Duration = Duration::from_secs(600);
const CLEANUP_BATCH: i64 = 256;

/// Why an attempt is refused before its secret is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The address has no attempt left for this long.
    Limited { retry_after: Duration },
    /// The attempt could not be counted.
    Unavailable,
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        match self {
            Self::Limited { retry_after } => {
                let seconds = retry_after.as_secs() + u64::from(retry_after.subsec_nanos() != 0);
                Response::builder()
                    .status(StatusCode::TOO_MANY_REQUESTS)
                    .header(header::CACHE_CONTROL, "no-store")
                    .header(header::RETRY_AFTER, seconds.to_string())
                    .header("x-ratelimit-after", seconds.to_string())
                    .body(Body::from("Too Many Requests"))
            }
            Self::Unavailable => Response::builder()
                .status(StatusCode::SERVICE_UNAVAILABLE)
                .header(header::CACHE_CONTROL, "no-store")
                .body(Body::from("Authentication quota unavailable")),
        }
        .expect("static auth quota response")
    }
}

/// How many attempts one client address may make in a row. Each comes back
/// after [`PERIOD`]. An IPv6 address counts with its whole /64 network.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AttemptBudget(pub(in crate::api) u32);

impl AttemptBudget {
    /// The budget of a server with this state.
    pub(crate) fn of(state: &AppState) -> Self {
        Self(effective_burst(state.dev_mode, AUTH_BURST))
    }

    /// Count a sign-in attempt from `ip`.
    pub(crate) async fn spend_sign_in(
        self,
        pool: &sakka_db::Pool,
        ip: IpAddr,
    ) -> Result<(), Refusal> {
        admitted(sakka_db::auth_quota::spend(pool, client_key(ip), self.0, PERIOD).await)
    }

    /// Count an attempt from `ip` to present an instance token. A script with
    /// an outdated token does not use up the sign-in attempts of its address.
    pub(crate) async fn spend_instance_token(
        self,
        pool: &sakka_db::Pool,
        ip: IpAddr,
    ) -> Result<(), Refusal> {
        admitted(
            sakka_db::auth_quota::spend_instance_token(pool, client_key(ip), self.0, PERIOD).await,
        )
    }
}

fn admitted(outcome: anyhow::Result<Admission>) -> Result<(), Refusal> {
    match outcome {
        Ok(Admission::Allowed) => Ok(()),
        Ok(Admission::Limited { retry_after }) => Err(Refusal::Limited { retry_after }),
        Err(error) => {
            tracing::error!(%error, "auth quota database admission failed");
            Err(Refusal::Unavailable)
        }
    }
}

/// Spend a sign-in attempt of the client that sends the request. A client whose
/// proxy does not name it counts as unknown here as everywhere else, so all its
/// attempts spend one budget.
pub(super) async fn admit(
    State((state, attempts)): State<(ApiState, AttemptBudget)>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let ip = match RealClientIp(state.trusted_proxies.clone()).extract(&request) {
        Ok(ip) => known_client(ip, request.headers()),
        Err(error) => {
            tracing::error!(%error, "auth quota client IP resolution failed");
            return Refusal::Unavailable.into_response();
        }
    };
    match attempts.spend_sign_in(&state.pool, ip).await {
        Ok(()) => next.run(request).await,
        Err(refusal) => refusal.into_response(),
    }
}

/// Delete the rows nobody needs any more once per interval, under the server's
/// shutdown owner.
pub(super) fn cleanup(pool: sakka_db::Pool) -> kiban::server::Maintenance {
    kiban::server::Maintenance::new(CLEANUP_PERIOD, true, move || {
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
