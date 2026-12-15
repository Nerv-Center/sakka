//! Held JSON encoding configuration writes across administrator revocation.

use axum::body::{Body, Bytes};
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use tower::ServiceExt;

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

fn recipe() -> Value {
    json!({"version":1,"kind":"video","quality":80,"video":{
        "normalize":true,"optimize":true,"crf":23,"av1":false,"max_height":720
    },"blender":null})
}

async fn fixture_with_username(
    username: &str,
) -> (
    tempfile::TempDir,
    std::sync::Arc<crate::serve::AppState>,
    i64,
    String,
) {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let actor = sakka_db::users::create(
        &pool,
        username,
        "synthetic-old-hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &session, actor, 3600)
        .await
        .unwrap();
    let state = std::sync::Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);
    (tmp, state, actor, session)
}

async fn fixture() -> (
    tempfile::TempDir,
    std::sync::Arc<crate::serve::AppState>,
    i64,
    String,
) {
    fixture_with_username("held-encoding-admin").await
}

fn request(method: Method, path: &str, session: &str, body: Body) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::COOKIE, format!("sakka_session={session}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(body)
        .unwrap()
}

async fn held_write(mode: &str, demote: bool) {
    let (_tmp, state, actor, session) = fixture().await;
    let seeded = if mode == "create" {
        None
    } else {
        Some(
            sakka_db::encoding_presets::create(
                &state.pool,
                "Before revocation",
                &recipe().to_string(),
            )
            .await
            .unwrap(),
        )
    };
    let id = seeded.as_ref().map(|row| row.id).unwrap_or_default();
    let (method, path, payload) = match mode {
        "create" => (
            Method::POST,
            "/admin/encoding/presets".to_string(),
            json!({"name":"CTF{held_encoding_create}","recipe":recipe()}),
        ),
        "update" => (
            Method::PUT,
            format!("/admin/encoding/presets/{id}"),
            json!({"name":"CTF{held_encoding_update}","revision":1,"recipe":recipe()}),
        ),
        "default" => (
            Method::PUT,
            "/admin/encoding/defaults".to_string(),
            json!({"kind":"video","preset_id":id}),
        ),
        _ => unreachable!(),
    };
    let encoded = payload.to_string();
    let (body_tx, body_rx) = tokio::sync::mpsc::channel(2);
    let started = std::sync::Arc::new(tokio::sync::Notify::new());
    body_tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    let app = crate::api::router(state.clone());
    let held = request(
        method,
        &path,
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
        .expect("encoding request reached body extraction");
    if demote {
        sakka_db::users::create(
            &state.pool,
            "remaining-encoding-admin",
            "synthetic-other-hash",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        assert!(
            sakka_db::users::update_role(&state.pool, actor, sakka_db::users::Role::User)
                .await
                .unwrap()
        );
    } else {
        sakka_db::users::update_password_by_id(&state.pool, actor, "synthetic-new-hash")
            .await
            .unwrap();
    }
    body_tx
        .send(Ok(Bytes::from(encoded[1..].to_string())))
        .await
        .unwrap();
    drop(body_tx);
    let status = in_flight.await.unwrap().status();
    assert!(
        matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN),
        "held {mode} returned {status}"
    );
    match mode {
        "create" => assert!(
            sakka_db::encoding_presets::list(&state.pool)
                .await
                .unwrap()
                .is_empty()
        ),
        "update" => {
            let current = sakka_db::encoding_presets::get(&state.pool, id)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(current.name, "Before revocation");
            assert_eq!(current.revision, 1);
        }
        "default" => assert!(
            sakka_db::encoding_presets::list_defaults(&state.pool)
                .await
                .unwrap()
                .is_empty()
        ),
        _ => unreachable!(),
    }
}

#[tokio::test]
async fn held_preset_create_cannot_finish_after_password_change() {
    held_write("create", false).await;
}

#[tokio::test]
async fn held_preset_delete_cannot_finish_after_password_change() {
    let (_tmp, state, actor, session) = fixture().await;
    let preset = sakka_db::encoding_presets::create(
        &state.pool,
        "CTF{encoding_preset_deleted_after_password_revocation}",
        &recipe().to_string(),
    )
    .await
    .unwrap();
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("encoding-delete", "held-encoding-admin");
    let app = crate::api::router(state.clone());
    let held = request(
        Method::DELETE,
        &format!("/admin/encoding/presets/{}", preset.id),
        &session,
        Body::empty(),
    );
    let in_flight = tokio::spawn(async move { app.oneshot(held).await.unwrap() });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    sakka_db::users::update_password_by_id(&state.pool, actor, "synthetic-new-hash")
        .await
        .unwrap();
    resume.send(()).unwrap();
    assert_eq!(in_flight.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert!(
        sakka_db::encoding_presets::get(&state.pool, preset.id)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn held_preset_delete_cannot_finish_after_admin_demotion() {
    let (_tmp, state, actor, session) = fixture_with_username("held-encoding-demoted-admin").await;
    let preset = sakka_db::encoding_presets::create(
        &state.pool,
        "Demoted administrator preset",
        &recipe().to_string(),
    )
    .await
    .unwrap();
    let (started, resume) = crate::api::auth::credential_race_tests::install(
        "encoding-delete",
        "held-encoding-demoted-admin",
    );
    let app = crate::api::router(state.clone());
    let held = request(
        Method::DELETE,
        &format!("/admin/encoding/presets/{}", preset.id),
        &session,
        Body::empty(),
    );
    let in_flight = tokio::spawn(async move { app.oneshot(held).await.unwrap() });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    sakka_db::users::create(
        &state.pool,
        "remaining-encoding-admin",
        "synthetic-other-hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    assert!(
        sakka_db::users::update_role(&state.pool, actor, sakka_db::users::Role::User)
            .await
            .unwrap()
    );
    resume.send(()).unwrap();
    assert_eq!(in_flight.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert!(
        sakka_db::encoding_presets::get(&state.pool, preset.id)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn current_admin_can_delete_non_default_preset() {
    let (_tmp, state, _, session) = fixture().await;
    let preset = sakka_db::encoding_presets::create(
        &state.pool,
        "Current administrator preset",
        &recipe().to_string(),
    )
    .await
    .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(request(
            Method::DELETE,
            &format!("/admin/encoding/presets/{}", preset.id),
            &session,
            Body::empty(),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        sakka_db::encoding_presets::get(&state.pool, preset.id)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn current_admin_cannot_delete_automatic_default() {
    let (_tmp, state, _, session) = fixture().await;
    let preset = sakka_db::encoding_presets::create(
        &state.pool,
        "Automatic default preset",
        &recipe().to_string(),
    )
    .await
    .unwrap();
    sakka_db::encoding_presets::set_default(&state.pool, "video", Some(preset.id))
        .await
        .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(request(
            Method::DELETE,
            &format!("/admin/encoding/presets/{}", preset.id),
            &session,
            Body::empty(),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert!(
        sakka_db::encoding_presets::get(&state.pool, preset.id)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn held_preset_update_cannot_finish_after_password_change() {
    held_write("update", false).await;
}

#[tokio::test]
async fn held_default_assignment_cannot_finish_after_password_change() {
    held_write("default", false).await;
}

#[tokio::test]
async fn held_preset_create_cannot_finish_after_admin_demotion() {
    held_write("create", true).await;
}

#[tokio::test]
async fn current_admin_without_operator_grant_can_save_encoding_preset() {
    let (_tmp, state, _, session) = fixture().await;
    let response = crate::api::router(state.clone())
        .oneshot(request(
            Method::POST,
            "/admin/encoding/presets",
            &session,
            Body::from(json!({"name":"Current admin","recipe":recipe()}).to_string()),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        sakka_db::encoding_presets::list(&state.pool)
            .await
            .unwrap()
            .len(),
        1
    );
}

async fn seed_video(state: &crate::serve::AppState) {
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "movie.mp4".into(),
            content_type: "video/mp4".into(),
            size: 100,
            sha256: "a".repeat(64),
            uploaded_at: 1,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn held_manual_encoding_submit_cannot_queue_after_password_change() {
    let (_tmp, state, actor, session) = fixture().await;
    seed_video(&state).await;
    let payload = json!({"filenames":["movie.mp4"],"recipe":recipe(),"preset":null});
    let encoded = payload.to_string();
    let (body_tx, body_rx) = tokio::sync::mpsc::channel(2);
    let started = std::sync::Arc::new(tokio::sync::Notify::new());
    body_tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    let app = crate::api::router(state.clone());
    let held = request(
        Method::POST,
        "/admin/encoding/submit",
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
        .expect("encoding submission reached body extraction");
    sakka_db::users::update_password_by_id(&state.pool, actor, "synthetic-new-hash")
        .await
        .unwrap();
    body_tx
        .send(Ok(Bytes::from(encoded[1..].to_string())))
        .await
        .unwrap();
    drop(body_tx);
    assert_eq!(in_flight.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert!(
        sakka_db::baitai_jobs::list_recent(&state.pool, 10)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn current_admin_without_operator_grant_can_submit_encoding() {
    let (_tmp, state, _, session) = fixture().await;
    seed_video(&state).await;
    let response = crate::api::router(state.clone())
        .oneshot(request(
            Method::POST,
            "/admin/encoding/submit",
            &session,
            Body::from(
                json!({"filenames":["movie.mp4"],"recipe":recipe(),"preset":null}).to_string(),
            ),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        sakka_db::baitai_jobs::list_recent(&state.pool, 10)
            .await
            .unwrap()
            .len(),
        1
    );
}
