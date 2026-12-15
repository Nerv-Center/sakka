//! Registered handlers retain admitted writes, but do not retain incomplete uploads.

use axum::body::{Body, Bytes};
use axum::http::Request;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;
use tokio::sync::{Notify, mpsc};
use tower::ServiceExt;

pub(crate) async fn operator() -> (tempfile::TempDir, Arc<crate::serve::AppState>, i64, String) {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "mutation-operator",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::operators::grant(&state.pool, id).await.unwrap();
    std::fs::create_dir_all(tmp.path().join("themes/owned/static/fonts")).unwrap();
    (tmp, state, id, session)
}

struct UploadBody {
    input: mpsc::Receiver<Result<Bytes, std::io::Error>>,
    read: Arc<Notify>,
    dropped: Arc<AtomicBool>,
}

#[cfg(unix)]
#[tokio::test]
async fn a_special_theme_file_is_refused_without_waiting_for_a_pipe_reader() {
    use std::os::unix::fs::FileTypeExt;
    let (tmp, state, _, session) = operator().await;
    let path = tmp.path().join("themes/owned/static/special.css");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let response = tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        crate::api::router(state).oneshot(crate::api::rbac_http_test::put_request(
            "/themes/owned/files/static/special.css",
            Some(&session),
            serde_json::json!({"content":"body {}"}),
        )),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        response.status(),
        axum::http::StatusCode::INTERNAL_SERVER_ERROR
    );
    assert!(
        std::fs::symlink_metadata(path)
            .unwrap()
            .file_type()
            .is_fifo()
    );
}

#[tokio::test]
async fn queued_font_deletion_rechecks_credentials_and_operator_authority() {
    for revoke_operator in [false, true] {
        let (tmp, state, id, session) = operator().await;
        let path = tmp.path().join("themes/owned/static/fonts/retained.woff2");
        std::fs::write(&path, b"existing font").unwrap();
        let (started, resume) = crate::api::auth::credential_race_tests::install(
            "font-delete-admission",
            &state.project_dir.to_string_lossy(),
        );
        let request = Request::builder()
            .method("DELETE")
            .uri("/themes/owned/fonts/retained.woff2")
            .header("cookie", format!("sakka_session={session}"))
            .body(Body::empty())
            .unwrap();
        let caller = tokio::spawn(crate::api::router(state.clone()).oneshot(request));
        tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
            .await
            .unwrap()
            .unwrap();
        if revoke_operator {
            sakka_db::operators::revoke(&state.pool, id).await.unwrap();
        } else {
            sakka_db::sessions::delete_for_user(&state.pool, id)
                .await
                .unwrap();
        }
        resume.send(()).unwrap();
        let response = caller.await.unwrap().unwrap();
        assert!(
            matches!(response.status().as_u16(), 401 | 403),
            "queued deletion survived revocation (operator={revoke_operator}): {}",
            response.status()
        );
        assert_eq!(std::fs::read(path).unwrap(), b"existing font");
    }
}

impl tokio_stream::Stream for UploadBody {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        let next = self.input.poll_recv(cx);
        if matches!(next, std::task::Poll::Ready(Some(_))) {
            self.read.notify_one();
        }
        next
    }
}

impl Drop for UploadBody {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn cancelling_an_incomplete_font_upload_releases_its_body_without_writing() {
    let (tmp, state, _, session) = operator().await;
    let (input, receiver) = mpsc::channel(1);
    input.send(Ok(Bytes::from_static(
        b"--held\r\nContent-Disposition: form-data; name=\"font\"; filename=\"held.woff2\"\r\nContent-Type: font/woff2\r\n\r\nwOF2"
    ))).await.unwrap();
    let read = Arc::new(Notify::new());
    let dropped = Arc::new(AtomicBool::new(false));
    let request = Request::builder()
        .method("POST")
        .uri("/themes/owned/fonts")
        .header("cookie", format!("sakka_session={session}"))
        .header("content-type", "multipart/form-data; boundary=held")
        .body(Body::from_stream(UploadBody {
            input: receiver,
            read: read.clone(),
            dropped: dropped.clone(),
        }))
        .unwrap();
    let caller = tokio::spawn(crate::api::router(state).oneshot(request));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, read.notified())
        .await
        .unwrap();
    assert!(
        !caller.is_finished(),
        "the handler must still need the remaining body"
    );
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());
    assert!(
        dropped.load(Ordering::SeqCst),
        "a cancelled upload retained its request body"
    );
    assert!(
        !tmp.path()
            .join("themes/owned/static/fonts/held.woff2")
            .exists()
    );
    drop(input);
}

#[tokio::test]
async fn an_incomplete_field_after_a_theme_archive_never_starts_installation() {
    use std::io::Write;
    let (tmp, state, _, session) = operator().await;
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    archive
        .start_file("theme.toml", zip::write::SimpleFileOptions::default())
        .unwrap();
    archive
        .write_all(b"name = \"Pending\"\ninherits = \"vanilla-base\"\n")
        .unwrap();
    let archive = archive.finish().unwrap().into_inner();
    let mut bytes = b"--held\r\nContent-Disposition: form-data; name=\"theme\"; filename=\"pending.zip\"\r\nContent-Type: application/zip\r\n\r\n".to_vec();
    bytes.extend(archive);
    bytes.extend(b"\r\n--held\r\nContent-Disposition: form-data; name=\"later\"\r\n\r\nunfinished");
    let (input, receiver) = mpsc::channel(1);
    input.send(Ok(Bytes::from(bytes))).await.unwrap();
    let dropped = Arc::new(AtomicBool::new(false));
    let request = Request::builder()
        .method("POST")
        .uri("/themes/import")
        .header("cookie", format!("sakka_session={session}"))
        .header("content-type", "multipart/form-data; boundary=held")
        .body(Body::from_stream(UploadBody {
            input: receiver,
            read: Arc::new(Notify::new()),
            dropped: dropped.clone(),
        }))
        .unwrap();
    let mut caller = tokio::spawn(crate::api::router(state).oneshot(request));
    let premature = tokio::time::timeout(Duration::from_secs(2), &mut caller).await;
    assert!(
        premature.is_err(),
        "theme import completed before its multipart body was complete"
    );
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());
    assert!(dropped.load(Ordering::SeqCst));
    assert!(!tmp.path().join("themes/pending").exists());
    drop(input);
}

#[tokio::test]
async fn cancelled_theme_file_write_keeps_credential_revocation_waiting() {
    let (tmp, state, id, session) = operator().await;
    let path = tmp.path().join("themes/owned/static/held.css");
    std::fs::write(&path, b"before").unwrap();
    let (started, resume) = crate::api::auth::credential_race_tests::install(
        "filesystem-write-applied",
        &state.project_dir.to_string_lossy(),
    );
    let content = "x".repeat(256 * 1024);
    let request = crate::api::rbac_http_test::put_request(
        "/themes/owned/files/static/held.css",
        Some(&session),
        serde_json::json!({"content": content}),
    );
    let caller = tokio::spawn(crate::api::router(state.clone()).oneshot(request));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());
    let mut revoke = tokio::spawn({
        let pool = state.pool.clone();
        async move { sakka_db::sessions::delete_for_user(&pool, id).await }
    });
    let early = tokio::time::timeout(Duration::from_millis(200), &mut revoke).await;
    resume.send(()).unwrap();
    assert!(
        early.is_err(),
        "revocation finished while the admitted file write was blocked"
    );
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, revoke)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), content.as_bytes());
    assert!(
        sakka_db::sessions::find_for_user(&state.pool, &session)
            .await
            .unwrap()
            .is_none()
    );
}
