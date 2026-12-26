//! HTTP admission, account binding and audit-before-delivery fixtures.
use crate::api::rbac_http_test::{create_test_user, make_state, seed_post_with_file, seed_space};
use crate::serve::AppState;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode};
use sakka_db::users::Role;
use std::sync::Arc;
use tempfile::TempDir;
use tower::ServiceExt;

/// Seconds below the one-hour maximum that test deadlines ask for. The wall
/// clock can step back between the reading a deadline is computed from and
/// the server's check, and a deadline at the maximum would then exceed it.
const DEADLINE_MARGIN: i64 = 60;

mod activity;
mod author_access;
mod concurrency;
mod deadline;
mod media;
mod queue_clock;
mod recovery;

struct Fixture {
    _directory: TempDir,
    state: Arc<AppState>,
    admin: i64,
    token: String,
    other: String,
    member: String,
}

impl Fixture {
    async fn new() -> Self {
        let directory = TempDir::new().unwrap();
        let state = make_state(directory.path()).await;
        seed_space(&state.pool, directory.path(), "vault", "private").await;
        let (admin, token) = create_test_user(&state.pool, "investigator", Role::Admin).await;
        let (_, other) = create_test_user(&state.pool, "another-admin", Role::Admin).await;
        let (owner, member) = create_test_user(&state.pool, "space-owner", Role::User).await;
        sakka_db::permissions::set(&state.pool, owner, "vault", "space-admin")
            .await
            .unwrap();
        seed_post_with_file(
            &state.pool,
            directory.path(),
            "vault",
            "general",
            "secret",
            owner,
            false,
            "public",
        )
        .await;
        Self {
            _directory: directory,
            state,
            admin,
            token,
            other,
            member,
        }
    }

    async fn send(
        &self,
        token: Option<&str>,
        method: &str,
        path: &str,
        body: serde_json::Value,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let mut req = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json");
        if let Some(token) = token {
            req = req.header("cookie", format!("sakka_session={token}"));
        }
        let response = crate::api::router(self.state.clone())
            .oneshot(req.body(Body::from(body.to_string())).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 100 * 1024 * 1024)
            .await
            .unwrap()
            .to_vec();
        (status, headers, bytes)
    }

    async fn grant(&self, url: &str) -> serde_json::Value {
        let (status, _, body) = self
            .send(
                Some(&self.token),
                "POST",
                "/admin/investigations/prepare",
                serde_json::json!({"url":url}),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
        let prepared: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let expires_at = prepared["expires_at"].as_i64().unwrap() - DEADLINE_MARGIN;
        let (status, headers, body) = self.send(Some(&self.token), "POST", "/admin/investigations", serde_json::json!({
            "url":prepared["canonical_reference"], "reason":"Report 817: review the exact reported item", "expires_at":expires_at
        })).await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "{}",
            String::from_utf8_lossy(&body)
        );
        assert!(
            headers["cache-control"]
                .to_str()
                .unwrap()
                .contains("no-store")
        );
        let result: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(!String::from_utf8_lossy(&body).contains("Test content."));
        result
    }
}

#[tokio::test]
async fn prepare_has_no_existence_or_content_side_effects_and_rejects_ambiguous_urls() {
    let f = Fixture::new().await;
    for url in [
        "/blogs/vault/general/secret/",
        "/blogs/missing/general/unknown/",
    ] {
        let (status, _, body) = f
            .send(
                Some(&f.token),
                "POST",
                "/admin/investigations/prepare",
                serde_json::json!({"url":url}),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        assert!(!String::from_utf8_lossy(&body).contains("Test content."));
    }
    assert!(
        sakka_db::investigations::list_for_actor(&f.state.pool, f.admin, 20, 0)
            .await
            .unwrap()
            .is_empty()
    );
    for url in [
        "https://elsewhere.invalid/blogs/vault/general/secret/",
        "//elsewhere.invalid/media/file.png",
        "/blogs/vault/",
        "/media/vault/.variants/file.webp",
        "/media/_meta/file.json",
        "/blogs/vault/general/%2e%2e/",
        "/blogs/vault/general/secret/?other=1",
        "/blogs/vault/general/se%2Fcret/",
        "file:///private/file",
    ] {
        let (status, _, _) = f
            .send(
                Some(&f.token),
                "POST",
                "/admin/investigations/prepare",
                serde_json::json!({"url":url}),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{url}");
    }
}

#[tokio::test]
async fn post_access_is_exact_account_bound_audited_and_does_not_grant_membership() {
    let f = Fixture::new().await;
    let grant = f.grant("/blogs/vault/general/secret/").await;
    let id = grant["id"].as_str().unwrap();
    assert_eq!(
        f.send(
            Some(&f.other),
            "GET",
            &format!("/admin/investigations/{id}/content"),
            serde_json::json!({})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let (status, headers, body) = f
        .send(
            Some(&f.token),
            "GET",
            &format!("/admin/investigations/{id}/content"),
            serde_json::json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&body).contains("Test content."));
    assert!(
        headers["cache-control"]
            .to_str()
            .unwrap()
            .contains("no-store")
    );
    assert_eq!(headers["x-content-type-options"], "nosniff");
    let views: i64 = sqlx::query_scalar(sakka_db::sq(
        "SELECT COUNT(*) FROM investigation_events WHERE grant_id=$1 AND action='viewed'",
    ))
    .bind(id)
    .fetch_one(&f.state.pool)
    .await
    .unwrap();
    assert_eq!(views, 1);
    assert!(
        sakka_db::permissions::get(&f.state.pool, f.admin, "vault")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        f.send(
            Some(&f.token),
            "GET",
            "/spaces/vault/general/posts/secret",
            serde_json::json!({})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let (_, _, list) = f
        .send(
            Some(&f.other),
            "GET",
            "/admin/investigations",
            serde_json::json!({}),
        )
        .await;
    assert!(!String::from_utf8_lossy(&list).contains(id));
}

#[tokio::test]
async fn content_fails_closed_when_its_view_event_cannot_be_saved() {
    let f = Fixture::new().await;
    let grant = f.grant("/blogs/vault/general/secret/").await;
    let id = grant["id"].as_str().unwrap();
    sakka_db::test_support::reject_write_when(
        &f.state.pool,
        "investigation_events",
        "INSERT",
        "NEW.action = 'viewed'",
    )
    .await;
    let (status, _, body) = f
        .send(
            Some(&f.token),
            "GET",
            &format!("/admin/investigations/{id}/content"),
            serde_json::json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(!String::from_utf8_lossy(&body).contains("Test content."));
}

#[tokio::test]
async fn revoked_changed_and_deleted_content_never_reuse_a_grant() {
    let f = Fixture::new().await;
    let grant = f.grant("/blogs/vault/general/secret/").await;
    let id = grant["id"].as_str().unwrap();
    assert_eq!(
        f.send(
            Some(&f.other),
            "POST",
            &format!("/admin/investigations/{id}/end"),
            serde_json::json!({})
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        f.send(
            Some(&f.token),
            "GET",
            &format!("/admin/investigations/{id}/content"),
            serde_json::json!({})
        )
        .await
        .0,
        StatusCode::GONE
    );
    let grant = f.grant("/blogs/vault/general/secret/").await;
    let id = grant["id"].as_str().unwrap();
    sqlx::query("UPDATE posts SET title='Changed' WHERE slug='secret'")
        .execute(&f.state.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE posts SET title='secret' WHERE slug='secret'")
        .execute(&f.state.pool)
        .await
        .unwrap();
    assert_eq!(
        f.send(
            Some(&f.token),
            "GET",
            &format!("/admin/investigations/{id}/content"),
            serde_json::json!({})
        )
        .await
        .0,
        StatusCode::GONE
    );
    let grant = f.grant("/blogs/vault/general/secret/").await;
    let id = grant["id"].as_str().unwrap();
    sakka_db::posts::delete(&f.state.pool, "vault", "general", "secret")
        .await
        .unwrap();
    assert_eq!(
        f.send(
            Some(&f.token),
            "GET",
            &format!("/admin/investigations/{id}/content"),
            serde_json::json!({})
        )
        .await
        .0,
        StatusCode::GONE
    );
}

#[tokio::test]
async fn ordinary_members_anonymous_and_invalid_admission_are_denied() {
    let f = Fixture::new().await;
    for token in [None, Some(f.member.as_str())] {
        let status = f
            .send(
                token,
                "POST",
                "/admin/investigations/prepare",
                serde_json::json!({"url":"/blogs/vault/general/secret/"}),
            )
            .await
            .0;
        assert!(matches!(
            status,
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
        ));
    }
    for (reason, expiry) in [
        ("short", sakka_content::dates::now_seconds() + 3600),
        ("A sufficiently long reason for access", 1),
        ("A sufficiently long reason for access", i64::MAX),
    ] {
        assert_eq!(f.send(Some(&f.token), "POST", "/admin/investigations", serde_json::json!({"url":"/blogs/vault/general/secret/","reason":reason,"expires_at":expiry})).await.0, StatusCode::BAD_REQUEST);
    }
    let grant = f.grant("/blogs/vault/general/secret/").await;
    sakka_db::users::update_role(&f.state.pool, f.admin, Role::User)
        .await
        .unwrap();
    let (status, _, body) = f
        .send(
            Some(&f.token),
            "GET",
            &format!(
                "/admin/investigations/{}/content",
                grant["id"].as_str().unwrap()
            ),
            serde_json::json!({}),
        )
        .await;
    assert!(matches!(
        status,
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
    ));
    assert!(!String::from_utf8_lossy(&body).contains("Test content."));
}

#[tokio::test]
async fn failed_request_audit_creates_no_grant_and_global_tokens_are_not_people() {
    let f = Fixture::new().await;
    let request = Request::builder()
        .method("POST")
        .uri("/admin/investigations/prepare")
        .header("authorization", "Bearer rbac-test-token")
        .extension(crate::api::local_peer())
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({"url":"/blogs/vault/general/secret/"}).to_string(),
        ))
        .unwrap();
    let response = crate::api::router(f.state.clone())
        .oneshot(request)
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    sakka_db::test_support::reject_write_when(
        &f.state.pool,
        "investigation_events",
        "INSERT",
        "NEW.action = 'requested'",
    )
    .await;
    let (status, _, bytes) = f.send(Some(&f.token), "POST", "/admin/investigations", serde_json::json!({
        "url":"/blogs/vault/general/secret/", "reason":"Report 817: exact private item review", "expires_at":sakka_content::dates::now_seconds()+3600-DEADLINE_MARGIN
    })).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(!String::from_utf8_lossy(&bytes).contains("Test content."));
    assert!(
        sakka_db::investigations::list_for_actor(&f.state.pool, f.admin, 20, 0)
            .await
            .unwrap()
            .is_empty()
    );
}
