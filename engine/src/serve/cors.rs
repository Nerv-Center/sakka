//! Cross-origin (CORS) policy for every response the server sends.
//!
//! The application (API, CMS, media and published pages) answers only the
//! configured site origin, with credentials. Published static assets under
//! `/static/` answer any origin, without credentials: they are the same public
//! bytes for every requester, and editor previews run in a sandboxed frame
//! whose origin is the opaque `null`, which must still load theme fonts.
//!
//! The application never allows `null`: every sandboxed document on every site
//! sends `Origin: null`, so allowing it would allow all of them, and the
//! preview sandbox exists so preview scripts cannot act with the admin's
//! session.

use axum::Router;
use axum::http::{HeaderValue, Method, header};
use axum::routing::MethodRouter;
use tower_http::cors::{AllowHeaders, AllowMethods, AllowOrigin, CorsLayer};

/// Serve `/static/...` through `assets` under the anonymous asset policy, and
/// everything in `application` (its routes and fallback) under the
/// credentialed policy for the configured origin.
pub(super) fn apply(
    application: Router,
    assets: MethodRouter,
    base_url: &str,
    bind: &str,
    port: u16,
) -> Router {
    // `Router::layer` wraps only the routes that exist when it is applied, so
    // the asset route merged afterwards carries the anonymous policy alone.
    application.layer(credentialed(base_url, bind, port)).merge(
        Router::new()
            .route("/static/{*path}", assets)
            .layer(anonymous()),
    )
}

/// The configured origin only, with credentials. With no base URL configured
/// (dev mode), the local server's own origin and the Vite dev server.
fn credentialed(base_url: &str, bind: &str, port: u16) -> CorsLayer {
    let local = || {
        HeaderValue::from_str(&format!("http://{bind}:{port}"))
            .unwrap_or_else(|_| HeaderValue::from_static("http://localhost"))
    };
    let trimmed = base_url.trim_end_matches('/');
    let origin = if trimmed.is_empty() {
        AllowOrigin::list([local(), HeaderValue::from_static("http://localhost:5173")])
    } else {
        AllowOrigin::exact(HeaderValue::from_str(trimmed).unwrap_or_else(|_| local()))
    };
    CorsLayer::new()
        .allow_origin(origin)
        .allow_methods(AllowMethods::list([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ]))
        .allow_headers(AllowHeaders::list([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
        ]))
        .allow_credentials(true)
}

/// Any origin, never credentials. Browsers refuse a `*` answer to a request
/// that carries cookies, so a cross-origin reader gets exactly what an
/// anonymous request already gets.
fn anonymous() -> CorsLayer {
    CorsLayer::new()
        .allow_origin(AllowOrigin::any())
        .allow_methods(AllowMethods::list([Method::GET, Method::HEAD]))
}

#[cfg(test)]
mod tests;
