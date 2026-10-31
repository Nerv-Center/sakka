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
    wrap_outer(routes, services).expect("static Sakka outer runtime limits")
}
