//! Held firewall writes must retain current administrator authority.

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

async fn held_write_after_revocation(action: &str, ip: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (_, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        &format!("firewall-{action}-admin"),
        sakka_db::users::Role::Admin,
    )
    .await;
    if action != "blocklist" {
        {
            let mut writer = sakka_db::test_support::rule_writer(&state.pool).await;
            sakka_db::firewall::block_add(&mut writer, &state.firewall_pool, ip, "prior block")
                .await
                .unwrap();
            writer.commit().await.unwrap();
        }
    }
    let path = format!("/admin/firewall/{action}");
    let app = crate::api::router(state.clone());
    let payload = json!({"ip": ip, "note": "synthetic held rule"})
        .to_string()
        .into_bytes();
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    tx.send(Ok(Bytes::copy_from_slice(&payload[..1])))
        .await
        .unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let held_request = Request::builder()
        .method("POST")
        .uri(&path)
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
        .expect("firewall request reached body extraction");
    let changed = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            "/auth/password",
            Some(&session),
            json!({"current":"test-password-xyz", "new":"Synthetic-New-Firewall-Password-4217!"}),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    let fresh = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(&path)
                .header(header::COOKIE, format!("sakka_session={session}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"ip": ip, "note": "fresh rule"}).to_string(),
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
    assert!(
        !sakka_db::firewall::allow_contains(&state.firewall_pool, ip)
            .await
            .unwrap()
    );
    assert_eq!(
        sakka_db::firewall::block_contains(&state.firewall_pool, ip)
            .await
            .unwrap(),
        action != "blocklist"
    );
}

#[tokio::test]
async fn held_allow_rule_cannot_override_block_after_revocation() {
    held_write_after_revocation("allowlist", "203.0.113.171").await;
}

#[tokio::test]
async fn held_block_rule_cannot_deny_client_after_revocation() {
    held_write_after_revocation("blocklist", "203.0.113.172").await;
}

#[tokio::test]
async fn held_move_cannot_unblock_client_after_revocation() {
    held_write_after_revocation("move-to-allow", "203.0.113.173").await;
}

#[tokio::test]
async fn current_admin_and_global_token_can_still_write_rules() {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (_, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "firewall-current-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let app = crate::api::router(state.clone());
    let cases = [
        (
            "allowlist",
            "203.0.113.181",
            Some(session.as_str()),
            None,
            StatusCode::CREATED,
        ),
        (
            "blocklist",
            "203.0.113.182",
            Some(session.as_str()),
            None,
            StatusCode::CREATED,
        ),
        (
            "move-to-allow",
            "203.0.113.182",
            None,
            Some("Bearer rbac-test-token"),
            StatusCode::OK,
        ),
    ];
    for (action, ip, cookie, authorization, expected) in cases {
        let mut request = Request::builder()
            .method("POST")
            .uri(format!("/admin/firewall/{action}"))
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
                    .body(Body::from(json!({"ip": ip, "note": "control"}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), expected, "{action}");
    }
    assert!(
        sakka_db::firewall::allow_contains(&state.firewall_pool, "203.0.113.181")
            .await
            .unwrap()
    );
    assert!(
        sakka_db::firewall::allow_contains(&state.firewall_pool, "203.0.113.182")
            .await
            .unwrap()
    );
    assert!(
        !sakka_db::firewall::block_contains(&state.firewall_pool, "203.0.113.182")
            .await
            .unwrap()
    );
}
