use super::rbac_http_test::{create_test_user, grant_space_role, make_state, seed_space};
use axum::{
    body::Body,
    http::{Request, StatusCode},
    response::IntoResponse,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    token: &str,
    body: Value,
) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header("cookie", format!("sakka_session={token}"))
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn recipe(crf: u8) -> Value {
    json!({"version":1,"kind":"video","quality":80,"video":{
        "normalize":true,"optimize":true,"crf":crf,"av1":false,"max_height":720
    },"blender":null})
}

async fn seed_media(pool: &sakka_db::Pool, name: &str, content_type: &str) {
    sakka_db::media::upsert(
        pool,
        &sakka_db::media::MediaRow {
            filename: name.into(),
            content_type: content_type.into(),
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
async fn outsider_admin_cannot_queue_private_space_media_for_worker_read() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "private-proof", "private").await;
    let (owner_id, _) =
        create_test_user(&state.pool, "source-owner", sakka_db::users::Role::Admin).await;
    let (outsider_id, outsider_session) =
        create_test_user(&state.pool, "outside-admin", sakka_db::users::Role::Admin).await;
    grant_space_role(&state.pool, owner_id, "private-proof", "author").await;
    let filename = "private-proof/source.png";
    state
        .backend("local")
        .unwrap()
        .upload(filename, b"private source", "image/png")
        .await
        .unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: filename.into(),
            content_type: "image/png".into(),
            size: 14,
            sha256: "a".repeat(64),
            uploaded_at: 1,
            uploaded_by: Some(owner_id),
            backend: "local".into(),
            is_private: true,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    let app = super::router(state.clone());
    let payload = json!({
        "filenames": [filename],
        "recipe": {"version":1,"kind":"avif","quality":80,"video":null,"blender":null}
    });
    let (status, body) = call(
        &app,
        "POST",
        "/admin/encoding/submit",
        &outsider_session,
        payload.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(
        sakka_db::baitai_jobs::list_recent(&state.pool, 10)
            .await
            .unwrap()
            .is_empty(),
        "denied admin must not mint a worker source capability"
    );

    grant_space_role(&state.pool, outsider_id, "private-proof", "reader").await;
    let (status, body) = call(
        &app,
        "POST",
        "/admin/encoding/submit",
        &outsider_session,
        payload,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["results"][0]["job_id"].is_number());
}

#[tokio::test]
async fn outsider_admin_cannot_queue_private_blender_source() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "private-proof", "private").await;
    let (owner_id, _) =
        create_test_user(&state.pool, "blend-owner", sakka_db::users::Role::Admin).await;
    let (outsider_id, outsider_session) =
        create_test_user(&state.pool, "blend-outsider", sakka_db::users::Role::Admin).await;
    grant_space_role(&state.pool, owner_id, "private-proof", "author").await;
    let filename = "private-proof/model.blend";
    seed_media(&state.pool, filename, "application/octet-stream").await;
    let mut row = sakka_db::media::find(&state.pool, filename)
        .await
        .unwrap()
        .unwrap();
    row.is_private = true;
    row.uploaded_by = Some(owner_id);
    sakka_db::media::upsert(&state.pool, &row).await.unwrap();
    let app = super::router(state.clone());
    let payload = json!({"media_filename":filename,"frame":1,"format":"png"});
    let (status, body) = call(
        &app,
        "POST",
        "/admin/baitai/render",
        &outsider_session,
        payload.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(
        sakka_db::baitai_jobs::list_recent(&state.pool, 10)
            .await
            .unwrap()
            .is_empty()
    );

    grant_space_role(&state.pool, outsider_id, "private-proof", "reader").await;
    let (status, body) = call(
        &app,
        "POST",
        "/admin/baitai/render",
        &outsider_session,
        payload,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["job_id"].is_number());
}

#[tokio::test]
async fn encoding_routes_require_instance_admin() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "encoding-reader", sakka_db::users::Role::User).await;
    let app = super::router(state);
    for (method, uri) in [
        ("GET", "/admin/encoding/catalog"),
        ("POST", "/admin/encoding/presets"),
        ("PUT", "/admin/encoding/presets/1"),
        ("DELETE", "/admin/encoding/presets/1"),
        ("PUT", "/admin/encoding/defaults"),
        ("POST", "/admin/encoding/submit"),
        ("GET", "/admin/baitai/jobs/1/output/mp4"),
    ] {
        let (status, _) = call(&app, method, uri, &token, json!({})).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
    }
}

#[tokio::test]
async fn encoding_default_reports_a_deleted_preset_as_conflict() {
    let pool = sakka_db::test_support::pool().await;

    let error =
        super::encoding_handler::assign_default(&pool, baitai_types::JobKind::Video, Some(404))
            .await
            .unwrap_err();
    let response = error.into_response();

    assert_eq!(response.status(), StatusCode::CONFLICT);
    let bytes = axum::body::to_bytes(response.into_body(), 1024)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(body["error"].as_str().unwrap().contains("Reload"));
}

#[tokio::test]
async fn encoding_presets_snapshot_jobs_without_changing_defaults() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "blog", "public").await;
    let (_, token) =
        create_test_user(&state.pool, "encoding-admin", sakka_db::users::Role::Admin).await;
    seed_media(&state.pool, "blog/movie.mp4", "video/mp4").await;
    let app = super::router(state.clone());
    let (status, preset) = call(
        &app,
        "POST",
        "/admin/encoding/presets",
        &token,
        json!({"name":"Mobile", "recipe":recipe(23)}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preset}");
    let id = preset["id"].as_i64().unwrap();
    let (_, catalog) = call(&app, "GET", "/admin/encoding/catalog", &token, Value::Null).await;
    assert_eq!(catalog["defaults"], json!({}));
    for crf in [28, 30] {
        let (status, response) = call(&app, "POST", "/admin/encoding/submit", &token,
            json!({"filenames":["blog/movie.mp4"],"recipe":recipe(crf),"preset":{"id":id,"revision":1}})).await;
        assert_eq!(status, StatusCode::OK, "{response}");
        assert!(response["results"][0]["job_id"].is_number(), "{response}");
    }
    let rows = sakka_db::baitai_jobs::list_recent(&state.pool, 10)
        .await
        .unwrap();
    assert_eq!(rows.len(), 2);
    let outputs = |row: &sakka_db::baitai_jobs::JobRow| {
        crate::api::baitai_submit::derive_outputs(
            baitai_types::JobKind::Video,
            &row.media_filename,
            row.params_json.as_deref(),
        )
    };
    assert_ne!(outputs(&rows[0]), outputs(&rows[1]));
    let params: Value = serde_json::from_str(rows[0].params_json.as_ref().unwrap()).unwrap();
    assert_eq!(params["crf"], 30);
    assert_eq!(params["_encoding"]["preset"]["revision"], 1);
    let (status, updated) = call(
        &app,
        "PUT",
        &format!("/admin/encoding/presets/{id}"),
        &token,
        json!({"name":"Mobile", "revision":1,"recipe":recipe(31)}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["revision"], 2);
    let after = sakka_db::baitai_jobs::get(&state.pool, rows[0].id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after.params_json, rows[0].params_json);
    let (status, _) = call(
        &app,
        "POST",
        "/admin/encoding/submit",
        &token,
        json!({"filenames":["blog/movie.mp4"],"recipe":recipe(28),"preset":{"id":id,"revision":1}}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, catalog) = call(&app, "GET", "/admin/encoding/catalog", &token, Value::Null).await;
    assert_eq!(
        catalog["defaults"],
        json!({}),
        "one-off edits do not change defaults"
    );
    let (status, catalog) = call(
        &app,
        "PUT",
        "/admin/encoding/defaults",
        &token,
        json!({"kind":"video","preset_id":id}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{catalog}");
    assert_eq!(catalog["defaults"]["video"], id);
    let (status, _) = call(
        &app,
        "DELETE",
        &format!("/admin/encoding/presets/{id}"),
        &token,
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = call(
        &app,
        "PUT",
        "/admin/encoding/defaults",
        &token,
        json!({"kind":"video","preset_id":null}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        "DELETE",
        &format!("/admin/encoding/presets/{id}"),
        &token,
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn encoding_validates_entire_batch_before_enqueuing() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "batch-admin", sakka_db::users::Role::Admin).await;
    seed_media(&state.pool, "movie.mp4", "video/mp4").await;
    seed_media(&state.pool, "photo.png", "image/png").await;
    let app = super::router(state.clone());
    for body in [
        json!({"filenames":["movie.mp4","photo.png"],"recipe":recipe(23),"preset":null}),
        json!({"filenames":["movie.mp4"],"recipe":recipe(60),"preset":null}),
        json!({"filenames":["../movie.mp4"],"recipe":recipe(23),"preset":null}),
        json!({"filenames":[],"recipe":recipe(23),"preset":null}),
        json!({"filenames":["movie.mp4","movie.mp4"],"recipe":recipe(23),"preset":null}),
    ] {
        let (status, response) = call(&app, "POST", "/admin/encoding/submit", &token, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");
        assert!(
            sakka_db::baitai_jobs::list_recent(&state.pool, 10)
                .await
                .unwrap()
                .is_empty()
        );
    }
}

#[tokio::test]
async fn encoding_output_links_use_the_admin_gate_and_exact_assigned_path() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (uid, token) =
        create_test_user(&state.pool, "output-admin", sakka_db::users::Role::Admin).await;
    seed_media(&state.pool, "private.mp4", "video/mp4").await;
    sakka_db::media::set_visibility(&state.pool, "private.mp4", true)
        .await
        .unwrap();
    let mut source = sakka_db::media::find(&state.pool, "private.mp4")
        .await
        .unwrap()
        .unwrap();
    source.uploaded_by = Some(uid);
    sakka_db::media::upsert(&state.pool, &source).await.unwrap();
    let app = super::router(state.clone());
    let (_, response) = call(
        &app,
        "POST",
        "/admin/encoding/submit",
        &token,
        json!({"filenames":["private.mp4"],"recipe":recipe(23),"preset":null}),
    )
    .await;
    let id = response["results"][0]["job_id"].as_i64().unwrap();
    let (_, pending) = call(&app, "GET", "/admin/baitai/jobs", &token, Value::Null).await;
    assert_eq!(pending["jobs"][0]["outputs"], json!([]));
    let worker = sakka_db::api_tokens::create(
        &state.pool,
        uid,
        "test-worker",
        "worker-hash",
        "baitai",
        None,
    )
    .await
    .unwrap();
    let job = sakka_db::baitai_jobs::claim_next(&state.pool, worker, 600, &[])
        .await
        .unwrap()
        .unwrap();
    assert_eq!(job.id, id);
    let outputs = super::baitai_submit::derive_outputs(
        baitai_types::JobKind::Video,
        &job.media_filename,
        job.params_json.as_deref(),
    );
    state
        .backend("local")
        .unwrap()
        .upload(&outputs[0].1, b"encoded-test-output", "video/mp4")
        .await
        .unwrap();
    sakka_db::test_support::baitai_jobs::mark_done(&state.pool, id)
        .await
        .unwrap();
    let (_, jobs) = call(&app, "GET", "/admin/baitai/jobs", &token, Value::Null).await;
    assert_eq!(jobs["jobs"][0]["outputs"][0]["path"], outputs[0].1);
    assert_eq!(
        jobs["jobs"][0]["outputs"][0]["url"],
        format!("/api/admin/baitai/jobs/{id}/output/mp4")
    );
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/admin/baitai/jobs/{id}/output/mp4"))
                .header("cookie", format!("sakka_session={token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    let bytes = axum::body::to_bytes(response.into_body(), 1024)
        .await
        .unwrap();
    assert_eq!(&bytes[..], b"encoded-test-output");
    let (_, outsider) = create_test_user(
        &state.pool,
        "other-output-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let denied = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/admin/baitai/jobs/{id}/output/mp4"))
                .header("cookie", format!("sakka_session={outsider}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);
    let ranged = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/admin/baitai/jobs/{id}/output/mp4"))
                .header("cookie", format!("sakka_session={token}"))
                .header("range", "bytes=0-6")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ranged.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(ranged.headers()["content-range"], "bytes 0-6/19");
    assert_eq!(ranged.headers()["cache-control"], "private, no-store");
    let bytes = axum::body::to_bytes(ranged.into_body(), 8).await.unwrap();
    assert_eq!(&bytes[..], b"encoded");
    let invalid_range = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/admin/baitai/jobs/{id}/output/mp4"))
                .header("cookie", format!("sakka_session={token}"))
                .header("range", "bytes=999-")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(invalid_range.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(invalid_range.headers()["content-range"], "bytes */19");
    let (status, _) = call(
        &app,
        "GET",
        &format!("/admin/baitai/jobs/{id}/output/av1"),
        &token,
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &app,
        "GET",
        &format!("/admin/baitai/jobs/{id}/output/mp4"),
        "",
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let mut replacement = sakka_db::media::find(&state.pool, "private.mp4")
        .await
        .unwrap()
        .unwrap();
    replacement.sha256 = "b".repeat(64);
    sakka_db::media::upsert(&state.pool, &replacement)
        .await
        .unwrap();
    let (status, _) = call(
        &app,
        "GET",
        &format!("/admin/baitai/jobs/{id}/output/mp4"),
        &token,
        Value::Null,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "old outputs must not be attached to a replaced source"
    );
}
