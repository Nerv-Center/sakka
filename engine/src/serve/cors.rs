//! Cross-origin (CORS) policy for every response the server sends.
//!
//! The application (API, CMS, media and published pages) answers only the
//! configured site origin, with credentials. Two kinds of files answer any
//! origin, without credentials, because editor previews run in a sandboxed
//! frame whose origin is the opaque `null`, which must still load theme fonts:
//!
//! - Published static assets under `/static/`, which are the same public bytes
//!   for every requester.
//! - The theme files of one preview under `/api/preview/assets/`. The random
//!   token in the address is what gives access to them, never a session.
//!
//! The rest of the application never allows `null`: every sandboxed document
//! on every site sends `Origin: null`, so allowing it would allow all of them,
//! and the preview sandbox exists so preview scripts cannot act with the
//! admin's session.

use axum::Router;
use axum::extract::Request;
use axum::http::HeaderValue;
use axum::middleware::{self, Next};
use axum::response::IntoResponse;
use axum::routing::MethodRouter;
use tower::{Layer, ServiceExt};
use tower_http::cors::{AllowOrigin, CorsLayer};

const PREVIEW_ASSETS: &str = "/api/preview/assets/";

/// Serve `/static/...` through `assets` and the theme files of a preview
/// through `application` under the anonymous asset policy, and everything else
/// in `application` (its routes and fallback) under the credentialed policy
/// for the configured origin.
pub(super) fn apply(
    application: Router,
    assets: MethodRouter,
    base_url: &str,
    bind: &str,
    port: u16,
) -> Router {
    let site = credentialed(base_url, bind, port);
    let preview_assets = anonymous();
    // The policy goes around `next`, which is already routed. Sending the
    // request through a router again would append to its matched path, by which
    // the API finds the access rule of a route.
    let application =
        application.layer(middleware::from_fn(move |request: Request, next: Next| {
            let policy = if request.uri().path().starts_with(PREVIEW_ASSETS) {
                preview_assets.clone()
            } else {
                site.clone()
            };
            async move { policy.layer(next).oneshot(request).await.into_response() }
        }));
    // `Router::layer` wraps only the routes that exist when it is applied, so
    // the asset route merged afterwards carries the anonymous policy alone.
    application.merge(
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
    kiban::cors::credentialed_with_origin(origin)
}

/// Any origin, never credentials. Browsers refuse a `*` answer to a request
/// that carries cookies, so a cross-origin reader gets exactly what an
/// anonymous request already gets.
fn anonymous() -> CorsLayer {
    kiban::cors::anonymous()
}

#[cfg(test)]
mod tests;
