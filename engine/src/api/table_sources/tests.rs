//! Real-router checks for source configuration, disclosure and fetch admission.
#![allow(
    clippy::unwrap_in_result,
    reason = "a broken fixture should panic, not return an error the code under test handles"
)]
use crate::api::rbac_http_test::{
    create_test_user, get_request, grant_space_role, make_state, post_request, put_request,
    seed_space,
};
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
    response::Response,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

pub(super) fn configuration() -> Value {
    json!({"label":"Public sample","endpoint":"https://example.com/table.csv","mapping":{"kind":"csv","delimiter":",","header":true}})
}
async fn body(response: Response) -> Value {
    serde_json::from_slice(
        &to_bytes(response.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap()
}
fn delete_request(uri: &str, token: &str, value: Value) -> Request<Body> {
    Request::builder()
        .method("DELETE")
        .uri(uri)
        .header("content-type", "application/json")
        .header("cookie", format!("sakka_session={token}"))
        .body(Body::from(value.to_string()))
        .unwrap()
}
#[tokio::test]
async fn table_source_http_configuration_is_scoped_private_and_cas_guarded() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (admin, admin_token) =
        create_test_user(&state.pool, "source-admin", sakka_db::users::Role::Admin).await;
    let (writer, writer_token) =
        create_test_user(&state.pool, "source-writer", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, admin, "news", "space-admin").await;
    grant_space_role(&state.pool, writer, "news", "author").await;
    let router = crate::api::router(state.clone());
    let uri = "/spaces/news/table-sources";
    let created = router
        .clone()
        .oneshot(post_request(uri, Some(&admin_token), configuration()))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::OK);
    assert_eq!(created.headers().get("cache-control").unwrap(), "no-store");
    let created = body(created).await;
    let id = created["id"].as_str().unwrap();
    assert_eq!(created["currentRevision"], "1");
    assert!(uuid::Uuid::parse_str(id).is_ok());
    let list = router
        .clone()
        .oneshot(get_request(uri, Some(&writer_token)))
        .await
        .unwrap();
    assert_eq!(list.status(), StatusCode::OK);
    assert_eq!(list.headers().get("cache-control").unwrap(), "no-store");
    let list = body(list).await;
    assert_eq!(list[0]["id"], id);
    assert!(!list.to_string().contains("endpoint"));
    assert!(!list.to_string().contains("example.com"));
    let denied = router
        .clone()
        .oneshot(post_request(uri, Some(&writer_token), configuration()))
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    let mut invalid = configuration();
    invalid["endpoint"] = "http://127.0.0.1/private?token=hidden".into();
    let invalid = router
        .clone()
        .oneshot(post_request(uri, Some(&admin_token), invalid))
        .await
        .unwrap();
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
    assert_eq!(body(invalid).await["code"], "invalid");
    let mut unknown = configuration();
    unknown["actorId"] = writer.into();
    let unknown = router
        .clone()
        .oneshot(post_request(uri, Some(&admin_token), unknown))
        .await
        .unwrap();
    assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);
    for endpoint in [
        "https://user:secret@example.com/table.csv",
        "https://example.com/table.csv#secret",
    ] {
        let mut credential = configuration();
        credential["endpoint"] = endpoint.into();
        let rejected = router
            .clone()
            .oneshot(post_request(uri, Some(&admin_token), credential))
            .await
            .unwrap();
        assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
        let error = body(rejected).await;
        assert_eq!(error["code"], "invalid");
        assert!(!error.to_string().contains("secret"));
    }
    let item = format!("{uri}/{id}");
    let mut update = configuration();
    update["expectedRevision"] = "1".into();
    update["label"] = "Updated source".into();
    let updated = router
        .clone()
        .oneshot(put_request(&item, Some(&admin_token), update.clone()))
        .await
        .unwrap();
    assert_eq!(updated.status(), StatusCode::OK);
    assert_eq!(body(updated).await["currentRevision"], "2");
    let conflict = router
        .clone()
        .oneshot(put_request(&item, Some(&admin_token), update))
        .await
        .unwrap();
    assert_eq!(conflict.status(), StatusCode::CONFLICT);
    assert_eq!(body(conflict).await["code"], "conflict");
    let stale_disable = router
        .clone()
        .oneshot(delete_request(
            &item,
            &admin_token,
            json!({"expectedRevision":"1"}),
        ))
        .await
        .unwrap();
    assert_eq!(stale_disable.status(), StatusCode::CONFLICT);
    let disabled = router
        .clone()
        .oneshot(delete_request(
            &item,
            &admin_token,
            json!({"expectedRevision":"2"}),
        ))
        .await
        .unwrap();
    assert_eq!(disabled.status(), StatusCode::OK);
    assert_eq!(body(disabled).await["disabled"], true);
    grant_space_role(&state.pool, admin, "news", "reader").await;
    let revoked = router
        .oneshot(post_request(uri, Some(&admin_token), configuration()))
        .await
        .unwrap();
    assert_eq!(revoked.status(), StatusCode::FORBIDDEN);
}
#[tokio::test]
async fn table_source_http_snapshot_rejects_disabled_stale_and_forged_scope() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    seed_space(&state.pool, tmp.path(), "other", "public").await;
    let (actor, token) =
        create_test_user(&state.pool, "snapshot-admin", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, actor, "news", "space-admin").await;
    grant_space_role(&state.pool, actor, "other", "space-admin").await;
    let config = sakka_db::table_sources::create(
        &state.pool,
        sakka_db::test_support::writer(&state.pool, actor)
            .await
            .grant(),
        "news",
        &uuid::Uuid::new_v4().to_string(),
        "Sample",
        "https://example.com/private?token=hidden",
        &sakka_content::content::table_sources::TableMappingV1::Csv {
            delimiter: sakka_content::content::table_sources::CsvDelimiter::Comma,
            header: true,
        },
    )
    .await
    .unwrap();
    let id = &config.connection.id;
    let (router, calls) = fixture_router(state.clone());
    let snapshot = json!({"target":{"kind":"draft","draftSessionId":uuid::Uuid::new_v4().to_string()},"bindingId":uuid::Uuid::new_v4().to_string(),"expectedConnectionRevision":"2","startingSnapshot":null});
    let uri = format!("/spaces/news/table-sources/{id}/snapshot");
    let stale = router
        .clone()
        .oneshot(post_request(&uri, Some(&token), snapshot.clone()))
        .await
        .unwrap();
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    assert_eq!(body(stale).await["code"], "source_changed");
    sakka_db::table_sources::disable(
        &state.pool,
        sakka_db::test_support::writer(&state.pool, actor)
            .await
            .grant(),
        "news",
        id,
        1,
    )
    .await
    .unwrap();
    let disabled = router
        .clone()
        .oneshot(post_request(&uri, Some(&token), snapshot.clone()))
        .await
        .unwrap();
    assert_eq!(disabled.status(), StatusCode::CONFLICT);
    let wrong_uri = format!("/spaces/other/table-sources/{id}/snapshot");
    let wrong = router
        .clone()
        .oneshot(post_request(&wrong_uri, Some(&token), snapshot.clone()))
        .await
        .unwrap();
    assert_eq!(wrong.status(), StatusCode::NOT_FOUND);
    let mut forged = snapshot;
    forged["space"] = "other".into();
    let unknown = router
        .clone()
        .oneshot(post_request(&uri, Some(&token), forged))
        .await
        .unwrap();
    assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);
    let listed = router
        .oneshot(get_request("/spaces/news/table-sources", Some(&token)))
        .await
        .unwrap();
    let listed = body(listed).await.to_string();
    assert!(!listed.contains("hidden"));
    assert!(!listed.contains("token"));
    assert!(!listed.contains("example.com"));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

use crate::table_sources::{
    fetch::{Clock, Dns, FetchContext, FetchError, Http, Response as FetchResponse},
    service::SourceFetchContext,
};
use std::{
    io::Cursor,
    net::{IpAddr, SocketAddr},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
pub(super) struct FixtureDns;
impl Dns for FixtureDns {
    fn resolve(&self, _: &str) -> Result<Vec<IpAddr>, FetchError> {
        Ok(vec!["8.8.8.8".parse().unwrap()])
    }
}
pub(super) struct FixtureClock;
impl Clock for FixtureClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}
struct FixtureHttp(Arc<AtomicUsize>);
impl Http for FixtureHttp {
    fn get(&self, _: &url::Url, _: SocketAddr, _: Duration) -> Result<FetchResponse, FetchError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(FetchResponse {
            status: 200,
            headers: vec![("content-type".into(), "text/csv".into())],
            body: Box::new(Cursor::new(b"Name,Value\n0012,=SUM(A1)\n")),
        })
    }
}
pub(super) fn fixture_router(
    state: Arc<crate::serve::AppState>,
) -> (axum::Router, Arc<AtomicUsize>) {
    let count = Arc::new(AtomicUsize::new(0));
    let context = SourceFetchContext {
        transport: FetchContext::with_dependencies(
            Arc::new(FixtureDns),
            Arc::new(FixtureHttp(count.clone())),
            Arc::new(FixtureClock),
        ),
        ..Default::default()
    };
    (
        crate::api::router(state).layer(axum::Extension(context)),
        count,
    )
}
#[tokio::test]
async fn table_source_http_snapshot_issues_a_private_candidate_without_mutating_a_post() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (actor, token) =
        create_test_user(&state.pool, "snapshot-owner", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, actor, "news", "space-admin").await;
    let (router, calls) = fixture_router(state.clone());
    let created = router
        .clone()
        .oneshot(post_request(
            "/spaces/news/table-sources",
            Some(&token),
            configuration(),
        ))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::OK);
    let created = body(created).await;
    let id = created["id"].as_str().unwrap();
    grant_space_role(&state.pool, actor, "news", "author").await;
    let request = json!({"target":{"kind":"draft","draftSessionId":uuid::Uuid::new_v4().to_string()},"bindingId":uuid::Uuid::new_v4().to_string(),"expectedConnectionRevision":"1","startingSnapshot":null});
    let uri = format!("/spaces/news/table-sources/{id}/snapshot");
    let snapshot = router
        .clone()
        .oneshot(post_request(&uri, Some(&token), request.clone()))
        .await
        .unwrap();
    assert_eq!(snapshot.status(), StatusCode::OK);
    assert_eq!(snapshot.headers().get("cache-control").unwrap(), "no-store");
    let snapshot = body(snapshot).await;
    assert_eq!(
        snapshot["snapshot"]["csvUtf8"],
        "Name,Value\n0012,=SUM(A1)\n"
    );
    assert_eq!(snapshot["bindingId"], request["bindingId"]);
    assert_eq!(snapshot["target"], request["target"]);
    assert_eq!(snapshot["connectionId"], id);
    assert_eq!(snapshot["connectionRevision"], "1");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let articles: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(articles, 0);
    assert!(!snapshot.to_string().contains("example.com"));
    let mut oversized = request;
    oversized["bindingId"] = "x".repeat(64 * 1024).into();
    let rejected = router
        .oneshot(post_request(&uri, Some(&token), oversized))
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body(rejected).await["code"], "limit");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn table_source_http_accepts_public_https_query_parameters_without_disclosure() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (actor, token) = create_test_user(
        &state.pool,
        "query-source-admin",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, actor, "news", "space-admin").await;
    let router = crate::api::router(state.clone());
    let mut config = configuration();
    config["endpoint"] = "https://example.com/data?format=csv".into();
    let created = router
        .clone()
        .oneshot(post_request(
            "/spaces/news/table-sources",
            Some(&token),
            config,
        ))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::OK);
    let created = body(created).await;
    let id = created["id"].as_str().unwrap();
    let stored = sakka_db::table_sources::get(&state.pool, actor, "news", id)
        .await
        .unwrap();
    assert_eq!(stored.endpoint, "https://example.com/data?format=csv");
    grant_space_role(&state.pool, actor, "news", "author").await;
    let listed = router
        .oneshot(get_request("/spaces/news/table-sources", Some(&token)))
        .await
        .unwrap();
    assert_eq!(listed.status(), StatusCode::OK);
    let listed = body(listed).await;
    assert_eq!(listed[0]["id"], id);
    assert!(!listed.to_string().contains("example.com"));
    assert!(!listed.to_string().contains("format=csv"));
}
