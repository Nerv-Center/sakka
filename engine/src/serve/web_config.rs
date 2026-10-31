//! Compose the shared outer runtime around Sakka's publishing surface.
//! API routes carry their shared classification; public and self-gating reader
//! routes remain pinned by the top-level route inventory tests.
use crate::{api::web_host::SakkaWebHost, serve::AppState};
use app_web::{
    axum::{Router, http::HeaderMap},
    server::{Maintenance, ProtectedApp, WebConfig, WebServices, wrap_outer},
};
use std::sync::Arc;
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
) -> Arc<app_web::telemetry::WebDiagnostics> {
    let config = sakka_monitor::MonitorConfig {
        enabled: config.enabled,
        dsn: config.dsn.clone(),
        environment: config.environment.clone(),
        sample_rate: config.sample_rate,
    };
    Arc::new(app_web::telemetry::WebDiagnostics::new(
        &config,
        concat!("sakka@", env!("CARGO_PKG_VERSION")),
    ))
}
#[cfg(all(test, feature = "monitor"))]
mod tests;
