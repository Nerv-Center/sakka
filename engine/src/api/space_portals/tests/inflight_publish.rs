//! Held Portal publications must recheck the presenting credential at admission.

use super::*;
use axum::body::Bytes;
use axum::http::header;

#[tokio::test]
async fn portal_publish_rechecks_revoked_session() {
    let (_tmp, state, session) = super::inflight_save::fixture().await;
    let app = crate::api::router(state.clone());
    let mut value = draft();
    value["document"]["sections"][0]["body"] =
        json!("CTF{portal_published_after_password_revocation}");
    let (saved, response) = call(
        state.clone(),
        &session,
        "PUT",
        "/spaces/news/portal/editor",
        json!({"draft":value,"expected_revision":0}),
    )
    .await;
    assert_eq!(saved, StatusCode::OK, "{response}");

    let payload = json!({"expected_revision":1,"request_id":"ctf-portal-publish-after-revocation"})
        .to_string();
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    tx.send(Ok(Bytes::copy_from_slice(&payload.as_bytes()[..1])))
        .await
        .unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let request = Request::builder()
        .method("POST")
        .uri("/spaces/news/portal/publish")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from_stream(super::inflight_save::ObservedBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("Portal publish reached body extraction");
    let changed = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            "/auth/password",
            Some(&session),
            json!({
                "current":"test-password-xyz",
                "new":"Synthetic-New-Portal-Publish-Password-2814!"
            }),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/spaces/news/portal/publish")
                    .header(header::COOKIE, format!("sakka_session={session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    tx.send(Ok(Bytes::copy_from_slice(&payload.as_bytes()[1..])))
        .await
        .unwrap();
    drop(tx);
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    let count: i64 = sqlx::query_scalar(sakka_db::sq(
        "SELECT COUNT(*) FROM publication_operations WHERE resource_kind='space_portal'",
    ))
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn portal_publish_rechecks_current_authority_and_idempotency() {
    let (_tmp, state, session) = super::inflight_save::fixture().await;
    let (saved, response) = call(
        state.clone(),
        &session,
        "PUT",
        "/spaces/news/portal/editor",
        json!({"draft":draft(),"expected_revision":0}),
    )
    .await;
    assert_eq!(saved, StatusCode::OK, "{response}");
    let body = json!({"expected_revision":1,"request_id":"portal-publish-current-authority"});
    let (first, first_body) = call(
        state.clone(),
        &session,
        "POST",
        "/spaces/news/portal/publish",
        body.clone(),
    )
    .await;
    assert_eq!(first, StatusCode::ACCEPTED, "{first_body}");
    let (retry, retry_body) = call(
        state.clone(),
        &session,
        "POST",
        "/spaces/news/portal/publish",
        body,
    )
    .await;
    assert_eq!(retry, StatusCode::ACCEPTED, "{retry_body}");
    assert_eq!(retry_body["id"], first_body["id"]);
    let count: i64 = sqlx::query_scalar(sakka_db::sq(
        "SELECT COUNT(*) FROM publication_operations WHERE resource_kind='space_portal'",
    ))
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(count, 1);
}
