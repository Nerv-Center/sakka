//! A test server over the media config routes, authenticated as an operator's API token.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

pub(super) const URI: &str = "/media/config";
pub(super) const BASE: &str = "title = \"Test\"\nbase_url = \"http://localhost\"\n";

pub(super) struct Server {
    pub(super) state: Arc<crate::serve::AppState>,
    pub(super) token: String,
    pub(super) tmp: tempfile::TempDir,
}

/// Writes `toml` as `sakka.toml`, then starts a test server that loaded it.
pub(super) async fn server(toml: &str) -> Server {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let operator = sakka_db::users::create(
        &pool,
        "media-restart-operator",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::operators::grant(&pool, operator).await.unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::api_tokens::create(
        &pool,
        operator,
        "media-restart-token",
        &sakka_auth::sha256_hex(&token),
        "user",
        None,
    )
    .await
    .unwrap();
    std::fs::write(tmp.path().join("sakka.toml"), toml).unwrap();
    let loaded = sakka_content::config::SiteConfig::load(tmp.path()).unwrap();
    let base = crate::serve::test_app_state(tmp.path(), pool).await;
    let media_backends = loaded
        .media
        .resolved_backends()
        .into_iter()
        .filter(|(_, definition)| definition.backend_type == "local")
        .map(|(name, _)| (name, base.backend("local").unwrap().clone()))
        .collect();
    let state = Arc::new(crate::serve::AppState {
        media_backends,
        default_backend: loaded.media.default_backend_name().to_owned(),
        api_token_hash: Some(crate::api::auth::hash_password("separate-global-token").unwrap()),
        startup_media_backends: super::MediaBackendDefinitions::read(&loaded.media),
        ..base
    });
    Server { state, token, tmp }
}

/// Sends `method` to the media config endpoint and returns the status and the JSON body.
pub(super) async fn send(
    server: &Server,
    method: &str,
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    send_to(server, method, URI, body).await
}

pub(super) async fn send_to(
    server: &Server,
    method: &str,
    uri: &str,
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {}", server.token));
    let request = match body {
        Some(body) => request
            .header("content-type", "application/json")
            .body(Body::from(body.to_string())),
        None => request.body(Body::empty()),
    }
    .unwrap();
    let response = crate::api::router(server.state.clone())
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    (status, json)
}
