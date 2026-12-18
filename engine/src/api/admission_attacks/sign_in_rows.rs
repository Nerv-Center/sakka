//! The audit rows of every way to sign in and every way to create an
//! account through the router.
//!
//! A session writes `user.login` naming its account and the client address,
//! and a new account writes `user.create`, each in the transaction that
//! creates it. The failure tests make every `audit_log` insert fail: the
//! sign-in must then create no session, and provisioning no account.

use super::audit_rows::fail_audit_inserts;
use super::oidc::{Cookies, SUBJECT, begin, exchange, linked, oidc_harness};
use super::*;
use sakka_db::audit::actions::{USER_CREATE, USER_LOGIN};
use sakka_db::users::Role;

type AuditRow = (String, Option<i64>, Option<String>);

/// The id of the newest audit row, or 0.
async fn mark(h: &Harness) -> i64 {
    sqlx::query_scalar("SELECT COALESCE(MAX(id), 0) FROM audit_log")
        .fetch_one(h.pool())
        .await
        .unwrap()
}

/// `(action, user, client address)` of the audit rows after `mark`, oldest
/// first.
async fn rows_since(h: &Harness, mark: i64) -> Vec<AuditRow> {
    sqlx::query_as("SELECT action, user_id, ip_addr FROM audit_log WHERE id > $1 ORDER BY id")
        .bind(mark)
        .fetch_all(h.pool())
        .await
        .unwrap()
}

fn row(action: &str, user_id: i64, ip: &str) -> AuditRow {
    (action.to_owned(), Some(user_id), Some(ip.to_owned()))
}

fn totp_verify(mfa_token: &str) -> Request<Body> {
    request(
        Method::POST,
        "/auth/totp/verify",
        WAN,
        None,
        Some(serde_json::json!({"mfa_token": mfa_token, "code": totp_code(TOTP_SECRET)})),
    )
}

fn passkey_finish(body: serde_json::Value) -> Request<Body> {
    request(
        Method::POST,
        "/auth/passkey/authenticate/finish",
        WAN,
        None,
        Some(body),
    )
}

/// A passkey account and the signed assertion that signs it in from the WAN.
async fn passkey_account(h: &Harness, username: &str) -> (i64, serde_json::Value) {
    let id = h.user(username, Role::User).await;
    super::passkey::enroll(h, id).await;
    let body = super::passkey::signed_assertion(h, WAN, id).await;
    (id, body)
}

async fn open_registration(h: &Harness) {
    sakka_db::settings::set(h.pool(), sakka_db::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();
}

#[tokio::test]
async fn password_sign_in_records_the_login() {
    let h = Harness::new().await;
    let id = h.user("row-password", Role::User).await;
    let mark = mark(&h).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/login",
            WAN,
            None,
            Some(login_body("row-password")),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(rows_since(&h, mark).await, [row(USER_LOGIN, id, WAN)]);
}

#[tokio::test]
async fn totp_sign_in_records_the_login() {
    let h = Harness::new().await;
    let (id, mfa) = super::totp::challenged(&h, "row-totp", Role::User, WAN).await;
    let mark = mark(&h).await;
    let reply = h.send(totp_verify(&mfa)).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(rows_since(&h, mark).await, [row(USER_LOGIN, id, WAN)]);
}

#[tokio::test]
async fn totp_sign_in_without_its_row_creates_no_session() {
    let h = Harness::new().await;
    let (id, mfa) = super::totp::challenged(&h, "row-totp-failed", Role::User, WAN).await;
    fail_audit_inserts(&h).await;
    let reply = h.send(totp_verify(&mfa)).await;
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
async fn passkey_sign_in_records_the_login() {
    let h = Harness::new().await;
    let (id, body) = passkey_account(&h, "row-passkey").await;
    let mark = mark(&h).await;
    let reply = h.send(passkey_finish(body)).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(rows_since(&h, mark).await, [row(USER_LOGIN, id, WAN)]);
}

#[tokio::test]
async fn passkey_sign_in_without_its_row_creates_no_session() {
    let h = Harness::new().await;
    let (id, body) = passkey_account(&h, "row-passkey-failed").await;
    fail_audit_inserts(&h).await;
    let reply = h.send(passkey_finish(body)).await;
    assert_eq!(
        reply.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "{}",
        reply.body
    );
    assert_eq!(reply.session_cookie, None);
    assert_eq!(h.sessions_of(id).await, 0);
}

/// The callback only checks the session; the exchange creates it.
#[tokio::test]
async fn oidc_sign_in_records_the_login() {
    let (h, provider) = oidc_harness("row-oidc").await;
    let id = linked(&h, "row-oidc").await;
    let mut cookies = Cookies::default();
    let callback = begin(&h, WAN, &mut cookies).await.unwrap();
    let mark = mark(&h).await;
    let callback = h.send(callback).await;
    let redeemed = exchange(&h, &callback, WAN, &cookies)
        .await
        .unwrap_or_else(|| panic!("no exchange code: {:?}", callback.location));
    assert_eq!(redeemed.status, StatusCode::OK, "{}", redeemed.body);
    assert!(redeemed.session_cookie.is_some());
    assert_eq!(rows_since(&h, mark).await, [row(USER_LOGIN, id, WAN)]);
    provider.abort();
}

#[tokio::test]
async fn oidc_sign_in_without_its_row_creates_no_session() {
    let (h, provider) = oidc_harness("row-oidc-failed").await;
    let id = linked(&h, "row-oidc-failed").await;
    let mut cookies = Cookies::default();
    let callback = begin(&h, WAN, &mut cookies).await.unwrap();
    let callback = h.send(callback).await;
    fail_audit_inserts(&h).await;
    let redeemed = exchange(&h, &callback, WAN, &cookies)
        .await
        .unwrap_or_else(|| panic!("no exchange code: {:?}", callback.location));
    assert_eq!(
        redeemed.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "{}",
        redeemed.body
    );
    assert_eq!(redeemed.session_cookie, None);
    assert_eq!(h.sessions_of(id).await, 0);
    provider.abort();
}

/// The callback creates the account; the exchange signs it in.
#[tokio::test]
async fn oidc_provisioning_records_the_account_and_the_login() {
    let (h, provider) = oidc_harness("row-oidc-new").await;
    open_registration(&h).await;
    let mut cookies = Cookies::default();
    let callback = begin(&h, WAN, &mut cookies).await.unwrap();
    let mark = mark(&h).await;
    let callback = h.send(callback).await;
    let id = h
        .account("row-oidc-new")
        .await
        .unwrap_or_else(|| panic!("no account; callback: {:?}", callback.location))
        .id;
    assert_eq!(rows_since(&h, mark).await, [row(USER_CREATE, id, WAN)]);
    let redeemed = exchange(&h, &callback, WAN, &cookies)
        .await
        .unwrap_or_else(|| panic!("no exchange code: {:?}", callback.location));
    assert_eq!(redeemed.status, StatusCode::OK, "{}", redeemed.body);
    assert_eq!(
        rows_since(&h, mark).await,
        [row(USER_CREATE, id, WAN), row(USER_LOGIN, id, WAN)]
    );
    provider.abort();
}

#[tokio::test]
async fn oidc_provisioning_without_its_row_creates_no_account() {
    let (h, provider) = oidc_harness("row-oidc-new-failed").await;
    open_registration(&h).await;
    let mut cookies = Cookies::default();
    let callback = begin(&h, WAN, &mut cookies).await.unwrap();
    fail_audit_inserts(&h).await;
    let callback = h.send(callback).await;
    assert!(
        h.account("row-oidc-new-failed").await.is_none(),
        "an account row was created; callback: {:?}",
        callback.location
    );
    assert_eq!(
        sakka_db::oidc::find_by_subject(h.pool(), "test", SUBJECT)
            .await
            .unwrap(),
        None,
        "an identity link was created"
    );
    provider.abort();
}

#[tokio::test]
async fn registration_records_the_account_and_the_login() {
    let h = Harness::new().await;
    open_registration(&h).await;
    let mark = mark(&h).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/register",
            WAN,
            None,
            Some(serde_json::json!({"username": "row-registered", "password": PASSWORD})),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let id = h.account("row-registered").await.unwrap().id;
    assert_eq!(
        rows_since(&h, mark).await,
        [row(USER_CREATE, id, WAN), row(USER_LOGIN, id, WAN)]
    );
}

#[tokio::test]
async fn first_admin_setup_records_the_account_and_the_login() {
    let h = super::registration::setup_harness().await;
    let mark = mark(&h).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/register",
            LOCAL,
            None,
            Some(super::registration::setup_body("row-first-admin")),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let id = h.account("row-first-admin").await.unwrap().id;
    assert_eq!(
        rows_since(&h, mark).await,
        [row(USER_CREATE, id, LOCAL), row(USER_LOGIN, id, LOCAL)]
    );
}

/// Deleting an account clears the user id of its rows; the admin audit log
/// still names the account by username and id.
#[tokio::test]
async fn audit_log_names_a_deleted_account() {
    let h = Harness::new().await;
    let id = h.user("row-deleted", Role::User).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/login",
            WAN,
            None,
            Some(login_body("row-deleted")),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let reply = h
        .send(request(
            Method::DELETE,
            &format!("/admin/users/{id}"),
            LOCAL,
            Some(&h.operator_session),
            None,
        ))
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let reply = h
        .send(request(
            Method::GET,
            "/admin/audit?limit=200",
            LOCAL,
            Some(&h.operator_session),
            None,
        ))
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let entries = reply.json();
    let login = entries
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["action"] == USER_LOGIN && entry["ip_addr"] == WAN)
        .unwrap();
    assert_eq!(login["user_id"], serde_json::Value::Null);
    assert_eq!(login["username"], "row-deleted");
    assert_eq!(login["account_id"], id);
}
