//! Operator selection and upload availability on the media config routes.

use axum::http::StatusCode;
use sakka_content::config::SiteConfig;
use serde_json::{Value, json};

use super::test_server::{BASE, Server, send, send_to, server};
use crate::api::media::destination::lease::{DestinationLease, LOCK_DIRECTORY};

const BACKENDS: &str = r#"
[media.backends.local]
type = "local"
public_url = "https://local.example"

[media.backends.archive]
type = "local"

[media.backends.cold]
type = "s3"
"#;

async fn select(server: &Server, name: &str) -> (StatusCode, Value) {
    send(server, "PATCH", Some(json!({ "name": name }))).await
}

async fn get_config(server: &Server) -> Value {
    let (status, body) = send(server, "GET", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

fn assert_selection(body: &Value, selected: &str, effective: Option<&str>) {
    assert_eq!(body["selected_upload_backend"], selected);
    assert_eq!(body.get("upload_default"), Some(&json!(effective)));
}

fn assert_available(body: &Value, name: &str, available: bool) {
    let backend = body["backends"]
        .as_array()
        .unwrap()
        .iter()
        .find(|backend| backend["name"] == name)
        .unwrap_or_else(|| panic!("missing backend {name}: {body}"));
    assert_eq!(backend["upload_available"], available);
}

#[tokio::test]
async fn operator_can_select_a_loaded_backend_and_the_choice_survives_restart() {
    let running = server(&format!("{BASE}{BACKENDS}")).await;
    let before = get_config(&running).await;
    assert_selection(&before, "local", Some("local"));
    assert_available(&before, "archive", true);
    assert_available(&before, "cold", false);
    let path = running.tmp.path().join("sakka.toml");
    let mut expected = SiteConfig::load(running.tmp.path()).unwrap();
    expected.media.default_upload_backend = Some("archive".into());

    let (status, chosen) = select(&running, "archive").await;
    assert_eq!(status, StatusCode::OK, "{chosen}");
    assert_selection(&chosen, "archive", Some("archive"));
    assert_eq!(chosen["default_backend"], before["default_backend"]);
    assert_eq!(chosen["backends"], before["backends"]);
    assert_eq!(chosen["restart_required"], json!([]));
    let actual = SiteConfig::load(running.tmp.path()).unwrap();
    let expected = toml::Value::try_from(expected).unwrap();
    let actual = toml::Value::try_from(actual).unwrap();
    assert_eq!(actual, expected);

    let saved = std::fs::read_to_string(&path).unwrap();
    let (status, repeated) = select(&running, "archive").await;
    assert_eq!(status, StatusCode::OK, "{repeated}");
    assert_eq!(repeated, chosen);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);

    let (status, list) = send_to(&running, "GET", "/media/backends", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["default_backend"], "local");

    let restarted = server(&saved).await;
    assert_eq!(get_config(&restarted).await, chosen);
}

#[tokio::test]
async fn selection_refuses_missing_unregistered_added_and_changed_backends() {
    let running = server(&format!("{BASE}{BACKENDS}")).await;
    let (status, edited) = send(
        &running,
        "PUT",
        Some(json!({
            "name": "local", "type": "local", "public_url": "https://changed.example"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_selection(&edited, "local", None);
    assert_available(&edited, "local", false);

    let (status, added) = send(
        &running,
        "PUT",
        Some(json!({ "name": "new", "type": "local" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{added}");
    assert_available(&added, "new", false);

    let path = running.tmp.path().join("sakka.toml");
    let before = std::fs::read(&path).unwrap();
    for name in ["missing", "cold", "new", "local"] {
        let (status, body) = select(&running, name).await;
        assert_eq!(status, StatusCode::CONFLICT, "{name}: {body}");
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    let (status, restored) = send(
        &running,
        "PUT",
        Some(json!({
            "name": "local", "type": "local", "public_url": "https://local.example"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_selection(&restored, "local", Some("local"));
    assert_available(&restored, "local", true);
    let (status, chosen) = select(&running, "local").await;
    assert_eq!(status, StatusCode::OK, "{chosen}");

    let (status, deleted) = send(&running, "DELETE", Some(json!({ "name": "archive" }))).await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_selection(&deleted, "local", Some("local"));
    assert_available(&deleted, "local", true);
}

#[tokio::test]
async fn editing_storage_does_not_create_destination_locks() {
    let running = server(&format!("{BASE}{BACKENDS}")).await;
    let project = running.tmp.path();
    let directory = project.join(LOCK_DIRECTORY);
    let (status, body) = send(
        &running,
        "PUT",
        Some(json!({ "name": "new", "type": "s3" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(!directory.exists());

    let _writer = DestinationLease::shared(project, "archive").await.unwrap();
    let lock = directory.join(sakka_auth::sha256_hex("new"));
    let (status, body) = send(
        &running,
        "PUT",
        Some(json!({ "name": "new", "type": "local" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!lock.exists());
    let (status, body) = send(&running, "DELETE", Some(json!({ "name": "new" }))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!lock.exists());
}

#[tokio::test]
async fn a_missing_override_stays_selected_after_restart_until_explicitly_replaced() {
    let running = server(&format!("{BASE}{BACKENDS}")).await;
    let (status, body) = select(&running, "archive").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mut saved = SiteConfig::load(running.tmp.path()).unwrap();
    saved.media.backends.remove("archive").unwrap();
    saved.save(running.tmp.path()).unwrap();
    let before = get_config(&running).await;
    assert_selection(&before, "archive", None);
    assert_available(&before, "local", true);
    assert_eq!(select(&running, "archive").await.0, StatusCode::CONFLICT);

    let saved = std::fs::read_to_string(running.tmp.path().join("sakka.toml")).unwrap();
    let restarted = server(&saved).await;
    assert_selection(&get_config(&restarted).await, "archive", None);
    let (status, replaced) = select(&restarted, "local").await;
    assert_eq!(status, StatusCode::OK, "{replaced}");
    assert_selection(&replaced, "local", Some("local"));
}

#[tokio::test]
async fn selecting_the_legacy_backend_preserves_its_flat_definition() {
    let running = server(&format!(
        "{BASE}[media]\nbackend = 'local'\npublic_url = 'https://local.example'\n",
    ))
    .await;
    let before = get_config(&running).await;
    assert_selection(&before, "local", Some("local"));
    let (status, body) = select(&running, "local").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(before, body);
    let config = SiteConfig::load(running.tmp.path()).unwrap();
    assert_eq!(
        config.media.default_upload_backend.as_deref(),
        Some("local")
    );
    assert!(config.media.backends.is_empty());
    assert_eq!(config.media.backend, "local");
    assert_eq!(
        config.media.public_url.as_deref(),
        Some("https://local.example")
    );
}

#[tokio::test]
async fn admin_media_config_paths_return_the_router_fallback() {
    let running = server(BASE).await;
    for uri in ["/admin/media/config", "/admin/media/config/default"] {
        let (status, body) = send_to(
            &running,
            "PUT",
            uri,
            Some(json!({ "name": "local", "type": "local" })),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}: {body}");
        assert_eq!(body, json!({ "error": "invalid or missing token" }));
    }
}

#[tokio::test]
async fn the_config_names_the_storage_of_private_uploads() {
    let s3_default = format!("{BASE}[media]\ndefault_upload_backend = 'cold'\n{BACKENDS}");
    let only_s3 = format!("{BASE}[media.backends.cold]\ntype = 's3'\n");
    for (toml, private) in [
        (format!("{BASE}{BACKENDS}"), Some("local")),
        (s3_default, Some("local")),
        (only_s3, None),
    ] {
        let running = server(&toml).await;
        let body = get_config(&running).await;
        assert_eq!(
            body.get("private_upload_default"),
            Some(&json!(private)),
            "{toml}"
        );
    }
}

#[tokio::test]
async fn the_config_names_the_storage_of_private_uploads_under_an_s3_default() {
    let private = |body: &Value| {
        ["private_upload_default", "private_upload_default_with_s3"]
            .map(|field| body.get(field).cloned())
    };
    let missing_default = format!("{BASE}[media]\ndefault_upload_backend = 'gone'\n{BACKENDS}");
    let running = server(&missing_default).await;
    assert_eq!(
        private(&get_config(&running).await),
        [Some(json!(null)), Some(json!("local"))]
    );

    let running = server(&format!("{BASE}{BACKENDS}")).await;
    let changed = json!({
        "name": "local", "type": "local", "public_url": "https://changed.example"
    });
    let (status, body) = send(&running, "PUT", Some(changed)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        private(&body),
        [Some(json!(null)), Some(json!("archive"))],
        "the default local storage waits for a restart"
    );

    let running = server(&format!("{BASE}[media.backends.cold]\ntype = 's3'\n")).await;
    assert_eq!(
        private(&get_config(&running).await),
        [Some(json!(null)), Some(json!(null))]
    );
}

#[tokio::test]
async fn the_backend_names_say_which_storages_are_s3() {
    let running = server(&format!("{BASE}{BACKENDS}")).await;
    let (status, list) = send_to(&running, "GET", "/media/backends", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["backends"], json!(["archive", "cold", "local"]));
    assert_eq!(list["s3_backends"], json!(["cold"]));
}
