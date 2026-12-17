//! A held page row write must keep current operator authority at persistence.

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode, header};
use tower::ServiceExt;

struct ObservedBody {
    rx: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
    started: Arc<tokio::sync::Notify>,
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

async fn fixture() -> (tempfile::TempDir, Arc<crate::serve::AppState>, i64, String) {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "page-operator",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::operators::grant(&state.pool, user_id)
        .await
        .unwrap();
    (tmp, state, user_id, session)
}

async fn seed_page(state: &crate::serve::AppState) {
    sakka_db::pages::create(
        &state.pool,
        "synthetic-page",
        "Original",
        "block",
        "[]",
        "default",
        false,
        0,
        Some("blank-block"),
    )
    .await
    .unwrap();
}

struct HeldPage {
    body_tx: tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    request: tokio::task::JoinHandle<axum::response::Response>,
    remaining: Bytes,
}

async fn hold_page(app: Router, session: &str, update: bool, sections: bool) -> HeldPage {
    let payload = if update {
        serde_json::json!({
            "title": "CTF{page_update_after_password_revocation}",
            "mode": "block", "body": [], "layout": "default", "in_nav": true
        })
    } else {
        serde_json::json!({
            "slug": "ctf-after-revocation",
            "title": "CTF{page_create_after_password_revocation}",
            "template": if sections { "blank-sections" } else { "blank-block" }
        })
    };
    let body = serde_json::to_vec(&payload).unwrap();
    let (body_tx, rx) = tokio::sync::mpsc::channel(2);
    body_tx
        .send(Ok(Bytes::copy_from_slice(&body[..1])))
        .await
        .unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let request = Request::builder()
        .method(if update { "PUT" } else { "POST" })
        .uri(if update {
            "/admin/pages/synthetic-page"
        } else {
            "/admin/pages"
        })
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from_stream(ObservedBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let request = tokio::spawn(async move { app.oneshot(request).await.unwrap() });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("operator request reached JSON body extraction");
    HeldPage {
        body_tx,
        request,
        remaining: Bytes::copy_from_slice(&body[1..]),
    }
}

async fn finish_page(held: HeldPage) -> StatusCode {
    held.body_tx.send(Ok(held.remaining)).await.unwrap();
    drop(held.body_tx);
    held.request.await.unwrap().status()
}

async fn assert_held_page_denied(update: bool, sections: bool, password: bool) {
    let (_tmp, state, user_id, session) = fixture().await;
    if update {
        seed_page(&state).await;
    }
    let app = crate::api::router(state.clone());
    let held = hold_page(app.clone(), &session, update, sections).await;
    if password {
        let changed = app
            .clone()
            .oneshot(crate::api::rbac_http_test::put_request(
                "/auth/password",
                Some(&session),
                serde_json::json!({
                    "current": "test-password-xyz",
                    "new": "Synthetic-New-Page-Password-2801!"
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
        .oneshot(crate::api::rbac_http_test::get_request(
            "/admin/pages",
            Some(&session),
        ))
        .await
        .unwrap();
    assert_eq!(fresh.status(), expected);
    assert_eq!(finish_page(held).await, expected);
    let slug = if update {
        "synthetic-page"
    } else {
        "ctf-after-revocation"
    };
    let stored = sakka_db::pages::get_by_slug(&state.pool, slug)
        .await
        .unwrap();
    if update {
        assert_eq!(stored.unwrap().title, "Original");
    } else {
        assert!(stored.is_none());
        assert!(
            sakka_db::page_drafts::get(&state.pool, slug)
                .await
                .unwrap()
                .is_none()
        );
    }
}

#[tokio::test]
async fn held_create_cannot_finish_after_password_change() {
    assert_held_page_denied(false, false, true).await;
}

#[tokio::test]
async fn held_section_create_cannot_finish_after_password_change() {
    assert_held_page_denied(false, true, true).await;
}

#[tokio::test]
async fn held_update_cannot_finish_after_password_change() {
    assert_held_page_denied(true, false, true).await;
}

#[tokio::test]
async fn held_create_cannot_finish_after_operator_removal() {
    assert_held_page_denied(false, false, false).await;
}

#[tokio::test]
async fn held_update_cannot_finish_after_operator_removal() {
    assert_held_page_denied(true, false, false).await;
}

#[tokio::test]
async fn current_operator_can_create_and_update_pages() {
    let (_tmp, state, _, session) = fixture().await;
    let app = crate::api::router(state.clone());
    let created = app
        .clone()
        .oneshot(crate::api::rbac_http_test::post_request(
            "/admin/pages",
            Some(&session),
            serde_json::json!({
                "slug": "synthetic-page", "title": "Original", "template": "blank-block"
            }),
        ))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::OK);
    let updated = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            "/admin/pages/synthetic-page",
            Some(&session),
            serde_json::json!({
                "title": "Updated", "mode": "block", "body": [],
                "layout": "default", "in_nav": true
            }),
        ))
        .await
        .unwrap();
    assert_eq!(updated.status(), StatusCode::OK);
    let sections = app
        .oneshot(crate::api::rbac_http_test::post_request(
            "/admin/pages",
            Some(&session),
            serde_json::json!({
                "slug": "section-page", "title": "Sections", "template": "blank-sections"
            }),
        ))
        .await
        .unwrap();
    assert_eq!(sections.status(), StatusCode::OK);
    assert_eq!(
        sakka_db::pages::get_by_slug(&state.pool, "synthetic-page")
            .await
            .unwrap()
            .unwrap()
            .title,
        "Updated"
    );
    assert!(
        sakka_db::page_drafts::get(&state.pool, "section-page")
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn invalid_page_request_and_global_token_do_not_write() {
    let (_tmp, state, _, session) = fixture().await;
    let app = crate::api::router(state.clone());
    let invalid = app
        .clone()
        .oneshot(crate::api::rbac_http_test::post_request(
            "/admin/pages",
            Some(&session),
            serde_json::json!({
                "slug": "bad/name", "title": "Bad", "template": "blank-block"
            }),
        ))
        .await
        .unwrap();
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
    let global = Request::builder()
        .method("POST")
        .uri("/admin/pages")
        .header(header::AUTHORIZATION, "Bearer rbac-test-token")
        .extension(crate::api::local_peer())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"slug":"global-page","title":"Global","template":"blank-block"}"#,
        ))
        .unwrap();
    let denied = app.oneshot(global).await.unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    assert!(
        sakka_db::pages::get_by_slug(&state.pool, "global-page")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn held_delete_cannot_remove_page_after_password_revokes_operator() {
    let (_tmp, state, user_id, session) = fixture().await;
    seed_page(&state).await;
    let app = crate::api::router(state.clone());
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("page-delete", "page-operator");
    let request = Request::builder()
        .method("DELETE")
        .uri("/admin/pages/synthetic-page")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("held delete must pass route admission")
        .unwrap();
    sakka_db::users::update_password_by_id(&state.pool, user_id, "new-hash")
        .await
        .unwrap();
    resume.send(()).unwrap();
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert!(
        sakka_db::pages::get_by_slug(&state.pool, "synthetic-page")
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn a_page_delete_dropped_after_its_commit_still_reopens_the_public_site() {
    let (tmp, state, _user_id, session) = fixture().await;
    // A site build needs a theme; the fixture writes only the config.
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    seed_page(&state).await;
    state.build_queue.build().await.unwrap();
    assert!(
        sakka_db::build_revision::public_pages_ready(&state.pool)
            .await
            .unwrap()
    );
    let app = crate::api::router(state.clone());
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("page-delete-committed", "page-operator");
    let request = Request::builder()
        .method("DELETE")
        .uri("/admin/pages/synthetic-page")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    let held = tokio::spawn(app.oneshot(request));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("the delete must reach its commit")
        .unwrap();
    held.abort();
    assert!(held.await.unwrap_err().is_cancelled());
    drop(resume);

    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, state.build_queue.idle())
        .await
        .expect("the build queue must go idle");
    assert!(
        sakka_db::pages::get_by_slug(&state.pool, "synthetic-page")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        sakka_db::build_revision::public_pages_ready(&state.pool)
            .await
            .unwrap(),
        "a page delete dropped after its commit left the public site closed"
    );
}
