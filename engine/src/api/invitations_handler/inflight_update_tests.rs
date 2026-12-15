//! Held invitation updates must retain current administrator authority.

use axum::{
    body::{Body, Bytes},
    http::{Request, StatusCode, header},
};
use serde_json::json;
use std::{
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};
use tower::ServiceExt;

struct ObservedBody {
    rx: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
    started: Arc<tokio::sync::Notify>,
}

impl tokio_stream::Stream for ObservedBody {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let next = self.rx.poll_recv(cx);
        if matches!(next, Poll::Ready(Some(_))) {
            self.started.notify_one();
        }
        next
    }
}

#[tokio::test]
async fn revoked_admin_session_cannot_upgrade_invitation() {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (admin_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "invitation-update-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let token_hash = sakka_auth::sha256_hex("synthetic-invitation-update-token");
    sakka_db::invitations::create(
        &state.pool,
        &sakka_db::invitations::CreateParams {
            token_hash: &token_hash,
            email: None,
            role: "user",
            invited_by: Some(admin_id),
            issuer: sakka_db::invitations::Issuer::User,
            ttl_secs: 3600,
            identity_type: None,
            identity_value: None,
            scope_type: "site",
            scope_value: None,
            max_uses: 1,
            theme: None,
            message: None,
        },
    )
    .await
    .unwrap();

    let app = crate::api::router(state.clone());
    let path = "/admin/invitations/update";
    let payload = json!({"token_hash": token_hash, "role": "admin"})
        .to_string()
        .into_bytes();
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    tx.send(Ok(Bytes::copy_from_slice(&payload[..1])))
        .await
        .unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let held_request = Request::builder()
        .method("POST")
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from_stream(ObservedBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(held_request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("invitation update reached body extraction");

    let changed = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            "/auth/password",
            Some(&session),
            json!({"current":"test-password-xyz", "new":"Synthetic-New-Invitation-Password-9214!"}),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    let fresh = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(path)
                .header(header::COOKIE, format!("sakka_session={session}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"token_hash": token_hash, "role": "admin"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(fresh.status(), StatusCode::UNAUTHORIZED);

    tx.send(Ok(Bytes::copy_from_slice(&payload[1..])))
        .await
        .unwrap();
    drop(tx);
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        sakka_db::invitations::find_by_token_hash(&state.pool, &token_hash)
            .await
            .unwrap()
            .unwrap()
            .role,
        "user"
    );
}

#[tokio::test]
async fn current_admin_and_global_token_keep_site_update_access() {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (admin_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "invitation-update-control-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let app = crate::api::router(state.clone());
    for (label, cookie, authorization) in [
        ("personal", Some(session.as_str()), None),
        ("global", None, Some("Bearer rbac-test-token")),
    ] {
        let token_hash = sakka_auth::sha256_hex(label);
        sakka_db::invitations::create(
            &state.pool,
            &sakka_db::invitations::CreateParams {
                token_hash: &token_hash,
                email: None,
                role: "user",
                invited_by: Some(admin_id),
                issuer: sakka_db::invitations::Issuer::User,
                ttl_secs: 3600,
                identity_type: None,
                identity_value: None,
                scope_type: "site",
                scope_value: None,
                max_uses: 1,
                theme: None,
                message: None,
            },
        )
        .await
        .unwrap();
        let mut request = Request::builder()
            .method("POST")
            .uri("/admin/invitations/update")
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(cookie) = cookie {
            request = request.header(header::COOKIE, format!("sakka_session={cookie}"));
        }
        if let Some(authorization) = authorization {
            request = request
                .header(header::AUTHORIZATION, authorization)
                .extension(crate::api::local_peer());
        }
        let response = app
            .clone()
            .oneshot(
                request
                    .body(Body::from(
                        json!({"token_hash": token_hash, "role": "admin"}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{label}");
        assert_eq!(
            sakka_db::invitations::find_by_token_hash(&state.pool, &token_hash)
                .await
                .unwrap()
                .unwrap()
                .role,
            "admin"
        );
    }
}

#[tokio::test]
async fn private_space_invitation_update_requires_explicit_membership() {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (admin_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "private-invitation-update-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    sqlx::query(sakka_db::sq(
        "INSERT INTO spaces (slug,name,visibility) VALUES ('private-update','Private','private')",
    ))
    .execute(&state.pool)
    .await
    .unwrap();
    let token_hash = sakka_auth::sha256_hex("private-invitation-update");
    sakka_db::invitations::create(
        &state.pool,
        &sakka_db::invitations::CreateParams {
            token_hash: &token_hash,
            email: None,
            role: "user",
            invited_by: Some(admin_id),
            issuer: sakka_db::invitations::Issuer::User,
            ttl_secs: 3600,
            identity_type: None,
            identity_value: None,
            scope_type: "space",
            scope_value: Some("private-update"),
            max_uses: 1,
            theme: None,
            message: None,
        },
    )
    .await
    .unwrap();
    let app = crate::api::router(state.clone());
    for (label, cookie, authorization) in [
        ("global", None, Some("Bearer rbac-test-token")),
        ("unassigned admin", Some(session.as_str()), None),
    ] {
        let mut request = Request::builder()
            .method("POST")
            .uri("/admin/invitations/update")
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(cookie) = cookie {
            request = request.header(header::COOKIE, format!("sakka_session={cookie}"));
        }
        if let Some(authorization) = authorization {
            request = request
                .header(header::AUTHORIZATION, authorization)
                .extension(crate::api::local_peer());
        }
        let response = app
            .clone()
            .oneshot(
                request
                    .body(Body::from(
                        json!({"token_hash": token_hash, "message": "synthetic private edit"})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{label}");
    }
    assert_eq!(
        sakka_db::invitations::find_by_token_hash(&state.pool, &token_hash)
            .await
            .unwrap()
            .unwrap()
            .role,
        "user"
    );
    sakka_db::permissions::set(&state.pool, admin_id, "private-update", "space-admin")
        .await
        .unwrap();
    let allowed = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/admin/invitations/update")
                .header(header::COOKIE, format!("sakka_session={session}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"token_hash": token_hash, "message": "authorized private edit"})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(allowed.status(), StatusCode::OK);
}
