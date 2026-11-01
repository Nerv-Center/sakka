use super::*;
use axum::body::Body;
use axum::http::header::{
    ACCESS_CONTROL_ALLOW_CREDENTIALS, ACCESS_CONTROL_ALLOW_ORIGIN, ACCESS_CONTROL_REQUEST_METHOD,
    ORIGIN,
};
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use axum::routing::{any, get};
use tower::ServiceExt;

const SITE: &str = "http://localhost:4890";

/// An editor preview frame is sandboxed without `allow-same-origin`, so the
/// browser sends this for every request the frame makes.
const SANDBOXED: &str = "null";

/// The shape `bootstrap::run` composes: API routes, the published site as the
/// fallback, and the published static assets.
fn app() -> Router {
    apply(
        Router::new()
            .route("/api/auth/me", get(|| async { "{}" }))
            .fallback(|| async { "page" }),
        any(|| async { "asset" }),
        SITE,
        "127.0.0.1",
        4890,
    )
}

async fn send(method: Method, path: &str, origin: &str) -> Response {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(ORIGIN, origin)
        .header(ACCESS_CONTROL_REQUEST_METHOD, "GET")
        .body(Body::empty())
        .unwrap();
    app().oneshot(request).await.unwrap()
}

#[tokio::test]
async fn sandboxed_preview_can_load_published_fonts_and_stylesheets() {
    for path in [
        "/static/themes/vanilla-base/fonts/inter-variable.woff2",
        "/static/fonts/inter-variable.woff2",
        "/static/themes/vanilla-base/style.css",
    ] {
        let response = send(Method::GET, path, SANDBOXED).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(
            response.headers().get(ACCESS_CONTROL_ALLOW_ORIGIN),
            Some(&HeaderValue::from_static("*")),
            "{path}: a browser accepts a font for origin null only with `*` or `null`"
        );
        assert!(
            !response
                .headers()
                .contains_key(ACCESS_CONTROL_ALLOW_CREDENTIALS),
            "{path}: public assets never grant credentials"
        );
    }
}

#[tokio::test]
async fn sandboxed_preview_gets_no_access_to_the_application() {
    for (method, path) in [
        (Method::GET, "/api/auth/me"),
        (Method::OPTIONS, "/api/auth/me"),
        (Method::GET, "/blogs/example/"),
    ] {
        let response = send(method.clone(), path, SANDBOXED).await;
        let allowed = response.headers().get(ACCESS_CONTROL_ALLOW_ORIGIN);
        assert!(
            allowed.is_none_or(|origin| origin != SANDBOXED && origin != "*"),
            "{method} {path} must not allow origin null: {allowed:?}"
        );
    }

    // The configured origin keeps its credentialed access.
    let response = send(Method::GET, "/api/auth/me", SITE).await;
    assert_eq!(response.headers()[ACCESS_CONTROL_ALLOW_ORIGIN], SITE);
    assert_eq!(response.headers()[ACCESS_CONTROL_ALLOW_CREDENTIALS], "true");
}
