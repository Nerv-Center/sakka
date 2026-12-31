//! Compose the shared outer runtime around Sakka's publishing surface.
//! API routes carry their shared classification; public and self-gating reader
//! routes remain pinned by the top-level route inventory tests.
use crate::{
    api::{
        ApiError, REQUEST_TIMEOUT, ROUTE_TIMEOUT, STORAGE_ROUTE_TIMEOUT, UPLOAD_ROUTE_TIMEOUT,
        route_timeout, web_host::SakkaWebHost,
    },
    serve::AppState,
};
use kiban::{
    axum::{
        Router,
        extract::{Request, State},
        http::{HeaderMap, StatusCode},
        middleware::{Next, from_fn_with_state},
        response::{IntoResponse, Response},
    },
    server::{Maintenance, ProtectedApp, WebConfig, WebServices, wrap_outer},
};
use std::{sync::Arc, time::Duration};

/// How long a client may take to send its request headers. An idle HTTP/1
/// connection closes after the same time. Caddy reuses idle connections to
/// Sakka for two minutes, and a request it sends while Sakka closes one can
/// fail, so this is longer.
const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(150);
/// How many connections may be open, event streams and WebSockets included.
/// Behind a proxy every response that a reader is still loading holds one, and
/// at the limit all other readers wait.
pub(super) const CONNECTION_LIMIT: usize = 4096;
/// How long a shutdown waits for open connections before it drops them. Longer
/// than the [`ROUTE_TIMEOUT`] in which every request ends from then on, so its
/// answer is still sent. A slow download does not end by itself. Containers get
/// 40 seconds to stop, in the README and in `sakka.container.j2`.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(35);

/// The shared limit leaves room for uploads and work on stored files, which
/// their own routes end. Every other request, public pages included, ends after
/// [`ROUTE_TIMEOUT`]. A shutdown waits for open requests, so from then on work
/// on stored files has that time to answer too. An upload ends by itself.
async fn end_slow_requests(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Response {
    let limit = match request.uri().path().strip_prefix("/api") {
        Some(path) => route_timeout(request.method(), path),
        None => ROUTE_TIMEOUT,
    };
    if limit == UPLOAD_ROUTE_TIMEOUT {
        return next.run(request).await;
    }
    let late = async {
        if limit == STORAGE_ROUTE_TIMEOUT {
            let _ = state.upload_stop.subscribe().wait_for(|stop| *stop).await;
        }
        tokio::time::sleep(ROUTE_TIMEOUT).await;
    };
    tokio::select! {
        biased;
        response = next.run(request) => response,
        () = late => if limit == STORAGE_ROUTE_TIMEOUT {
            ApiError::service_unavailable("The server is shutting down. Try again.").into_response()
        } else {
            StatusCode::GATEWAY_TIMEOUT.into_response()
        },
    }
}

pub(crate) fn outer(
    routes: Router,
    state: Arc<AppState>,
    security_headers: HeaderMap,
    maintenance: Vec<Maintenance>,
    monitoring: &sakka_content::config::MonitoringConfig,
) -> ProtectedApp {
    let limit = crate::api::general_limit(&state);
    let config = WebConfig {
        security_headers,
        header_read_timeout: HEADER_READ_TIMEOUT,
        connection_limit: CONNECTION_LIMIT,
        shutdown_timeout: Some(SHUTDOWN_TIMEOUT),
        request_timeout: REQUEST_TIMEOUT,
        ..WebConfig::default()
    };
    let trusted = state.trusted_proxies.clone();
    let routes = routes.layer(from_fn_with_state(state.clone(), end_slow_requests));
    let mut services = WebServices::new(Arc::new(SakkaWebHost::new(state)), config);
    services.trusted_proxies = trusted;
    services.global_limit = Some(limit);
    services.maintenance = maintenance;
    #[cfg(feature = "monitor")]
    if monitoring.enabled && !monitoring.dsn.is_empty() {
        services.diagnostics = Some(diagnostics(monitoring));
    }
    #[cfg(not(feature = "monitor"))]
    let _ = monitoring;
    wrap_outer(routes, services).expect("static Sakka outer runtime limits")
}

#[cfg(feature = "monitor")]
fn diagnostics(
    config: &sakka_content::config::MonitoringConfig,
) -> Arc<kiban::telemetry::WebDiagnostics> {
    let config = banpei::MonitorConfig {
        enabled: config.enabled,
        dsn: config.dsn.clone(),
        environment: config.environment.clone(),
        sample_rate: config.sample_rate,
    };
    Arc::new(kiban::telemetry::WebDiagnostics::new(
        &config,
        concat!("sakka@", env!("CARGO_PKG_VERSION")),
    ))
}
#[cfg(all(test, feature = "monitor"))]
mod tests;
