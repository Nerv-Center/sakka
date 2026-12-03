//! Audit rows of routes that have no write-after-revocation fixture, when
//! every `audit_log` insert fails.
//!
//! Each test makes the audit insert fail in the database and sends the
//! request through the router: the request must not succeed, and a change it
//! makes in the database must not stand without its row.

use super::passkey::base64url;
use super::passkey_signer::{PUBLIC_X, PUBLIC_Y, hex32};
use super::*;
use sakka_db::users::Role;
use sha2::{Digest, Sha256};

/// The relying party origin of `test_app_state`'s WebAuthn configuration.
const ORIGIN: &str = "http://localhost:8080";
const CREDENTIAL_ID: &[u8] = b"audit-row-enrolled-credential";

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

/// Minimal CBOR: a byte string header.
fn cbor_bytes(bytes: &[u8]) -> Vec<u8> {
    let mut out = match bytes.len() {
        len @ 0..=23 => vec![0x40 | len as u8],
        len @ 24..=255 => vec![0x58, len as u8],
        len => {
            let len = u16::try_from(len).expect("short byte string");
            let [high, low] = len.to_be_bytes();
            vec![0x59, high, low]
        }
    };
    out.extend(bytes);
    out
}

/// Minimal CBOR: a text string.
fn cbor_text(text: &str) -> Vec<u8> {
    assert!(text.len() < 24);
    let mut out = vec![0x60 | text.len() as u8];
    out.extend(text.as_bytes());
    out
}

/// A `none` attestation of the test key for `challenge`, as the browser
/// returns it from `navigator.credentials.create()`.
fn attested_credential(challenge: &str) -> serde_json::Value {
    let client_data = serde_json::json!({
        "type": "webauthn.create",
        "challenge": challenge,
        "origin": ORIGIN,
        "crossOrigin": false,
    })
    .to_string();
    // COSE key: kty EC2, alg ES256, crv P-256, x, y.
    let mut key = vec![0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21];
    key.extend(cbor_bytes(&hex32(PUBLIC_X)));
    key.push(0x22);
    key.extend(cbor_bytes(&hex32(PUBLIC_Y)));
    let mut auth_data = Sha256::digest(b"localhost").to_vec();
    // User present, user verified, attested credential data; counter zero.
    auth_data.extend([0x45, 0, 0, 0, 0]);
    auth_data.extend([0u8; 16]);
    auth_data.extend(u16::try_from(CREDENTIAL_ID.len()).unwrap().to_be_bytes());
    auth_data.extend(CREDENTIAL_ID);
    auth_data.extend(key);
    let mut attestation = vec![0xa3];
    attestation.extend(cbor_text("fmt"));
    attestation.extend(cbor_text("none"));
    attestation.extend(cbor_text("attStmt"));
    attestation.push(0xa0);
    attestation.extend(cbor_text("authData"));
    attestation.extend(cbor_bytes(&auth_data));
    serde_json::json!({
        "id": base64url(CREDENTIAL_ID),
        "rawId": base64url(CREDENTIAL_ID),
        "type": "public-key",
        "extensions": {},
        "response": {
            "attestationObject": base64url(&attestation),
            "clientDataJSON": base64url(client_data.as_bytes()),
        },
    })
}

/// Enroll the test key for the operator through the two registration
/// routes; returns the finish reply.
async fn enroll_passkey(h: &Harness) -> Reply {
    let start = h
        .operator(Method::POST, "/auth/passkey/register/start", None)
        .await;
    assert_eq!(start.status, StatusCode::OK, "{}", start.body);
    let start = start.json();
    let challenge = start["options"]["publicKey"]["challenge"]
        .as_str()
        .unwrap()
        .to_owned();
    h.operator(
        Method::POST,
        "/auth/passkey/register/finish",
        Some(serde_json::json!({
            "state_id": start["state_id"],
            "name": "Audit key",
            "credential": attested_credential(&challenge),
        })),
    )
    .await
}

async fn passkeys_of(h: &Harness, user_id: i64) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM passkeys WHERE user_id=$1")
        .bind(user_id)
        .fetch_one(h.pool())
        .await
        .unwrap()
}

/// The homemade attestation is accepted, so the refusal below comes from
/// the audit insert.
#[tokio::test]
async fn passkey_enrollment_commits_its_row_with_the_key() {
    let h = Harness::new().await;
    let reply = enroll_passkey(&h).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(passkeys_of(&h, h.operator_id).await, 1);
    assert_eq!(
        audit_actions(&h).await,
        [sakka_db::audit::actions::PASSKEY_ADD]
    );
}

#[tokio::test]
async fn passkey_enrollment_without_its_row_stores_no_key() {
    let h = Harness::new().await;
    fail_audit_inserts(&h).await;
    let reply = enroll_passkey(&h).await;
    assert_eq!(
        reply.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "{}",
        reply.body
    );
    assert_eq!(passkeys_of(&h, h.operator_id).await, 0);
}

#[tokio::test]
async fn theme_export_without_its_row_is_an_error() {
    let h = Harness::new().await;
    let theme = h.state.project_dir.join("themes").join("audit-export");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(theme.join("theme.toml"), "name = \"audit-export\"\n").unwrap();
    let reply = h
        .operator(Method::GET, "/themes/audit-export/export", None)
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(
        audit_actions(&h).await,
        [sakka_db::audit::actions::THEME_EXPORT],
        "the export row is written before the archive is sent"
    );
    fail_audit_inserts(&h).await;
    let reply = h
        .operator(Method::GET, "/themes/audit-export/export", None)
        .await;
    assert_eq!(
        reply.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "{}",
        reply.body
    );
}
