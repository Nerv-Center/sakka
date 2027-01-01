//! Upload authorization, storage disclosure and local video processing.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

#[test]
fn local_video_opt_in_is_exact_and_cannot_override_enforced_mode() {
    use super::local_video_tools_allowed;
    use baitai_media::confine::SandboxMode::{BestEffort, Enforced, Off};
    use std::ffi::OsStr;

    let enabled = Some(OsStr::new("1"));
    for mode in [Off, BestEffort] {
        assert!(!local_video_tools_allowed(false, mode, None));
        for value in ["", "0", "true", "1 "] {
            let value = Some(OsStr::new(value));
            assert!(!local_video_tools_allowed(false, mode, value));
        }
        assert!(local_video_tools_allowed(false, mode, enabled));
    }
    assert!(!local_video_tools_allowed(false, Enforced, enabled));
    for mode in [Off, BestEffort, Enforced] {
        assert!(local_video_tools_allowed(true, mode, None));
    }
}

#[test]
fn the_start_message_names_the_variable_only_where_it_has_an_effect() {
    use super::video_previews_off_text;
    use baitai_media::confine::SandboxMode::{BestEffort, Enforced, Off};

    let advice =
        "To run it without protection, set SAKKA_ALLOW_UNCONFINED_VIDEO_TOOLS=1 and restart.";
    for mode in [Off, BestEffort] {
        assert_eq!(
            video_previews_off_text(mode),
            format!("Video previews are off: ffmpeg cannot be confined on this system. {advice}")
        );
    }
    assert!(!video_previews_off_text(Enforced).contains("SAKKA_ALLOW_UNCONFINED_VIDEO_TOOLS"));
    if cfg!(target_os = "linux") {
        assert_eq!(super::video_previews_off_message(), None);
    }
}

#[tokio::test]
async fn video_upload_queues_the_worker_independently_of_local_tools() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let video = sakka_db::media::MediaRow {
        filename: "clip.mp4".into(),
        content_type: "video/mp4".into(),
        size: 8,
        sha256: "clip-original".into(),
        uploaded_at: 1,
        uploaded_by: None,
        backend: "local".into(),
        is_private: false,
        probe_json: None,
    };
    sakka_db::media::upsert(&state.pool, &video).await.unwrap();

    let work = super::queue_encodes(&state, 0, None, &video).await;
    let jobs = sakka_db::baitai_jobs::list_recent(&state.pool, 2)
        .await
        .unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].kind, "video");
    assert_eq!(jobs[0].media_filename, video.filename);

    let enforced =
        baitai_media::confine::sandbox_mode() == baitai_media::confine::SandboxMode::Enforced;
    let opted_in = std::env::var("SAKKA_ALLOW_UNCONFINED_VIDEO_TOOLS").as_deref() == Ok("1");
    let local = cfg!(target_os = "linux") || (opted_in && !enforced);
    assert_eq!((work.thumbnail, work.probe), (local, local));
}

struct ObservedBody {
    rx: tokio::sync::mpsc::Receiver<Result<axum::body::Bytes, std::io::Error>>,
    started: Arc<tokio::sync::Notify>,
}

impl tokio_stream::Stream for ObservedBody {
    type Item = Result<axum::body::Bytes, std::io::Error>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        let result = self.rx.poll_recv(cx);
        if matches!(result, std::task::Poll::Ready(Some(_))) {
            self.started.notify_one();
        }
        result
    }
}

#[tokio::test]
async fn held_upload_cannot_publish_after_password_revokes_session() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (_, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "held-upload-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let app = crate::api::router(state.clone());
    let boundary = "sakka-held-upload-boundary";
    let filename = "ctf_held_revoked_upload.svg";
    let marker = "CTF{media_uploaded_after_password_revocation}";
    let body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: image/svg+xml\r\n\r\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"><text>{marker}</text></svg>\r\n--{boundary}--\r\n"
    );
    let bytes = body.into_bytes();
    let split = bytes.len() / 2;
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    let started = Arc::new(tokio::sync::Notify::new());
    tx.send(Ok(axum::body::Bytes::copy_from_slice(&bytes[..split])))
        .await
        .unwrap();
    let held_request = Request::builder()
        .method("POST")
        .uri("/media")
        .header("cookie", format!("sakka_session={session}"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from_stream(ObservedBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(held_request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("upload request reached multipart parser");

    let change = Request::builder()
        .method("PUT")
        .uri("/auth/password")
        .header("cookie", format!("sakka_session={session}"))
        .header("content-type", "application/json")
        .body(Body::from(
            r#"{"current":"test-password-xyz","new":"Synthetic-New-Upload-Password-3827!"}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(change).await.unwrap().status(),
        StatusCode::OK
    );
    let fresh = Request::builder()
        .uri("/auth/me")
        .header("cookie", format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.oneshot(fresh).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    tx.send(Ok(axum::body::Bytes::copy_from_slice(&bytes[split..])))
        .await
        .unwrap();
    drop(tx);
    let response = held.await.unwrap();
    eprintln!(
        "held upload after session revocation: {}",
        response.status()
    );
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let claim_count: i64 = sqlx::query_scalar(sakka_db::sq(
        "SELECT COUNT(*) FROM media_uploads WHERE filename=$1",
    ))
    .bind(filename)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(claim_count, 0);
    assert!(
        sakka_db::media::find(&state.pool, filename)
            .await
            .unwrap()
            .is_none()
    );
    assert!(!tmp.path().join("media").join(filename).exists());
}

#[tokio::test]
async fn ordinary_user_cannot_enumerate_media_backends_from_upload_error() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'Security test'\nbase_url = ''\n[server]\ndev_mode = false\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let user_id = sakka_db::users::create(
        &pool,
        "backend-enumeration-attacker",
        "fake-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &session, user_id, 3600)
        .await
        .unwrap();
    crate::api::rbac_http_test::seed_space(&pool, tmp.path(), "proof", "public").await;
    sakka_db::permissions::set(&pool, user_id, "proof", "author")
        .await
        .unwrap();
    let mut state = crate::serve::test_app_state(tmp.path(), pool).await;
    state.media_backends.insert(
        "ctf-private-backend".into(),
        Arc::new(sakka_media::local::LocalBackend::new(tmp.path())),
    );
    let app = crate::api::router(Arc::new(state));

    let catalog = Request::builder()
        .uri("/media/backends")
        .header("cookie", format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(catalog).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    let boundary = "sakka-security-boundary";
    let multipart = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"backend\"\r\n\r\nmissing\r\n--{boundary}--\r\n"
    );
    let request = Request::builder()
        .method("POST")
        .uri("/media")
        .header("cookie", format!("sakka_session={session}"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(multipart))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let body = String::from_utf8_lossy(&body);
    println!("ordinary user invalid backend response: {body}");
    assert!(!body.contains("ctf-private-backend"));
}

#[tokio::test]
async fn user_without_space_write_cannot_plant_public_media() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'Security test'\nbase_url = ''\n[server]\ndev_mode = false\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let user_id = sakka_db::users::create(
        &pool,
        "unscoped-upload-attacker",
        "fake-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &session, user_id, 3600)
        .await
        .unwrap();
    let app = crate::api::router(Arc::new(
        crate::serve::test_app_state(tmp.path(), pool).await,
    ));
    let boundary = "sakka-upload-proof-boundary";
    let filename = "ctf_unscoped_media_upload.svg";
    let flag = "CTF{unscoped_media_upload}";
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"300\" height=\"40\"><text x=\"2\" y=\"24\">{flag}</text></svg>"
    );
    let body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: image/svg+xml\r\n\r\n{svg}\r\n--{boundary}--\r\n"
    );
    let request = Request::builder()
        .method("POST")
        .uri("/media")
        .header("cookie", format!("sakka_session={session}"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    println!(
        "unscoped upload response: {status} {}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!tmp.path().join("media").join(filename).exists());
}
