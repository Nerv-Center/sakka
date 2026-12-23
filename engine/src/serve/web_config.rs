//! Compose the shared outer runtime around Sakka's publishing surface.
//! API routes carry their shared classification; public and self-gating reader
//! routes remain pinned by the top-level route inventory tests.
use crate::{
    api::{REQUEST_TIMEOUT, ROUTE_TIMEOUT, is_media_upload, web_host::SakkaWebHost},
    serve::AppState,
};
use kiban::{
    axum::{
        Router,
        extract::Request,
        http::{HeaderMap, StatusCode},
        middleware::{Next, from_fn},
        response::{IntoResponse, Response},
    },
    server::{Maintenance, ProtectedApp, WebConfig, WebServices, wrap_outer},
};
use std::sync::Arc;

/// The shared limit leaves room for a media upload, which its own route ends.
/// Every other request, public pages included, ends after [`ROUTE_TIMEOUT`].
async fn end_slow_requests(request: Request, next: Next) -> Response {
    let api_path = request.uri().path().strip_prefix("/api");
    if api_path.is_some_and(|path| is_media_upload(request.method(), path)) {
        return next.run(request).await;
    }
    tokio::time::timeout(ROUTE_TIMEOUT, next.run(request))
        .await
        .unwrap_or_else(|_| StatusCode::GATEWAY_TIMEOUT.into_response())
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
        request_timeout: REQUEST_TIMEOUT,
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
    wrap_outer(routes.layer(from_fn(end_slow_requests)), services)
        .expect("static Sakka outer runtime limits")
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
