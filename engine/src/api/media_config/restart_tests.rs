//! The media config GET, PUT and DELETE responses list the backends whose
//! saved definition differs from the one the running server loaded at
//! startup, until the definition is put back.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

const URI: &str = "/media/config";
const BASE: &str = "title = \"Test\"\nbase_url = \"http://localhost\"\n";

struct Server {
    state: Arc<crate::serve::AppState>,
    token: String,
    _tmp: tempfile::TempDir,
}

/// Writes `toml` as `sakka.toml`, then starts a test server that loaded it.
async fn server(toml: &str) -> Server {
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
    let state = Arc::new(crate::serve::AppState {
        api_token_hash: Some(crate::api::auth::hash_password("separate-global-token").unwrap()),
        startup_media_backends: super::MediaBackendDefinitions::read(&loaded.media),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    Server {
        state,
        token,
        _tmp: tmp,
    }
}

/// Sends `method` to the media config endpoint and returns the response's
/// `restart_required`.
async fn restart_list(
    server: &Server,
    method: &str,
    body: Option<serde_json::Value>,
) -> serde_json::Value {
    let request = Request::builder()
        .method(method)
        .uri(URI)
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
    assert_eq!(
        status,
        StatusCode::OK,
        "{method} {URI}: {}",
        String::from_utf8_lossy(&bytes)
    );
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    json["restart_required"].clone()
}

#[tokio::test]
async fn a_fresh_server_with_an_unchanged_file_lists_nothing() {
    let server = server(BASE).await;

    assert_eq!(
        restart_list(&server, "GET", None).await,
        serde_json::json!([])
    );
}

#[tokio::test]
async fn an_edited_backend_is_listed_by_the_put_and_a_later_get() {
    let server = server(BASE).await;

    let edited = serde_json::json!({
        "name": "local", "type": "local", "public_url": "https://cdn.example"
    });
    assert_eq!(
        restart_list(&server, "PUT", Some(edited)).await,
        serde_json::json!(["local"])
    );
    assert_eq!(
        restart_list(&server, "GET", None).await,
        serde_json::json!(["local"])
    );
}

#[tokio::test]
async fn an_added_backend_is_listed() {
    let server = server(BASE).await;

    let added = serde_json::json!({ "name": "archive", "type": "local" });
    assert_eq!(
        restart_list(&server, "PUT", Some(added)).await,
        serde_json::json!(["archive"])
    );
    assert_eq!(
        restart_list(&server, "GET", None).await,
        serde_json::json!(["archive"])
    );
}

#[tokio::test]
async fn a_removed_backend_is_listed_after_the_saved_ones() {
    let server = server(&format!(
        "{BASE}[media.backends.local]\ntype = \"local\"\n\n[media.backends.old]\ntype = \"local\"\n"
    ))
    .await;

    let added = serde_json::json!({ "name": "zz-new", "type": "local" });
    assert_eq!(
        restart_list(&server, "PUT", Some(added)).await,
        serde_json::json!(["zz-new"])
    );
    let removed = serde_json::json!({ "name": "old" });
    assert_eq!(
        restart_list(&server, "DELETE", Some(removed)).await,
        serde_json::json!(["zz-new", "old"])
    );
    assert_eq!(
        restart_list(&server, "GET", None).await,
        serde_json::json!(["zz-new", "old"])
    );
}

#[tokio::test]
async fn putting_the_loaded_definition_back_clears_the_backend() {
    let server = server(BASE).await;

    let edited = serde_json::json!({
        "name": "local", "type": "local", "public_url": "https://cdn.example"
    });
    assert_eq!(
        restart_list(&server, "PUT", Some(edited)).await,
        serde_json::json!(["local"])
    );
    let restored = serde_json::json!({ "name": "local", "type": "local", "public_url": "" });
    assert_eq!(
        restart_list(&server, "PUT", Some(restored)).await,
        serde_json::json!([])
    );
    assert_eq!(
        restart_list(&server, "GET", None).await,
        serde_json::json!([])
    );
}

#[tokio::test]
async fn a_changed_access_key_lists_the_backend() {
    let server = server(&format!(
        "{BASE}[media.backends.local]\ntype = \"local\"\n\n[media.backends.archive]\ntype = \"s3\"\nbucket = \"media\"\n"
    ))
    .await;

    let rekeyed = serde_json::json!({ "name": "archive", "type": "s3", "access_key": "new-key" });
    assert_eq!(
        restart_list(&server, "PUT", Some(rekeyed)).await,
        serde_json::json!(["archive"])
    );
}

#[tokio::test]
async fn moving_a_flat_config_into_named_backends_lists_only_the_new_one() {
    let server = server(&format!(
        "{BASE}[media]\nbackend = \"local\"\npublic_url = \"https://cdn.example\"\n"
    ))
    .await;

    let added = serde_json::json!({ "name": "archive", "type": "local" });
    assert_eq!(
        restart_list(&server, "PUT", Some(added)).await,
        serde_json::json!(["archive"])
    );
}
