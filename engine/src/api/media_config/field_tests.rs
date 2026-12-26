//! Saving a backend: an empty field clears it, an omitted field keeps it, and an S3 backend missing a setting it needs to start is refused.

use axum::http::StatusCode;

use super::test_server::{BASE, send, server};

const ARCHIVE: &str = "title = \"Test\"\nbase_url = \"http://localhost\"\n[media.backends.local]\ntype = \"local\"\n\n[media.backends.archive]\ntype = \"s3\"\nendpoint = \"https://s3.example\"\nbucket = \"media\"\nregion = \"eu-1\"\naccess_key = \"stored-access\"\nsecret_key = \"stored-secret\"\npublic_url = \"https://media.example\"\n";

/// The saved `sakka.toml`, byte for byte.
fn saved_toml(server: &super::test_server::Server) -> String {
    std::fs::read_to_string(server.tmp.path().join("sakka.toml")).unwrap()
}

fn backend<'a>(json: &'a serde_json::Value, name: &str) -> Option<&'a serde_json::Value> {
    json["backends"]
        .as_array()?
        .iter()
        .find(|backend| backend["name"].as_str() == Some(name))
}

#[tokio::test]
async fn a_blank_region_clears_the_stored_region() {
    let server = server(ARCHIVE).await;

    let (status, json) = send(
        &server,
        "PUT",
        Some(serde_json::json!({"name":"archive","type":"s3","region":""})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{json}");
    assert_eq!(
        backend(&json, "archive").unwrap()["region"],
        serde_json::Value::Null
    );

    let (status, json) = send(&server, "GET", None).await;
    assert_eq!(status, StatusCode::OK, "{json}");
    assert_eq!(
        backend(&json, "archive").unwrap()["region"],
        serde_json::Value::Null
    );
}

#[tokio::test]
async fn an_omitted_secret_keeps_the_stored_secret() {
    let server = server(ARCHIVE).await;

    let (status, json) = send(
        &server,
        "PUT",
        Some(serde_json::json!({
            "name":"archive",
            "type":"s3",
            "endpoint":"https://s3.other.example"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{json}");
    assert_eq!(backend(&json, "archive").unwrap()["has_access_key"], true);
    assert_eq!(backend(&json, "archive").unwrap()["has_secret_key"], true);

    let config = sakka_content::config::SiteConfig::load(server.tmp.path()).unwrap();
    let archive = &config.media.backends["archive"];
    assert_eq!(archive.access_key.as_deref(), Some("stored-access"));
    assert_eq!(archive.secret_key.as_deref(), Some("stored-secret"));
    assert_eq!(
        archive.endpoint.as_deref(),
        Some("https://s3.other.example")
    );
}

#[tokio::test]
async fn a_blank_required_field_is_refused_and_nothing_is_saved() {
    let server = server(ARCHIVE).await;
    let before = saved_toml(&server);

    let (status, json) = send(
        &server,
        "PUT",
        Some(serde_json::json!({"name":"archive","type":"s3","bucket":""})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        json,
        serde_json::json!({"error":"S3 backend 'archive' needs a bucket."})
    );
    assert_eq!(saved_toml(&server), before);

    let (status, json) = send(&server, "GET", None).await;
    assert_eq!(status, StatusCode::OK, "{json}");
    assert_eq!(backend(&json, "archive").unwrap()["bucket"], "media");
}

#[tokio::test]
async fn a_new_s3_backend_without_a_secret_key_is_refused() {
    let server = server(BASE).await;
    let before = saved_toml(&server);

    let (status, json) = send(
        &server,
        "PUT",
        Some(serde_json::json!({
            "name":"fresh",
            "type":"s3",
            "endpoint":"https://s3.example",
            "bucket":"media",
            "access_key":"k",
            "public_url":"https://media.example"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        json,
        serde_json::json!({"error":"S3 backend 'fresh' needs a secret key."})
    );
    assert_eq!(saved_toml(&server), before);

    let (status, json) = send(&server, "GET", None).await;
    assert_eq!(status, StatusCode::OK, "{json}");
    assert!(backend(&json, "fresh").is_none());
}

#[tokio::test]
async fn a_new_s3_backend_with_every_setting_is_saved() {
    let server = server(BASE).await;

    let (status, json) = send(
        &server,
        "PUT",
        Some(serde_json::json!({
            "name":"fresh",
            "type":"s3",
            "endpoint":"https://s3.example",
            "bucket":"media",
            "access_key":"k",
            "secret_key":"s",
            "public_url":"https://media.example"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{json}");
    assert_eq!(backend(&json, "fresh").unwrap()["has_access_key"], true);
    assert_eq!(backend(&json, "fresh").unwrap()["has_secret_key"], true);
    assert_eq!(
        backend(&json, "fresh").unwrap()["region"],
        serde_json::Value::Null
    );
}

#[tokio::test]
async fn storage_changes_are_logged_by_action_and_name_only() {
    let toml = format!(
        "{BASE}[media.backends.local]\ntype = 'local'\n[media.backends.archive]\ntype = 'local'\n"
    );
    let running = server(&toml).await;
    let cold = serde_json::json!({
        "name": "cold", "type": "s3", "endpoint": "https://logged-endpoint.example",
        "bucket": "logged-bucket", "access_key": "logged-access-key",
        "secret_key": "logged-secret-key", "public_url": "https://logged-url.example",
    });
    for (method, body) in [
        ("PUT", cold),
        ("DELETE", serde_json::json!({ "name": "cold" })),
        ("PATCH", serde_json::json!({ "name": "archive" })),
        ("PATCH", serde_json::json!({ "name": "archive" })),
        ("PATCH", serde_json::json!({ "name": "missing" })),
    ] {
        let refused = body["name"] == "missing";
        let (status, answer) = send(&running, method, Some(body)).await;
        assert_eq!(status.is_success(), !refused, "{method}: {answer}");
    }
    let mut rows = sakka_db::audit::list(&running.state.pool, 50, 0)
        .await
        .unwrap();
    rows.retain(|row| row.action.starts_with("storage."));
    rows.reverse();
    let logged: Vec<_> = rows
        .iter()
        .map(|row| {
            assert!(row.user_id.is_some());
            assert_eq!(row.resource_type.as_deref(), Some("settings"));
            assert_eq!(row.detail, None);
            (row.action.as_str(), row.resource_id.as_deref().unwrap())
        })
        .collect();
    assert_eq!(
        logged,
        [
            ("storage.save", "cold"),
            ("storage.remove", "cold"),
            ("storage.default", "archive"),
        ]
    );
}
