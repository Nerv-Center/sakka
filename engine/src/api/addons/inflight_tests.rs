//! Addon placement proofs across credential and operator revocation.

use axum::body::{Body, Bytes};
use axum::http::{Method, Request, StatusCode, header};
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

async fn fixture() -> (
    tempfile::TempDir,
    std::sync::Arc<crate::serve::AppState>,
    i64,
    String,
) {
    fixture_named("held-addon-operator").await
}

async fn fixture_named(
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
    sakka_db::operators::grant(&pool, actor).await.unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &session, actor, 3600)
        .await
        .unwrap();
    let state = std::sync::Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);
    (tmp, state, actor, session)
}

fn placement_request(session: &str, body: Body) -> Request<Body> {
    Request::builder()
        .method(Method::PUT)
        .uri("/addon-placements")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(body)
        .unwrap()
}

async fn assert_held_denied(password: bool) {
    let (_tmp, state, actor, session) = fixture().await;
    let app = crate::api::router(state.clone());
    let (body_tx, body_rx) = tokio::sync::mpsc::channel(2);
    let started = std::sync::Arc::new(tokio::sync::Notify::new());
    body_tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    let held = placement_request(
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
        .expect("placement request reached body extraction");
    if password {
        sakka_db::users::update_password_by_id(&state.pool, actor, "synthetic-new-hash")
            .await
            .unwrap();
    } else {
        sakka_db::operators::revoke(&state.pool, actor)
            .await
            .unwrap();
    }
    body_tx
        .send(Ok(Bytes::from_static(
            b"\"scope\":\"default\",\"slot_id\":\"site-header\",\"addon_id\":\"header-accent\",\"params\":{\"proof\":\"CTF{addon_placed_after_revocation}\"}}",
        )))
        .await
        .unwrap();
    drop(body_tx);
    let status = in_flight.await.unwrap().status();
    assert_eq!(
        status,
        if password {
            StatusCode::UNAUTHORIZED
        } else {
            StatusCode::FORBIDDEN
        }
    );
    assert!(
        sakka_db::addon_placements::list_for_scope(&state.pool, "default")
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn held_placement_cannot_write_after_password_change() {
    assert_held_denied(true).await;
}

#[tokio::test]
async fn held_placement_cannot_write_after_operator_removal() {
    assert_held_denied(false).await;
}

#[tokio::test]
async fn current_operator_can_place_addon() {
    let (_tmp, state, _, session) = fixture().await;
    let app = crate::api::router(state.clone());
    let response = app
        .oneshot(placement_request(
            &session,
            Body::from(
                r##"{"scope":"default","slot_id":"site-header","addon_id":"header-accent","params":{"color":"#f00"}}"##,
            ),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let rows = sakka_db::addon_placements::list_for_scope(&state.pool, "default")
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].params["color"], "#f00");
}

async fn assert_held_delete_denied(password: bool) {
    let username = if password {
        "held-addon-delete-password"
    } else {
        "held-addon-delete-operator"
    };
    let (_tmp, state, actor, session) = fixture_named(username).await;
    sakka_db::addon_placements::place(
        &state.pool,
        "default",
        "site-header",
        "synthetic-addon",
        &serde_json::json!({"proof":"CTF{addon_placement_deleted_after_password_revocation}"}),
    )
    .await
    .unwrap();
    let app = crate::api::router(state.clone());
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("addon-delete", username);
    let request = Request::builder()
        .method(Method::DELETE)
        .uri("/addon-placements?scope=default&slot_id=site-header&addon_id=synthetic-addon")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("held addon deletion must pass route admission")
        .unwrap();
    if password {
        sakka_db::users::update_password_by_id(&state.pool, actor, "synthetic-new-hash")
            .await
            .unwrap();
    } else {
        sakka_db::operators::revoke(&state.pool, actor)
            .await
            .unwrap();
    }
    resume.send(()).unwrap();
    assert_eq!(
        held.await.unwrap().status(),
        if password {
            StatusCode::UNAUTHORIZED
        } else {
            StatusCode::FORBIDDEN
        }
    );
    assert_eq!(
        sakka_db::addon_placements::list_for_scope(&state.pool, "default")
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn held_delete_cannot_remove_addon_after_password_change() {
    assert_held_delete_denied(true).await;
}

#[tokio::test]
async fn held_delete_cannot_remove_addon_after_operator_removal() {
    assert_held_delete_denied(false).await;
}

#[tokio::test]
async fn current_operator_can_remove_addon_placement() {
    let (_tmp, state, _, session) = fixture().await;
    sakka_db::addon_placements::place(
        &state.pool,
        "default",
        "site-header",
        "synthetic-addon",
        &serde_json::json!({}),
    )
    .await
    .unwrap();
    let app = crate::api::router(state.clone());
    let request = Request::builder()
        .method(Method::DELETE)
        .uri("/addon-placements?scope=default&slot_id=site-header&addon_id=synthetic-addon")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.oneshot(request).await.unwrap().status(), StatusCode::OK);
    assert!(
        sakka_db::addon_placements::list_for_scope(&state.pool, "default")
            .await
            .unwrap()
            .is_empty()
    );
}
