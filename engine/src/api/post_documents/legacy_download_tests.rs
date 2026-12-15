#![allow(
    clippy::unwrap_in_result,
    reason = "a broken fixture should panic, not return an error the code under test handles"
)]
use super::*;
use crate::api::rbac_http_test::{
    create_test_user, get_request, grant_space_role, make_state, seed_space,
};
use axum::{body::to_bytes, http::StatusCode};
use tempfile::TempDir;
use tower::ServiceExt;

struct ReadGate {
    started: tokio::sync::oneshot::Sender<std::thread::ThreadId>,
    resume: std::sync::mpsc::Receiver<()>,
}
type ReadGateKey = (tokio::runtime::Id, std::path::PathBuf);
static READ_GATES: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<ReadGateKey, ReadGate>>,
> = std::sync::OnceLock::new();

pub(crate) fn hold_source_read(
    project: &std::path::Path,
) -> (
    tokio::sync::oneshot::Receiver<std::thread::ThreadId>,
    std::sync::mpsc::Sender<()>,
) {
    let (started, reached) = tokio::sync::oneshot::channel();
    let (resume, released) = std::sync::mpsc::channel();
    let mut gates = READ_GATES.get_or_init(Default::default).lock().unwrap();
    gates.retain(|_, gate| !gate.started.is_closed());
    gates.insert(
        (tokio::runtime::Handle::current().id(), project.into()),
        ReadGate {
            started,
            resume: released,
        },
    );
    (reached, resume)
}

pub(super) fn pause_source_read(project: &std::path::Path) -> Result<(), DocumentError> {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return Ok(());
    };
    let gate = READ_GATES
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .remove(&(runtime.id(), project.into()));
    if let Some(gate) = gate {
        let _ = gate.started.send(std::thread::current().id());
        gate.resume
            .recv_timeout(sakka_db::test_support::HANG_LIMIT)
            .map_err(|error| DocumentError::Storage(error.into()))?;
    }
    Ok(())
}

#[tokio::test]
async fn exact_legacy_bytes_include_invalid_utf8_header_and_mixed_line_endings() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (owner, token) = create_test_user(
        &state.pool,
        "raw-download-owner",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, owner, "news", "author").await;
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "news",
        "general",
        "raw",
        owner,
        true,
        "private",
    )
    .await;
    let path = tmp.path().join("content/news/general/raw.typ");
    let mut expected = b"---\r\nunknown = [\ninvalid = ".to_vec();
    expected.push(0xff);
    expected.extend_from_slice(b"\r\n---\n");
    expected.resize(4 * 1024 * 1024, b'x');
    std::fs::write(&path, &expected).unwrap();
    let response = crate::api::router(state)
        .oneshot(get_request(
            "/spaces/news/post-documents/resolve/general/raw/source",
            Some(&token),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    assert_eq!(
        response.headers()["content-disposition"],
        "attachment; filename=\"source.typ\""
    );
    assert_eq!(
        response.headers()["content-type"],
        "application/octet-stream"
    );
    assert_eq!(
        to_bytes(response.into_body(), expected.len() + 1)
            .await
            .unwrap(),
        expected
    );
}

#[tokio::test]
async fn source_owner_denied_before_large_file_inspection_and_missing_is_not_found() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (owner, owner_token) =
        create_test_user(&state.pool, "raw-owner", sakka_db::users::Role::User).await;
    let (other, other_token) =
        create_test_user(&state.pool, "raw-other", sakka_db::users::Role::User).await;
    for user in [owner, other] {
        grant_space_role(&state.pool, user, "news", "author").await;
    }
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "news",
        "general",
        "raw",
        owner,
        true,
        "private",
    )
    .await;
    let path = tmp.path().join("content/news/general/raw.typ");
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len((MAX_SOURCE_BYTES + 1) as u64)
        .unwrap();
    let uri = "/spaces/news/post-documents/resolve/general/raw/source";
    let router = crate::api::router(state.clone());
    let denied = router
        .clone()
        .oneshot(get_request(uri, Some(&other_token)))
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    assert_eq!(denied.headers()["cache-control"], "no-store");
    let too_large = router
        .clone()
        .oneshot(get_request(uri, Some(&owner_token)))
        .await
        .unwrap();
    assert_eq!(too_large.status(), StatusCode::PAYLOAD_TOO_LARGE);
    std::fs::remove_file(&path).unwrap();
    let missing = router
        .oneshot(get_request(uri, Some(&owner_token)))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn managed_address_download_uses_saved_revision_not_mutable_mirror() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (owner, token) = create_test_user(
        &state.pool,
        "managed-raw-owner",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, owner, "news", "author").await;
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "news",
        "general",
        "raw",
        owner,
        true,
        "private",
    )
    .await;
    let path = tmp.path().join("content/news/general/raw.typ");
    let original = std::fs::read(&path).unwrap();
    let location = PostLocation {
        space: "news".into(),
        category: "general".into(),
        slug: "raw".into(),
    };
    sakka_db::test_support::post_from_file(
        &state.pool,
        sakka_db::test_support::writer(&state.pool, owner)
            .await
            .grant(),
        &location,
        std::str::from_utf8(&original).unwrap(),
    )
    .await
    .unwrap();
    std::fs::write(&path, b"external proposal").unwrap();
    let response = crate::api::router(state)
        .oneshot(get_request(
            "/spaces/news/post-documents/resolve/general/raw/source",
            Some(&token),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        to_bytes(response.into_body(), MAX_SOURCE_BYTES + 1)
            .await
            .unwrap(),
        original
    );
}

#[tokio::test]
async fn unindexed_source_requires_admin_with_write_membership() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (writer, writer_token) =
        create_test_user(&state.pool, "unindexed-writer", sakka_db::users::Role::User).await;
    let (admin, admin_token) =
        create_test_user(&state.pool, "unindexed-admin", sakka_db::users::Role::Admin).await;
    for user in [writer, admin] {
        grant_space_role(&state.pool, user, "news", "author").await;
    }
    let dir = tmp.path().join("content/news/general");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("raw.typ"), b"unindexed").unwrap();
    let uri = "/spaces/news/post-documents/resolve/general/raw/source";
    let router = crate::api::router(state);
    assert_eq!(
        router
            .clone()
            .oneshot(get_request(uri, Some(&writer_token)))
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let allowed = router
        .oneshot(get_request(uri, Some(&admin_token)))
        .await
        .unwrap();
    assert_eq!(allowed.status(), StatusCode::OK);
    assert_eq!(
        to_bytes(allowed.into_body(), 100).await.unwrap(),
        b"unindexed"[..]
    );
}

#[cfg(target_os = "windows")]
#[tokio::test]
async fn linked_source_and_case_alias_are_rejected() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (admin, token) =
        create_test_user(&state.pool, "path-admin", sakka_db::users::Role::Admin).await;
    grant_space_role(&state.pool, admin, "news", "author").await;
    let dir = tmp.path().join("content/news/general");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Raw.typ"), b"secret").unwrap();
    let router = crate::api::router(state);
    let response = router
        .oneshot(get_request(
            "/spaces/news/post-documents/resolve/general/raw/source",
            Some(&token),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[cfg(target_os = "linux")]
#[test]
fn pinned_reader_rejects_file_and_parent_symlinks() {
    use std::os::unix::fs::symlink;
    let tmp = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    let location = PostLocation {
        space: "news".into(),
        category: "general".into(),
        slug: "raw".into(),
    };
    let dir = tmp.path().join("content/news/general");
    std::fs::create_dir_all(&dir).unwrap();
    let secret = outside.path().join("secret.typ");
    std::fs::write(&secret, b"private").unwrap();
    symlink(&secret, dir.join("raw.typ")).unwrap();
    assert!(read_legacy_bytes(tmp.path(), &location).is_err());
    std::fs::remove_file(dir.join("raw.typ")).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    symlink(outside.path(), &dir).unwrap();
    assert!(read_legacy_bytes(tmp.path(), &location).is_err());
}

#[test]
fn source_address_rejects_portable_device_and_alias_names_before_open() {
    for bad in [
        "CON",
        "NUL",
        "COM1",
        "LPT9",
        "stream:ads",
        "trailing.",
        "trailing ",
        "a%2fb",
    ] {
        let location = PostLocation {
            space: "news".into(),
            category: "general".into(),
            slug: bad.into(),
        };
        assert!(validate_file_address(&location).is_err(), "{bad}");
    }
}
