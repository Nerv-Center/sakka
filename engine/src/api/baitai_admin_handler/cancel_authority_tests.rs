//! A delayed hub read must not carry revoked administrator authority into cancellation.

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
    canceled: AtomicUsize,
}

impl HubGate {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            started: Semaphore::new(0),
            release: Semaphore::new(0),
            canceled: AtomicUsize::new(0),
        })
    }
}

async fn get_job(State(gate): State<Arc<HubGate>>) -> Json<serde_json::Value> {
    gate.started.add_permits(1);
    gate.release.acquire().await.unwrap().forget();
    Json(serde_json::json!({
        "id": 87, "media_filename": "example/probe.png", "space": "example",
        "backend": "local", "kind": "avif", "status": "pending",
        "progress": 0, "attempts": 0, "last_error": null, "created_at": 0,
        "completed_at": null, "claimed_at": null, "params": null,
        "error_log": null
    }))
}

async fn get_hashes() -> Json<serde_json::Value> {
    Json(serde_json::json!({"hashes": ["a".repeat(64)]}))
}

async fn cancel_job(State(gate): State<Arc<HubGate>>) -> Json<serde_json::Value> {
    gate.canceled.fetch_add(1, Ordering::SeqCst);
    Json(serde_json::json!({"canceled": true}))
}

#[derive(Clone, Copy)]
enum Revocation {
    Password,
    Role,
    None,
}

async fn exercise_cancel(revocation: Revocation) {
    let hub_gate = HubGate::new();
    let hub = Router::new()
        .route("/admin/jobs/87", get(get_job))
        .route("/admin/jobs/87/capability-hashes", get(get_hashes))
        .route("/admin/jobs/87/cancel", post(cancel_job))
        .with_state(hub_gate.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hub_url = format!("http://{}", listener.local_addr().unwrap());
    let hub_task = tokio::spawn(async move { axum::serve(listener, hub).await.unwrap() });

    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    crate::api::rbac_http_test::seed_space(&pool, tmp.path(), "example", "public").await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &pool,
        "cancel-admin",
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
    let app = crate::api::router(Arc::new(state));
    let request = crate::api::rbac_http_test::post_request(
        &format!("/admin/baitai/jobs/{record}/cancel"),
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
    .expect("cancel reached hub")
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
                        "new": "Synthetic-New-Baitai-Cancel-3281!"
                    }),
                ))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
        }
        Revocation::Role => {
            crate::api::rbac_http_test::create_test_user(
                &pool,
                "second-admin",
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
        .expect("cancel completed")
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
    let expected_cancels = usize::from(matches!(revocation, Revocation::None));
    assert_eq!(hub_gate.canceled.load(Ordering::SeqCst), expected_cancels);
    assert_eq!(
        sakka_db::media_cap_revocations::contains(&pool, &"a".repeat(64))
            .await
            .unwrap(),
        expected_cancels == 1
    );
    let ended = sakka_db::baitai_jobs::get(&pool, record)
        .await
        .unwrap()
        .unwrap()
        .status;
    assert_eq!(
        ended,
        if expected_cancels == 1 {
            "canceled"
        } else {
            "pending"
        }
    );
    hub_task.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn held_hub_cancel_cannot_act_after_password_revocation() {
    exercise_cancel(Revocation::Password).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn held_hub_cancel_cannot_act_after_admin_demotion() {
    exercise_cancel(Revocation::Role).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn current_admin_can_cancel_hub_job() {
    exercise_cancel(Revocation::None).await;
}
