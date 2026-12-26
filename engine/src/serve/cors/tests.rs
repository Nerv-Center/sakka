use super::*;
use axum::body::{Body, to_bytes};
use axum::extract::Path;
use axum::http::header::{
    ACCESS_CONTROL_ALLOW_CREDENTIALS, ACCESS_CONTROL_ALLOW_METHODS, ACCESS_CONTROL_ALLOW_ORIGIN,
    ACCESS_CONTROL_REQUEST_METHOD, CONTENT_TYPE, ORIGIN,
};
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use axum::routing::{any, get};
use tower::ServiceExt;

const SITE: &str = "http://localhost:4890";

/// An editor preview frame is sandboxed without `allow-same-origin`, so the
/// browser sends this for every request the frame makes.
const SANDBOXED: &str = "null";

const FOREIGN: &str = "https://foreign.example";

/// The shape `bootstrap::run` composes: API routes, the published site as the
/// fallback, and the published static assets.
fn app() -> Router {
    apply(
        Router::new()
            .route("/api/auth/me", get(|| async { "{}" }))
            .route(
                "/api/preview/assets/{token}/{theme}/{*path}",
                get(|Path(file): Path<(String, String, String)>| async move { file.2 }),
            )
            .route("/api/preview/html/{token}", get(|| async { "html" }))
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
async fn sandboxed_preview_can_load_fonts_and_stylesheets() {
    for path in [
        "/api/preview/assets/token/vanilla-base/fonts/inter-variable.woff2",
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
            "{path}: assets never grant credentials"
        );
    }
}

/// The real routes find their access rule by the matched route, so a preview
/// file must reach them exactly as any other request does.
#[tokio::test]
async fn preview_loads_a_font_through_the_real_routes() {
    const FONT: &[u8] = b"font bytes";
    let site = tempfile::TempDir::new().unwrap();
    std::fs::write(
        site.path().join("sakka.toml"),
        "title = 'Test'\nbase_url = 'http://localhost'\n",
    )
    .unwrap();
    let fonts = site.path().join("themes/proof/static/fonts");
    std::fs::create_dir_all(&fonts).unwrap();
    std::fs::write(fonts.join("proof.woff2"), FONT).unwrap();
    std::fs::write(fonts.join("../style.css"), "body {}").unwrap();
    let pool = sakka_db::test_support::pool().await;
    let state = std::sync::Arc::new(crate::serve::test_app_state(site.path(), pool).await);
    let app = apply(
        Router::new().nest("/api", crate::api::router(state)),
        any(|| async { "asset" }),
        SITE,
        "127.0.0.1",
        4890,
    );

    let stored = Request::builder()
        .method(Method::POST)
        .uri("/api/preview/html")
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"theme":"proof","html":"<p>Post</p>"}"#))
        .unwrap();
    let stored = app.clone().oneshot(stored).await.unwrap();
    assert_eq!(stored.status(), StatusCode::OK);
    let stored = to_bytes(stored.into_body(), 64 * 1024).await.unwrap();
    let stored: serde_json::Value = serde_json::from_slice(&stored).unwrap();
    let token = stored["token"].as_str().unwrap();

    let get = |path: String| {
        let request = Request::builder()
            .uri(path)
            .header(ORIGIN, SANDBOXED)
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(request)
    };
    let font = get(format!(
        "/api/preview/assets/{token}/proof/fonts/proof.woff2"
    ))
    .await
    .unwrap();
    assert_eq!(font.status(), StatusCode::OK);
    assert_eq!(font.headers()[ACCESS_CONTROL_ALLOW_ORIGIN], "*");
    let font = to_bytes(font.into_body(), 64 * 1024).await.unwrap();
    assert_eq!(font.as_ref(), FONT);

    // The page of the same preview holds the post and stays closed to others.
    let page = get(format!("/api/preview/html/{token}")).await.unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    assert_ne!(
        page.headers().get(ACCESS_CONTROL_ALLOW_ORIGIN),
        Some(&HeaderValue::from_static("*"))
    );
}

#[tokio::test]
async fn preview_files_never_grant_credentials_or_writes() {
    let path = "/api/preview/assets/token/vanilla-base/style.css";
    for origin in [SANDBOXED, FOREIGN, SITE] {
        for method in [Method::GET, Method::OPTIONS, Method::POST] {
            let response = send(method.clone(), path, origin).await;
            assert!(
                !response
                    .headers()
                    .contains_key(ACCESS_CONTROL_ALLOW_CREDENTIALS),
                "{method} from {origin}"
            );
            let allowed = response.headers().get(ACCESS_CONTROL_ALLOW_METHODS);
            assert!(
                allowed.is_none_or(|methods| methods == "GET,HEAD"),
                "{method} from {origin}: {allowed:?}"
            );
        }
        let refused = send(Method::POST, path, origin).await;
        assert_eq!(refused.status(), StatusCode::METHOD_NOT_ALLOWED, "{origin}");
    }
}

#[tokio::test]
async fn other_origins_get_no_access_to_the_application() {
    for (method, path) in [
        (Method::GET, "/api/auth/me"),
        (Method::OPTIONS, "/api/auth/me"),
        (Method::GET, "/api/preview/html/token"),
        (Method::GET, "/api/preview/assets"),
        (Method::GET, "/api/preview/../auth/me"),
        (Method::GET, "/blogs/example/"),
    ] {
        for origin in [SANDBOXED, FOREIGN] {
            let response = send(method.clone(), path, origin).await;
            let allowed = response.headers().get(ACCESS_CONTROL_ALLOW_ORIGIN);
            assert!(
                allowed.is_none_or(|allowed| allowed == SITE),
                "{method} {path} must not allow origin {origin}: {allowed:?}"
            );
        }
    }

    // The configured origin keeps its credentialed access.
    let response = send(Method::GET, "/api/auth/me", SITE).await;
    assert_eq!(response.headers()[ACCESS_CONTROL_ALLOW_ORIGIN], SITE);
    assert_eq!(response.headers()[ACCESS_CONTROL_ALLOW_CREDENTIALS], "true");
}
