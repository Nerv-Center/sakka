//! An administrator who may not read a job's source gets, from every job
//! route, the answer that route gives for a missing job, and the route asks
//! the hub nothing for them.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use tower::ServiceExt;

async fn get_job(State(calls): State<Arc<AtomicUsize>>) -> Json<serde_json::Value> {
    calls.fetch_add(1, Ordering::SeqCst);
    Json(serde_json::json!({
        "id": 87, "media_filename": "hidden/clip.png", "space": "hidden",
        "backend": "local", "kind": "avif", "status": "processing",
        "progress": 0, "attempts": 1, "last_error": null, "created_at": 0,
        "completed_at": null, "claimed_at": 0, "params": null,
        "error_log": null
    }))
}

/// A private space `hidden` with one source, a hub job record for it and a
/// failed local job for it. `owner` is an author there; `outsider` is a
/// site administrator with no role in the space.
struct Fixture {
    app: Router,
    hub_calls: Arc<AtomicUsize>,
    owner: String,
    outsider: String,
    hub_record: i64,
    failed_record: i64,
    hub_task: tokio::task::JoinHandle<()>,
    _tmp: tempfile::TempDir,
}

impl Fixture {
    async fn new() -> Self {
        let hub_calls = Arc::new(AtomicUsize::new(0));
        let hub = Router::new()
            .route("/admin/jobs/87", get(get_job))
            .with_state(hub_calls.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let hub_url = format!("http://{}", listener.local_addr().unwrap());
        let hub_task = tokio::spawn(async move { axum::serve(listener, hub).await.unwrap() });

        let tmp = tempfile::TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        crate::api::rbac_http_test::seed_space(&pool, tmp.path(), "hidden", "private").await;
        let (owner_id, owner) = crate::api::rbac_http_test::create_test_user(
            &pool,
            "space-admin",
            sakka_db::users::Role::Admin,
        )
        .await;
        crate::api::rbac_http_test::grant_space_role(&pool, owner_id, "hidden", "author").await;
        let (_, outsider) = crate::api::rbac_http_test::create_test_user(
            &pool,
            "outside-admin",
            sakka_db::users::Role::Admin,
        )
        .await;
        sakka_db::media::upsert(
            &pool,
            &sakka_db::media::MediaRow {
                filename: "hidden/clip.png".into(),
                content_type: "image/png".into(),
                size: 42,
                sha256: "a".repeat(64),
                uploaded_at: 0,
                uploaded_by: Some(owner_id),
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();
        let hub_record =
            crate::api::hub_jobs::seed_hub_record(&pool, "hidden/clip.png", 80, None, 87).await;
        let failed_record = sakka_db::test_support::baitai_jobs::enqueue(
            &pool,
            "hidden/clip.png",
            Some("hidden"),
            "local",
            "avif",
            80,
            None,
        )
        .await
        .unwrap();
        sakka_db::test_support::baitai_jobs::start(&pool, failed_record)
            .await
            .unwrap();
        sakka_db::test_support::baitai_jobs::mark_failed(&pool, failed_record, "failed", 1)
            .await
            .unwrap();
        let mut state = crate::serve::test_app_state(tmp.path(), pool.clone()).await;
        state.api_token_hash = Some(crate::api::auth::hash_password("synthetic-global").unwrap());
        state.baitai_hub_url = Some(hub_url);
        state.baitai_admin_key = Some("synthetic-hub-key".into());
        let app = crate::api::router(Arc::new(state));
        Self {
            app,
            hub_calls,
            owner,
            outsider,
            hub_record,
            failed_record,
            hub_task,
            _tmp: tmp,
        }
    }

    async fn send(&self, method: &str, uri: &str, session: &str) -> (StatusCode, String) {
        let request = if method == "POST" {
            crate::api::rbac_http_test::post_request(uri, Some(session), serde_json::json!({}))
        } else {
            Request::builder()
                .uri(uri)
                .header("cookie", format!("sakka_session={session}"))
                .body(Body::empty())
                .unwrap()
        };
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    /// Asserts that the outsider's answer for `record` through `route` is the
    /// answer for a job id that does not exist, with that id in its place.
    async fn assert_answers_as_missing(&self, method: &str, route: &str, record: i64) {
        let missing = record + 1000;
        let probed = self
            .send(
                method,
                &route.replace("{id}", &record.to_string()),
                &self.outsider,
            )
            .await;
        let absent = self
            .send(
                method,
                &route.replace("{id}", &missing.to_string()),
                &self.outsider,
            )
            .await;
        assert_eq!(absent.0, StatusCode::NOT_FOUND, "{route}: {}", absent.1);
        assert_eq!(
            probed,
            (
                absent.0,
                absent.1.replace(&missing.to_string(), &record.to_string())
            ),
            "{route}: an outsider's answer for job {record} must match the answer for no job"
        );
    }

    fn hub_calls(&self) -> usize {
        self.hub_calls.load(Ordering::SeqCst)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.hub_task.abort();
    }
}

#[tokio::test]
async fn output_answers_an_outsider_as_if_the_job_did_not_exist() {
    let fixture = Fixture::new().await;
    let route = "/admin/baitai/jobs/{id}/output/avif";
    fixture
        .assert_answers_as_missing("GET", route, fixture.hub_record)
        .await;
    assert_eq!(fixture.hub_calls(), 0, "the hub was asked for an outsider");

    // A caller who may read the source still has the job synced with the hub.
    let uri = route.replace("{id}", &fixture.hub_record.to_string());
    let (status, _) = fixture.send("GET", &uri, &fixture.owner).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(fixture.hub_calls(), 1);
}

#[tokio::test]
async fn retry_answers_an_outsider_as_if_the_job_did_not_exist() {
    let fixture = Fixture::new().await;
    let route = "/admin/baitai/jobs/{id}/retry";
    fixture
        .assert_answers_as_missing("POST", route, fixture.failed_record)
        .await;
    fixture
        .assert_answers_as_missing("POST", route, fixture.hub_record)
        .await;
    assert_eq!(fixture.hub_calls(), 0, "the hub was asked for an outsider");

    let uri = route.replace("{id}", &fixture.hub_record.to_string());
    let (status, _) = fixture.send("POST", &uri, &fixture.owner).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(fixture.hub_calls(), 1);
}

#[tokio::test]
async fn cancel_answers_an_outsider_as_if_the_job_did_not_exist() {
    let fixture = Fixture::new().await;
    let route = "/admin/baitai/jobs/{id}/cancel";
    fixture
        .assert_answers_as_missing("POST", route, fixture.hub_record)
        .await;
    fixture
        .assert_answers_as_missing("POST", route, fixture.failed_record)
        .await;
    assert_eq!(fixture.hub_calls(), 0, "the hub was asked for an outsider");
}
