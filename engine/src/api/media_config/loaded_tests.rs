//! Each backend row says whether the running server loaded that backend at startup.

use axum::http::StatusCode;

use super::test_server::{BASE, send, server};

fn backend<'a>(json: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    json["backends"]
        .as_array()
        .unwrap()
        .iter()
        .find(|backend| backend["name"].as_str() == Some(name))
        .unwrap()
}

#[tokio::test]
async fn only_a_backend_added_since_startup_is_not_loaded() {
    let server = server(&format!(
        "{BASE}[media.backends.local]\ntype = \"local\"\n\n[media.backends.old]\ntype = \"local\"\n"
    ))
    .await;

    let (status, json) = send(&server, "GET", None).await;
    assert_eq!(status, StatusCode::OK, "{json}");
    assert_eq!(backend(&json, "local")["loaded"], true);
    assert_eq!(backend(&json, "old")["loaded"], true);

    let (status, json) = send(
        &server,
        "PUT",
        Some(serde_json::json!({"name":"added","type":"local"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{json}");
    assert_eq!(backend(&json, "added")["loaded"], false);
    assert_eq!(backend(&json, "local")["loaded"], true);
    assert_eq!(backend(&json, "old")["loaded"], true);

    let (status, json) = send(
        &server,
        "PUT",
        Some(serde_json::json!({
            "name":"old",
            "type":"local",
            "public_url":"https://cdn.example"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{json}");
    assert_eq!(backend(&json, "old")["loaded"], true);
}
