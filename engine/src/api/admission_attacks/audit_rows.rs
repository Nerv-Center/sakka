//! Audit rows of routes that have no write-after-revocation fixture, when
//! every `audit_log` insert fails.
//!
//! Each test makes the audit insert fail in the database and sends the
//! request through the router: the request must not succeed, and a change it
//! makes in the database must not stand without its row.

use super::*;
use sakka_db::users::Role;

async fn fail_audit_inserts(h: &Harness) {
    sakka_db::test_support::reject_write(h.pool(), "audit_log", "INSERT").await;
}

async fn audit_actions(h: &Harness) -> Vec<String> {
    sqlx::query_scalar("SELECT action FROM audit_log ORDER BY id")
        .fetch_all(h.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn failed_sign_in_writes_its_row_before_the_refusal() {
    let h = Harness::new().await;
    h.user("audit-wrong-password", Role::User).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/login",
            WAN,
            None,
            Some(serde_json::json!({"username": "audit-wrong-password", "password": "wrong"})),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{}", reply.body);
    assert_eq!(
        audit_actions(&h).await,
        [sakka_db::audit::actions::USER_LOGIN_FAIL],
        "the failed sign-in row is written before the response"
    );
}

#[tokio::test]
async fn failed_sign_in_without_its_row_is_an_error() {
    let h = Harness::new().await;
    h.user("audit-failed-guess", Role::User).await;
    fail_audit_inserts(&h).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/login",
            WAN,
            None,
            Some(serde_json::json!({"username": "audit-failed-guess", "password": "wrong"})),
        ))
        .await;
    assert_eq!(
        reply.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "{}",
        reply.body
    );
}

#[tokio::test]
async fn sign_in_without_its_row_creates_no_session() {
    let h = Harness::new().await;
    let id = h.user("audit-sign-in", Role::User).await;
    fail_audit_inserts(&h).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/login",
            WAN,
            None,
            Some(login_body("audit-sign-in")),
        ))
        .await;
    assert_eq!(
        reply.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "{}",
        reply.body
    );
    assert_eq!(reply.session_cookie, None);
    assert_eq!(h.sessions_of(id).await, 0);
}

#[tokio::test]
async fn sign_in_commits_its_row_with_the_session() {
    let h = Harness::new().await;
    h.user("audit-sign-in-row", Role::User).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/login",
            WAN,
            None,
            Some(login_body("audit-sign-in-row")),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(
        audit_actions(&h).await,
        [sakka_db::audit::actions::USER_LOGIN]
    );
}

#[tokio::test]
async fn registration_without_its_row_creates_no_account() {
    let h = Harness::new().await;
    sakka_db::settings::set(h.pool(), sakka_db::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();
    fail_audit_inserts(&h).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/register",
            WAN,
            None,
            Some(serde_json::json!({"username": "audit-new-account", "password": PASSWORD})),
        ))
        .await;
    assert_eq!(
        reply.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "{}",
        reply.body
    );
    assert_eq!(reply.session_cookie, None);
    assert!(h.account("audit-new-account").await.is_none());
}
