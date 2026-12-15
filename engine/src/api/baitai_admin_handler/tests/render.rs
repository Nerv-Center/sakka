//! Blender render route tests.
use super::*;

// ── POST /api/admin/baitai/render ─────────────────────────────────────────

/// Seed a media DB row for a .blend file so existence-check tests pass.
async fn seed_blend(pool: &sakka_db::Pool, filename: &str) {
    sakka_db::media::upsert(
        pool,
        &sakka_db::media::MediaRow {
            filename: filename.to_string(),
            content_type: "application/x-blender".into(),
            size: 42,
            sha256: "cafebabe".into(),
            uploaded_at: 1_000_000,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
}

fn render_req(uri: &str, session: Option<&str>, body: &str) -> Request<Body> {
    let mut b = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(tok) = session {
        b = b.header("cookie", format!("sakka_session={tok}"));
    }
    b.body(Body::from(body.to_string())).unwrap()
}

struct ObservedBody {
    rx: tokio::sync::mpsc::Receiver<Result<axum::body::Bytes, std::io::Error>>,
    started: std::sync::Arc<tokio::sync::Notify>,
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
async fn held_render_cannot_queue_after_password_change() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let media_name = "ctf_blender_queued_after_revocation.blend";
    seed_blend(&state.pool, media_name).await;
    let token = create_session(
        &state.pool,
        "admin-held-render",
        sakka_db::users::Role::Admin,
    )
    .await;
    let actor = sakka_db::users::find_by_username(&state.pool, "admin-held-render")
        .await
        .unwrap()
        .unwrap();
    let payload =
        serde_json::json!({"media_filename":media_name,"frame":1,"format":"png"}).to_string();
    let (body_tx, body_rx) = tokio::sync::mpsc::channel(2);
    let started = std::sync::Arc::new(tokio::sync::Notify::new());
    body_tx
        .send(Ok(axum::body::Bytes::from_static(b"{")))
        .await
        .unwrap();
    let held = Request::builder()
        .method("POST")
        .uri("/admin/baitai/render")
        .header("cookie", format!("sakka_session={token}"))
        .header("content-type", "application/json")
        .body(Body::from_stream(ObservedBody {
            rx: body_rx,
            started: started.clone(),
        }))
        .unwrap();
    let app = crate::api::router(state.clone());
    let in_flight = tokio::spawn(async move { app.oneshot(held).await.unwrap() });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("render request reached body extraction");
    sakka_db::users::update_password_by_id(&state.pool, actor.id, "synthetic-new-hash")
        .await
        .unwrap();
    body_tx
        .send(Ok(axum::body::Bytes::from(payload[1..].to_string())))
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

/// Admin + valid .blend → 200; a `blender` row exists with the right params.
#[tokio::test]
async fn render_job_admin_valid_blend_returns_job_id() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "renders", "public").await;
    seed_blend(&state.pool, "renders/scene.blend").await;

    let tok = create_session(&state.pool, "admin-render", sakka_db::users::Role::Admin).await;
    let app = crate::api::router(state.clone());
    let resp = app
        .oneshot(render_req(
            "/admin/baitai/render",
            Some(&tok),
            r#"{"media_filename":"renders/scene.blend","frame":1,"format":"png"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "admin + valid blend must get 200"
    );

    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16)
        .await
        .unwrap();
    let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let job_id = val["job_id"]
        .as_i64()
        .expect("response must contain job_id");

    // Verify the DB row exists with the expected kind and params.
    let row = sakka_db::baitai_jobs::get(&state.pool, job_id)
        .await
        .unwrap()
        .expect("job row must exist");
    assert_eq!(row.kind, "blender", "job kind must be blender");
    let params: serde_json::Value =
        serde_json::from_str(row.params_json.as_deref().expect("params_json must be set"))
            .expect("params_json must be valid JSON");
    assert_eq!(params["frame"], 1, "frame must be 1");
    assert_eq!(params["format"], "png", "format must be png");
}

/// Non-admin → 403.
#[tokio::test]
async fn render_job_non_admin_gets_403() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let tok = create_session(&state.pool, "user-render", sakka_db::users::Role::User).await;
    let app = crate::api::router(state);
    let resp = app
        .oneshot(render_req(
            "/admin/baitai/render",
            Some(&tok),
            r#"{"media_filename":"x.blend","frame":0,"format":"png"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

/// Unauthenticated → 401.
#[tokio::test]
async fn render_job_unauthenticated_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let app = crate::api::router(state);
    let resp = app
        .oneshot(render_req(
            "/admin/baitai/render",
            None,
            r#"{"media_filename":"x.blend","frame":0,"format":"png"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// `media_filename` without `.blend` extension → 400.
#[tokio::test]
async fn render_job_non_blend_filename_gets_400() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let tok = create_session(&state.pool, "admin-rnd-ext", sakka_db::users::Role::Admin).await;
    let app = crate::api::router(state);
    let resp = app
        .oneshot(render_req(
            "/admin/baitai/render",
            Some(&tok),
            r#"{"media_filename":"photo.png","frame":0,"format":"png"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::BAD_REQUEST,
        "non-.blend filename must be 400"
    );
}

/// `format: "gif"` (not in allow-list) → 400; must never reach params_json.
#[tokio::test]
async fn render_job_bad_format_gets_400() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let tok = create_session(&state.pool, "admin-rnd-fmt", sakka_db::users::Role::Admin).await;
    let app = crate::api::router(state);
    let resp = app
        .oneshot(render_req(
            "/admin/baitai/render",
            Some(&tok),
            r#"{"media_filename":"x.blend","frame":0,"format":"gif"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::BAD_REQUEST,
        "format=gif must be rejected"
    );
}

/// `frame: -1` → 400.
#[tokio::test]
async fn render_job_negative_frame_gets_400() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let tok = create_session(&state.pool, "admin-rnd-frm", sakka_db::users::Role::Admin).await;
    let app = crate::api::router(state);
    let resp = app
        .oneshot(render_req(
            "/admin/baitai/render",
            Some(&tok),
            r#"{"media_filename":"x.blend","frame":-1,"format":"png"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::BAD_REQUEST,
        "frame=-1 must be rejected"
    );
}

#[tokio::test]
async fn render_job_unknown_engine_gets_400() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let tok = create_session(&state.pool, "admin-rnd-eng", sakka_db::users::Role::Admin).await;
    let app = crate::api::router(state);
    let resp = app
        .oneshot(render_req(
            "/admin/baitai/render",
            Some(&tok),
            r#"{"media_filename":"x.blend","frame":1,"format":"png","engine":"NOT_AN_ENGINE"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::BAD_REQUEST,
        "unknown blender engine must be rejected"
    );
}

/// `.blend` filename that doesn't exist as a media row → 404.
#[tokio::test]
async fn render_job_missing_blend_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let tok = create_session(&state.pool, "admin-rnd-404", sakka_db::users::Role::Admin).await;
    let app = crate::api::router(state);
    // No seed_blend call — the file is absent from the DB.
    let resp = app
        .oneshot(render_req(
            "/admin/baitai/render",
            Some(&tok),
            r#"{"media_filename":"absent.blend","frame":0,"format":"png"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "missing blend must be 404"
    );
}

/// Bad format must be rejected before any DB write — no job row must exist.
#[tokio::test]
async fn render_job_bad_format_never_reaches_db() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_blend(&state.pool, "renders/scene.blend").await;
    let tok = create_session(&state.pool, "admin-rnd-gate", sakka_db::users::Role::Admin).await;
    let app = crate::api::router(state.clone());
    let resp = app
        .oneshot(render_req(
            "/admin/baitai/render",
            Some(&tok),
            r#"{"media_filename":"renders/scene.blend","frame":0,"format":"gif"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    // No blender jobs must have been created.
    let jobs = sakka_db::baitai_jobs::list_recent(&state.pool, 100)
        .await
        .unwrap();
    assert!(
        jobs.iter().all(|j| j.kind != "blender"),
        "no blender job must exist when format validation fails"
    );
}
