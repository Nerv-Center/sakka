//! The media config GET, PUT and DELETE responses list the backends whose
//! saved definition differs from the one the running server loaded at
//! startup, until the definition is put back.

use axum::http::StatusCode;

use super::test_server::{BASE, Server, send, server};

/// Sends `method` to the media config endpoint and returns the response's
/// `restart_required`.
async fn restart_list(
    server: &Server,
    method: &str,
    body: Option<serde_json::Value>,
) -> serde_json::Value {
    let (status, json) = send(server, method, body).await;
    assert_eq!(status, StatusCode::OK, "{method}: {json}");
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
        "{BASE}[media.backends.local]\ntype = \"local\"\n\n[media.backends.archive]\ntype = \"s3\"\nendpoint = \"https://s3.example\"\nbucket = \"media\"\naccess_key = \"stored-access\"\nsecret_key = \"stored-secret\"\npublic_url = \"https://media.example\"\n"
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
