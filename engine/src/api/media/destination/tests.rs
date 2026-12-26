//! Upload selection across config changes and real multipart requests.

use super::UploadSelection;
use crate::api::media_config::MediaBackendDefinitions;
use crate::api::rbac_http_test::{create_test_user, make_state};
use crate::serve::AppState;
use axum::body::{Body, Bytes, to_bytes};
use axum::http::{Request, StatusCode};
use sakka_content::config::{MediaConfig, SiteConfig};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;

mod open_body;
mod page_addresses;
mod private_space;
mod space_storage;

const SITE: &str = "title = 'Storage test'\nbase_url = 'http://localhost:8080'\n";
const BOTH_BACKENDS: &str = "
[media.backends.local]
type = 'local'
[media.backends.archive]
type = 'local'
";

fn save_config(project: &Path, media: &str) -> MediaConfig {
    std::fs::write(project.join("sakka.toml"), format!("{SITE}{media}")).unwrap();
    SiteConfig::load(project).unwrap().media
}

fn start_storage(state: &mut AppState, config: &MediaConfig) {
    state.default_backend = config.default_backend_name().into();
    state.startup_media_backends = MediaBackendDefinitions::read(config);
    let fake_client = state.backend("local").unwrap().clone();
    state.media_backends = config
        .resolved_backends()
        .into_keys()
        .map(|name| (name, fake_client.clone()))
        .collect();
}

#[tokio::test]
async fn legacy_and_named_startup_choices_keep_their_url_rules() {
    let project = tempfile::tempdir().unwrap();
    let mut state = make_state(project.path()).await;
    let state = Arc::get_mut(&mut state).unwrap();
    let legacy = save_config(project.path(), "[media]\nbackend = 'local'");
    start_storage(state, &legacy);
    let selection = UploadSelection::resolve(state, &legacy);
    assert_eq!(selection.selected, "local");
    assert_eq!(selection.effective.as_deref(), Some("local"));
    assert_eq!(selection.available, ["local"]);
    assert!(
        !toml::to_string(&legacy)
            .unwrap()
            .contains("default_upload_backend")
    );

    let named = save_config(project.path(), BOTH_BACKENDS);
    start_storage(state, &named);
    assert_eq!(
        UploadSelection::resolve(state, &named).effective.as_deref(),
        Some("local")
    );

    let mut alphabetical = save_config(
        project.path(),
        "[media.backends.archive]\ntype = 's3'\npublic_url = 'https://archive.example/'\n\
         [media.backends.remote]\ntype = 's3'\npublic_url = 'https://remote.example/'",
    );
    start_storage(state, &alphabetical);
    assert_eq!(
        UploadSelection::resolve(state, &alphabetical).selected,
        "archive"
    );
    alphabetical.default_upload_backend = Some("remote".into());
    let selection = UploadSelection::resolve(state, &alphabetical);
    assert_eq!(selection.effective.as_deref(), Some("remote"));
    assert_eq!(selection.available, ["archive", "remote"]);
    assert_eq!(alphabetical.default_backend_name(), "archive");
    assert_eq!(alphabetical.base_url(), "https://archive.example");
    assert_eq!(
        alphabetical.backend_base_url("remote"),
        "https://remote.example"
    );
}

#[tokio::test]
async fn selection_requires_saved_and_loaded_definitions_and_a_client() {
    let project = tempfile::tempdir().unwrap();
    let mut state = make_state(project.path()).await;
    let state = Arc::get_mut(&mut state).unwrap();
    let loaded = save_config(project.path(), BOTH_BACKENDS);
    start_storage(state, &loaded);
    let local_client = state.backend("local").unwrap().clone();

    let mut saved = loaded.clone();
    saved.backends.remove("local");
    let selection = UploadSelection::resolve(state, &saved);
    assert_eq!(selection.selected, "local");
    assert_eq!(selection.effective, None);
    assert_eq!(selection.available, ["archive"]);

    saved.backends = loaded.backends.clone();
    saved.backends.get_mut("local").unwrap().public_url = Some("https://changed.example".into());
    assert_eq!(UploadSelection::resolve(state, &saved).effective, None);
    saved.backends = loaded.backends.clone();
    assert_eq!(
        UploadSelection::resolve(state, &saved).effective.as_deref(),
        Some("local")
    );
    state.media_backends.remove("local");
    assert_eq!(UploadSelection::resolve(state, &saved).effective, None);

    let saved = save_config(
        project.path(),
        "[media]\ndefault_upload_backend = 'removed'\n[media.backends.archive]\ntype = 'local'",
    );
    state.media_backends.insert("local".into(), local_client);
    start_storage(state, &saved);
    assert_eq!(state.default_backend, "archive");
    let selection = UploadSelection::resolve(state, &saved);
    assert_eq!(selection.selected, "removed");
    assert_eq!(selection.effective, None);
    assert_eq!(selection.available, ["archive"]);
}

const BOUNDARY: &str = "sakka-destination";
fn text_part(name: &str, value: &str) -> String {
    format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
}

fn file_part(name: &str) -> String {
    format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\r\n%PDF-1.4 {name}\r\n"
    )
}

fn request(session: &str, body: Body) -> Request<Body> {
    Request::post("/media")
        .header("cookie", format!("sakka_session={session}"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
        .body(body)
        .unwrap()
}

async fn upload_fixture() -> (tempfile::TempDir, Arc<AppState>, String) {
    let project = tempfile::tempdir().unwrap();
    let mut state = make_state(project.path()).await;
    let config = save_config(project.path(), BOTH_BACKENDS);
    start_storage(Arc::get_mut(&mut state).unwrap(), &config);
    let (_, session) =
        create_test_user(&state.pool, "storage-admin", sakka_db::users::Role::Admin).await;
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES,
        "0",
    )
    .await
    .unwrap();
    (project, state, session)
}

#[tokio::test]
async fn multipart_refuses_stale_default_and_unavailable_explicit_destinations() {
    let (project, state, session) = upload_fixture().await;
    let app = crate::api::router(state.clone());
    save_config(
        project.path(),
        &format!("[media]\ndefault_upload_backend = 'archive'\n{BOTH_BACKENDS}"),
    );
    let stale = text_part("expected_default", "local");
    let explicit = text_part("backend", "local");
    let unloaded = text_part("backend", "unloaded");
    let unknown = text_part("backend", "unknown");
    for (setup, field, filename, status) in [
        (None, stale.as_str(), "stale.pdf", StatusCode::CONFLICT),
        (
            Some(
                "[media.backends.archive]\ntype = 'local'\n[media.backends.unloaded]\ntype = 'local'",
            ),
            "",
            "missing-default.pdf",
            StatusCode::CONFLICT,
        ),
        (None, explicit.as_str(), "removed.pdf", StatusCode::CONFLICT),
        (
            None,
            unloaded.as_str(),
            "unloaded.pdf",
            StatusCode::CONFLICT,
        ),
        (
            None,
            unknown.as_str(),
            "unknown.pdf",
            StatusCode::BAD_REQUEST,
        ),
    ] {
        if let Some(setup) = setup {
            save_config(project.path(), setup);
        }
        let body = format!("{field}{}--{BOUNDARY}--\r\n", file_part(filename));
        let response = app
            .clone()
            .oneshot(request(&session, Body::from(body)))
            .await
            .unwrap();
        assert_eq!(response.status(), status, "{filename}");
        if status == StatusCode::BAD_REQUEST {
            let body = to_bytes(response.into_body(), 4096).await.unwrap();
            assert!(String::from_utf8_lossy(&body).contains("Unknown backend: 'unknown'"));
        }
        assert!(
            sakka_db::media::find(&state.pool, filename)
                .await
                .unwrap()
                .is_none()
        );
        assert!(!project.path().join("media").join(filename).exists());
    }
    let body = format!(
        "{}{}--{BOUNDARY}--\r\n",
        text_part("backend", "archive"),
        file_part("named.pdf")
    );
    assert_eq!(
        app.oneshot(request(&session, Body::from(body)))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let row = sakka_db::media::find(&state.pool, "named.pdf")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.backend, "archive");
}

#[tokio::test]
async fn implicit_multipart_destination_survives_a_default_switch_between_files() {
    let (project, state, session) = upload_fixture().await;
    let app = crate::api::router(state.clone());
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(2);
    let first = format!(
        "{}{}--{BOUNDARY}\r\n",
        text_part("expected_default", "local"),
        file_part("first.pdf")
    );
    tx.send(Ok(Bytes::from(first))).await.unwrap();
    let body = Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx));
    let upload = tokio::spawn({
        let app = app.clone();
        let session = session.clone();
        async move { app.oneshot(request(&session, body)).await.unwrap() }
    });

    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        while sakka_db::media::find(&state.pool, "first.pdf")
            .await
            .unwrap()
            .is_none()
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("first file must be published before the next file is sent");

    // The choice stays without a lock on the storage. The first file still
    // holds one for a moment after its row appears.
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        while super::lease::DestinationLease::exclusive(project.path(), "local")
            .await
            .is_err()
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the storage must be free between two files");

    save_config(
        project.path(),
        &format!("[media]\ndefault_upload_backend = 'archive'\n{BOTH_BACKENDS}"),
    );
    let second = file_part("second.pdf");
    let second = second.strip_prefix(&format!("--{BOUNDARY}\r\n")).unwrap();
    tx.send(Ok(Bytes::from(format!("{second}--{BOUNDARY}--\r\n"))))
        .await
        .unwrap();
    drop(tx);
    let response = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, upload)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        super::lease::DestinationLease::exclusive(project.path(), "local")
            .await
            .is_ok()
    );
    for filename in ["first.pdf", "second.pdf"] {
        let row = sakka_db::media::find(&state.pool, filename)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.backend, "local", "{filename}");
    }

    let body = format!("{}--{BOUNDARY}--\r\n", file_part("next-batch.pdf"));
    let response = app
        .oneshot(request(&session, Body::from(body)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let row = sakka_db::media::find(&state.pool, "next-batch.pdf")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.backend, "archive");
}

#[tokio::test]
async fn multipart_file_named_expected_default_is_uploaded() {
    let (project, state, session) = upload_fixture().await;
    let filename = "named-field.pdf";
    let file = file_part(filename).replacen("name=\"file\"", "name=\"expected_default\"", 1);
    let body = format!(
        "{}{file}--{BOUNDARY}--\r\n",
        text_part("expected_default", "local")
    );
    let response = crate::api::router(state.clone())
        .oneshot(request(&session, Body::from(body)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let row = sakka_db::media::find(&state.pool, filename)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.backend, "local");
    assert!(project.path().join("media").join(filename).is_file());
}
