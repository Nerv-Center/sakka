//! Router proofs for theme ZIP imports held across operator revocation.

use std::io::{Cursor, Write};

use axum::body::{Body, Bytes};
use axum::http::{Method, Request, StatusCode, header};
use tower::ServiceExt;
use zip::write::SimpleFileOptions;

struct ObservedBody {
    rx: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
    started: std::sync::Arc<tokio::sync::Notify>,
}

impl tokio_stream::Stream for ObservedBody {
    type Item = Result<Bytes, std::io::Error>;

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

fn synthetic_import_body() -> Vec<u8> {
    let archive = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(archive);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (path, data) in [
        (
            "theme.toml",
            &b"name = 'CTF Import'\ninherits = 'vanilla-base'\n"[..],
        ),
        (
            "static/style.css",
            &b"body { color: red; } /* CTF{theme_import_after_password_revocation} */"[..],
        ),
        (
            "theme-settings.json",
            &br#"{"version":1,"settings":[{"scope":"default","key":"synthetic","config":{"marker":"CTF{theme_import_after_password_revocation}"}}]}"#[..],
        ),
    ] {
        zip.start_file(path, options).unwrap();
        zip.write_all(data).unwrap();
    }
    let archive = zip.finish().unwrap().into_inner();
    let mut body = b"--sakka-ctf-import-boundary\r\nContent-Disposition: form-data; name=\"file\"; filename=\"ctf-import-after-revocation.zip\"\r\nContent-Type: application/zip\r\n\r\n".to_vec();
    body.extend_from_slice(&archive);
    body.extend_from_slice(b"\r\n--sakka-ctf-import-boundary--\r\n");
    body
}

fn import_request(cookie: &str, body: Body) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri("/themes/import")
        .header(
            header::CONTENT_TYPE,
            "multipart/form-data; boundary=sakka-ctf-import-boundary",
        )
        .header(header::COOKIE, format!("sakka_session={cookie}"))
        .body(body)
        .unwrap()
}

async fn held_import_after_revocation(password: bool) {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = super::super::catalog::tests::project_state(tmp.path()).await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "held-theme-import-operator",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::operators::grant(&state.pool, user_id)
        .await
        .unwrap();
    let before = serde_json::json!({"marker":"before"});
    sakka_db::theme_configs::set(
        &state.pool,
        "ctf-import-after-revocation",
        "default",
        "synthetic",
        &before,
    )
    .await
    .unwrap();
    let app = crate::api::router(state.clone());
    let body = synthetic_import_body();
    let (body_tx, body_rx) = tokio::sync::mpsc::channel(2);
    body_tx
        .send(Ok(Bytes::copy_from_slice(&body[..1])))
        .await
        .unwrap();
    let started = std::sync::Arc::new(tokio::sync::Notify::new());
    let held = import_request(
        &session,
        Body::from_stream(ObservedBody {
            rx: body_rx,
            started: started.clone(),
        }),
    );
    let in_flight = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(held).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("import reached multipart extraction");

    if password {
        let changed = app
            .clone()
            .oneshot(crate::api::rbac_http_test::put_request(
                "/auth/password",
                Some(&session),
                serde_json::json!({
                    "current":"test-password-xyz",
                    "new":"Synthetic-New-Import-Password-2859!"
                }),
            ))
            .await
            .unwrap();
        assert_eq!(changed.status(), StatusCode::OK);
    } else {
        assert!(
            sakka_db::operators::revoke(&state.pool, user_id)
                .await
                .unwrap()
        );
    }
    let expected = if password {
        StatusCode::UNAUTHORIZED
    } else {
        StatusCode::FORBIDDEN
    };
    let fresh = app
        .oneshot(import_request(&session, Body::from(body.clone())))
        .await
        .unwrap();
    assert!(
        matches!(
            fresh.status(),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
        ),
        "fresh import must be denied"
    );
    body_tx
        .send(Ok(Bytes::copy_from_slice(&body[1..])))
        .await
        .unwrap();
    drop(body_tx);
    assert_eq!(in_flight.await.unwrap().status(), expected);
    assert!(
        !tmp.path()
            .join("themes/ctf-import-after-revocation")
            .exists()
    );
    assert_eq!(
        sakka_db::theme_configs::get(
            &state.pool,
            "ctf-import-after-revocation",
            "default",
            "synthetic"
        )
        .await
        .unwrap(),
        Some(before)
    );
}

#[tokio::test]
async fn held_import_cannot_install_after_password_change() {
    held_import_after_revocation(true).await;
}

#[tokio::test]
async fn held_import_cannot_install_after_operator_removal() {
    held_import_after_revocation(false).await;
}

#[tokio::test]
async fn current_operator_can_import_theme_with_settings() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = super::super::catalog::tests::project_state(tmp.path()).await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "current-theme-import-operator",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::operators::grant(&state.pool, user_id)
        .await
        .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(import_request(
            &session,
            Body::from(synthetic_import_body()),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let style = std::fs::read_to_string(
        tmp.path()
            .join("themes/ctf-import-after-revocation/static/style.css"),
    )
    .unwrap();
    assert!(style.contains("CTF{theme_import_after_password_revocation}"));
    assert_eq!(
        sakka_db::theme_configs::get(
            &state.pool,
            "ctf-import-after-revocation",
            "default",
            "synthetic"
        )
        .await
        .unwrap(),
        Some(serde_json::json!({"marker":"CTF{theme_import_after_password_revocation}"}))
    );
}
