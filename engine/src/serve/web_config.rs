//! Compose the shared outer runtime around Sakka's publishing surface.
//! API routes carry their shared classification; public and self-gating reader
//! routes remain pinned by the top-level route inventory tests.
use crate::{api::web_host::SakkaWebHost, serve::AppState};
use kiban::{
    axum::{Router, http::HeaderMap},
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
const CONNECTION_LIMIT: usize = 4096;
/// How long a shutdown waits for open connections before it drops them. Longer
/// than the 30 seconds a request may run, so its answer is still sent. An event
/// stream never ends by itself.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(35);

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
        ..WebConfig::default()
    };
    let trusted = state.trusted_proxies.clone();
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
