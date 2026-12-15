//! Held account deletion must retain current administrator authority.

use super::*;
use axum::{
    body::Body,
    http::{Request, header},
};
use serde_json::json;
use tower::ServiceExt;

#[tokio::test]
async fn revoked_admin_session_cannot_finish_held_account_delete() {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (_, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "account-delete-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let (target_id, _) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "account-delete-target",
        sakka_db::users::Role::User,
    )
    .await;
    let app = crate::api::router(state.clone());
    let path = format!("/admin/users/{target_id}");
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("account-delete", "account-delete-admin");
    let held_request = Request::builder()
        .method("DELETE")
        .uri(&path)
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(held_request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("held request must reach the final account delete")
        .unwrap();
    let changed = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            "/auth/password",
            Some(&session),
            json!({"current":"test-password-xyz", "new":"Synthetic-New-Account-Password-3514!"}),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    let fresh = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(&path)
                .header(header::COOKIE, format!("sakka_session={session}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(fresh.status(), StatusCode::UNAUTHORIZED);
    resume.send(()).unwrap();
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert!(
        sakka_db::users::find_by_id(&state.pool, target_id)
            .await
            .unwrap()
            .is_some()
    );
}
