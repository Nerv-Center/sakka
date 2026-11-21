//! Held table source writes must not commit once the presenting credential or grant is gone.
#![allow(
    clippy::unwrap_in_result,
    reason = "a broken fixture should panic, not return an error the code under test handles"
)]
use super::tests::{FixtureClock, FixtureDns, configuration, fixture_router};
use crate::api::{
    content_write_revocation_tests::{finish_after_change, finish_after_revocation},
    rbac_http_test::{create_test_user, grant_space_role, make_state, post_request, seed_space},
};
use crate::table_sources::{
    fetch::{FetchContext, FetchError, Http, Response as FetchResponse},
    service::SourceFetchContext,
};
use axum::{
    Router,
    body::to_bytes,
    http::{Request, StatusCode},
};
use sakka_db::users::Role;
use serde_json::{Value, json};
use std::{
    io::Cursor,
    net::SocketAddr,
    sync::{Arc, Mutex, atomic::Ordering, mpsc},
    time::Duration,
};
use tempfile::TempDir;
use tower::ServiceExt;

const SPACE: &str = "held-sources";
const CONNECTIONS: &str = "SELECT COUNT(*) FROM table_source_connections";
const CANDIDATES: &str = "SELECT COUNT(*) FROM table_source_candidates";
const SESSIONS: &str = "SELECT COUNT(*) FROM authoring_sessions";

struct Fixture {
    _tmp: TempDir,
    state: Arc<crate::serve::AppState>,
    user_id: i64,
    session: String,
    connection: String,
}

impl Fixture {
    async fn new(visibility: &str) -> Self {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), SPACE, visibility).await;
        let (user_id, session) = create_test_user(&state.pool, "held-source", Role::User).await;
        grant_space_role(&state.pool, user_id, SPACE, "space-admin").await;
        let created = crate::api::router(state.clone())
            .oneshot(post_request(
                &format!("/spaces/{SPACE}/table-sources"),
                Some(&session),
                configuration(),
            ))
            .await
            .unwrap();
        assert_eq!(created.status(), StatusCode::OK);
        let created: Value =
            serde_json::from_slice(&to_bytes(created.into_body(), 1024 * 1024).await.unwrap())
                .unwrap();
        let connection = created["id"].as_str().unwrap().to_string();
        Self {
            _tmp: tmp,
            state,
            user_id,
            session,
            connection,
        }
    }

    fn item(&self) -> String {
        format!("/spaces/{SPACE}/table-sources/{}", self.connection)
    }

    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql)
            .fetch_one(&self.state.pool)
            .await
            .unwrap()
    }

    async fn head(&self) -> (i64, bool) {
        sqlx::query_as("SELECT current_revision,disabled FROM table_source_connections WHERE id=$1")
            .bind(&self.connection)
            .fetch_one(&self.state.pool)
            .await
            .unwrap()
    }

    async fn without_grant(
        &self,
        app: Router,
        method: &str,
        path: &str,
        body: Value,
    ) -> StatusCode {
        let pool = self.state.pool.clone();
        let user_id = self.user_id;
        finish_after_change(app, &self.session, method, path, body, async move {
            sakka_db::permissions::delete(&pool, user_id, SPACE)
                .await
                .unwrap();
        })
        .await
    }
}

fn update_body() -> Value {
    let mut body = configuration();
    body["expectedRevision"] = "1".into();
    body["label"] = "Late label".into();
    body
}

fn snapshot_body() -> Value {
    json!({
        "target": {"kind": "draft", "draftSessionId": uuid::Uuid::new_v4().to_string()},
        "bindingId": uuid::Uuid::new_v4().to_string(),
        "expectedConnectionRevision": "1",
        "startingSnapshot": null,
    })
}

#[tokio::test]
async fn held_source_create_cannot_commit_after_password_change() {
    let f = Fixture::new("public").await;
    let status = finish_after_revocation(
        crate::api::router(f.state.clone()),
        &f.session,
        "POST",
        &format!("/spaces/{SPACE}/table-sources"),
        configuration(),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(f.count(CONNECTIONS).await, 1);
}

#[tokio::test]
async fn held_source_update_cannot_commit_after_password_change() {
    let f = Fixture::new("public").await;
    let status = finish_after_revocation(
        crate::api::router(f.state.clone()),
        &f.session,
        "PUT",
        &f.item(),
        update_body(),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(f.head().await, (1, false));
}

#[tokio::test]
async fn held_source_disable_cannot_commit_after_password_change() {
    let f = Fixture::new("public").await;
    let status = finish_after_revocation(
        crate::api::router(f.state.clone()),
        &f.session,
        "DELETE",
        &f.item(),
        json!({"expectedRevision": "1"}),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(f.head().await, (1, false));
}

#[tokio::test]
async fn held_snapshot_cannot_fetch_after_password_change() {
    let f = Fixture::new("public").await;
    let (app, calls) = fixture_router(f.state.clone());
    let status = finish_after_revocation(
        app,
        &f.session,
        "POST",
        &format!("{}/snapshot", f.item()),
        snapshot_body(),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(f.count(SESSIONS).await, 0);
}

/// Answers only after the test has revoked the session, so the fetch outlives it.
struct HeldHttp {
    started: Mutex<mpsc::Sender<()>>,
    release: Mutex<mpsc::Receiver<()>>,
}
impl Http for HeldHttp {
    fn get(&self, _: &url::Url, _: SocketAddr, _: Duration) -> Result<FetchResponse, FetchError> {
        self.started.lock().unwrap().send(()).unwrap();
        self.release.lock().unwrap().recv().unwrap();
        Ok(FetchResponse {
            status: 200,
            headers: vec![("content-type".into(), "text/csv".into())],
            body: Box::new(Cursor::new(b"Name,Value\n0012,1\n")),
        })
    }
}

#[tokio::test]
async fn snapshot_fetched_after_password_change_stores_no_candidate() {
    let f = Fixture::new("public").await;
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let context = SourceFetchContext {
        transport: FetchContext::with_dependencies(
            Arc::new(FixtureDns),
            Arc::new(HeldHttp {
                started: Mutex::new(started_tx),
                release: Mutex::new(release_rx),
            }),
            Arc::new(FixtureClock),
        ),
        ..Default::default()
    };
    let app = crate::api::router(f.state.clone()).layer(axum::Extension(context));
    let held = tokio::spawn({
        let app = app.clone();
        let request: Request<axum::body::Body> = post_request(
            &format!("{}/snapshot", f.item()),
            Some(&f.session),
            snapshot_body(),
        );
        async move { app.oneshot(request).await.unwrap().status() }
    });
    tokio::task::spawn_blocking(move || started_rx.recv().unwrap())
        .await
        .unwrap();
    sakka_db::users::update_password_by_id(&f.state.pool, f.user_id, "new")
        .await
        .unwrap();
    release_tx.send(()).unwrap();
    assert_eq!(held.await.unwrap(), StatusCode::UNAUTHORIZED);
    assert_eq!(f.count(CANDIDATES).await, 0);
}

#[tokio::test]
async fn held_source_update_without_a_grant_is_denied_in_a_public_space_and_hidden_in_a_private_one()
 {
    for (visibility, expected) in [
        ("public", StatusCode::FORBIDDEN),
        ("private", StatusCode::NOT_FOUND),
    ] {
        let f = Fixture::new(visibility).await;
        let status = f
            .without_grant(
                crate::api::router(f.state.clone()),
                "PUT",
                &f.item(),
                update_body(),
            )
            .await;
        assert_eq!(status, expected, "{visibility}");
        assert_eq!(f.head().await, (1, false));
    }
}

#[tokio::test]
async fn held_snapshot_without_a_grant_is_denied_in_a_public_space_and_hidden_in_a_private_one() {
    for (visibility, expected) in [
        ("public", StatusCode::FORBIDDEN),
        ("private", StatusCode::NOT_FOUND),
    ] {
        let f = Fixture::new(visibility).await;
        let (app, calls) = fixture_router(f.state.clone());
        let status = f
            .without_grant(
                app,
                "POST",
                &format!("{}/snapshot", f.item()),
                snapshot_body(),
            )
            .await;
        assert_eq!(status, expected, "{visibility}");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
}
