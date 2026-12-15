//! A delayed hub lookup must not carry revoked administrator authority into retry.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use tokio::sync::Semaphore;
use tower::ServiceExt;

struct HubGate {
    started: Semaphore,
    release: Semaphore,
    retried: AtomicUsize,
}

impl HubGate {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            started: Semaphore::new(0),
            release: Semaphore::new(0),
            retried: AtomicUsize::new(0),
        })
    }
}

async fn get_job(State(gate): State<Arc<HubGate>>) -> Json<serde_json::Value> {
    gate.started.add_permits(1);
    gate.release.acquire().await.unwrap().forget();
    Json(serde_json::json!({
        "id": 87, "media_filename": "example/probe.png", "space": "example",
        "backend": "local", "kind": "avif", "status": "failed",
        "progress": 0, "attempts": 1, "last_error": "synthetic failure",
        "created_at": i64::MAX, "completed_at": null, "claimed_at": null,
        "params": null, "error_log": null
    }))
}

async fn retry_job(State(gate): State<Arc<HubGate>>) -> Json<serde_json::Value> {
    gate.retried.fetch_add(1, Ordering::SeqCst);
    Json(serde_json::json!({"retried": true}))
}

#[derive(Clone, Copy)]
enum Revocation {
    Password,
    Role,
    None,
}

async fn exercise_retry(revocation: Revocation) {
    let hub_gate = HubGate::new();
    let hub = Router::new()
        .route("/admin/jobs/87", get(get_job))
        .route("/admin/jobs/87/retry-with-refs", post(retry_job))
        .with_state(hub_gate.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hub_url = format!("http://{}", listener.local_addr().unwrap());
    let hub_task = tokio::spawn(async move { axum::serve(listener, hub).await.unwrap() });

    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    crate::api::rbac_http_test::seed_space(&pool, tmp.path(), "example", "public").await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &pool,
        "retry-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::media::upsert(
        &pool,
        &sakka_db::media::MediaRow {
            filename: "example/probe.png".into(),
            content_type: "image/png".into(),
            size: 42,
            sha256: "a".repeat(64),
            uploaded_at: 0,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    let record =
        crate::api::hub_jobs::seed_hub_record(&pool, "example/probe.png", 80, None, 87).await;
    let mut state = crate::serve::test_app_state(tmp.path(), pool.clone()).await;
    state.api_token_hash = Some(crate::api::auth::hash_password("synthetic-global").unwrap());
    state.baitai_hub_url = Some(hub_url);
    state.baitai_admin_key = Some("synthetic-hub-key".into());
    state.baitai_submit_key = Some("synthetic-submit-key".into());
    state.public_base_url = "https://sakka.example".into();
    let app = crate::api::router(Arc::new(state));
    let request = crate::api::rbac_http_test::post_request(
        &format!("/admin/baitai/jobs/{record}/retry"),
        Some(&session),
        serde_json::json!({}),
    );
    let held_app = app.clone();
    let held = tokio::spawn(async move { held_app.oneshot(request).await.unwrap() });
    tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        hub_gate.started.acquire(),
    )
    .await
    .expect("retry reached hub")
    .unwrap()
    .forget();
    match revocation {
        Revocation::Password => {
            let response = app
                .clone()
                .oneshot(crate::api::rbac_http_test::put_request(
                    "/auth/password",
                    Some(&session),
                    serde_json::json!({
                        "current": "test-password-xyz",
                        "new": "Synthetic-New-Baitai-Retry-3281!"
                    }),
                ))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
        }
        Revocation::Role => {
            crate::api::rbac_http_test::create_test_user(
                &pool,
                "second-retry-admin",
                sakka_db::users::Role::Admin,
            )
            .await;
            assert!(
                sakka_db::users::update_role(&pool, user_id, sakka_db::users::Role::User)
                    .await
                    .unwrap()
            );
        }
        Revocation::None => {}
    }
    hub_gate.release.add_permits(1);
    let status = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, held)
        .await
        .expect("retry completed")
        .unwrap()
        .status();
    match revocation {
        Revocation::Password => assert_eq!(status, StatusCode::UNAUTHORIZED),
        Revocation::Role => assert!(
            matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN),
            "unexpected demotion status: {status}"
        ),
        Revocation::None => assert_eq!(status, StatusCode::OK),
    }
    assert_eq!(
        hub_gate.retried.load(Ordering::SeqCst),
        usize::from(matches!(revocation, Revocation::None))
    );
    hub_task.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn held_hub_retry_cannot_act_after_password_revocation() {
    exercise_retry(Revocation::Password).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn held_hub_retry_cannot_act_after_admin_demotion() {
    exercise_retry(Revocation::Role).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn current_admin_can_retry_hub_job() {
    exercise_retry(Revocation::None).await;
}

#[tokio::test]
async fn local_retry_rejects_revoked_presenting_session() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    crate::api::rbac_http_test::seed_space(&pool, tmp.path(), "example", "public").await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &pool,
        "local-retry-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::media::upsert(
        &pool,
        &sakka_db::media::MediaRow {
            filename: "example/probe.png".into(),
            content_type: "image/png".into(),
            size: 42,
            sha256: "a".repeat(64),
            uploaded_at: 0,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    let id = sakka_db::test_support::baitai_jobs::enqueue(
        &pool,
        "example/probe.png",
        Some("example"),
        "local",
        "avif",
        80,
        None,
    )
    .await
    .unwrap();
    sqlx::query("UPDATE baitai_jobs SET status='failed' WHERE id=$1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool.clone()).await);
    let actor = crate::api::auth::AuthUser {
        id: user_id,
        username: "local-retry-admin".into(),
        role: "admin".into(),
    };
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        "cookie",
        format!("sakka_session={session}").parse().unwrap(),
    );
    sakka_db::sessions::delete(&pool, &session).await.unwrap();
    let result = super::retry_job(
        axum::extract::State(state),
        axum::Extension(actor),
        headers,
        axum::extract::Path(id),
    )
    .await;
    match result {
        Err(error) => assert_eq!(error.0, StatusCode::UNAUTHORIZED),
        Ok(_) => panic!("revoked session retried a local job"),
    }
    assert_eq!(
        sakka_db::baitai_jobs::get(&pool, id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "failed"
    );
}
