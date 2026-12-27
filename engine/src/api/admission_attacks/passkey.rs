//! Passkey sign-in (`POST /auth/passkey/authenticate/{start,finish}`).

use super::passkey_signer::{PUBLIC_X, PUBLIC_Y, hex32, sign};
use super::*;
use crate::api::auth::credential_race_tests::install;
use sakka_db::users::Role;
use sha2::{Digest, Sha256};

const CREDENTIAL_ID: &[u8] = b"admission-attack-credential-01";
/// The relying party origin of `test_app_state`'s WebAuthn configuration.
const ORIGIN: &str = "http://localhost:8080";

pub(super) fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..=chunk.len() {
            out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

/// Store the test key as a discoverable passkey of `user_id`; returns its row id.
pub(super) async fn enroll(h: &Harness, user_id: i64) -> i64 {
    let json = serde_json::json!({
        "cred": {
            "cred_id": base64url(CREDENTIAL_ID),
            "cred": {
                "type_": "ES256",
                "key": {"EC_EC2": {
                    "curve": "SECP256R1",
                    "x": base64url(&hex32(PUBLIC_X)),
                    "y": base64url(&hex32(PUBLIC_Y)),
                }},
            },
            "counter": 0,
            "transports": null,
            "user_verified": true,
            "backup_eligible": false,
            "backup_state": false,
            "registration_policy": "required",
            "extensions": {},
            "attestation": {"data": "None", "metadata": "None"},
            "attestation_format": "none",
        }
    })
    .to_string();
    serde_json::from_str::<webauthn_rs::prelude::Passkey>(&json).expect("stored passkey shape");
    sakka_db::passkeys::insert(
        h.pool(),
        user_id,
        &json,
        "Test key",
        &sakka_db::passkeys::cred_id_to_hex(CREDENTIAL_ID),
    )
    .await
    .unwrap()
}

/// Start a passkey sign-in from `ip` and sign its challenge with the test key.
/// Returns the finish request body.
pub(super) async fn signed_assertion(h: &Harness, ip: &str, user_id: i64) -> serde_json::Value {
    let start = h
        .send(request(
            Method::POST,
            "/auth/passkey/authenticate/start",
            ip,
            None,
            None,
        ))
        .await;
    assert_eq!(start.status, StatusCode::OK, "{}", start.body);
    let start = start.json();
    let challenge = start["options"]["publicKey"]["challenge"]
        .as_str()
        .unwrap()
        .to_owned();
    let client_data = serde_json::json!({
        "type": "webauthn.get",
        "challenge": challenge,
        "origin": ORIGIN,
        "crossOrigin": false,
    })
    .to_string();
    let mut authenticator_data = Sha256::digest(b"localhost").to_vec();
    // User present and user verified; signature counter zero.
    authenticator_data.extend([0x05, 0, 0, 0, 0]);
    let mut signed = authenticator_data.clone();
    signed.extend(Sha256::digest(client_data.as_bytes()));
    let user_handle = uuid::Uuid::from_u128(user_id as u128);
    serde_json::json!({
        "state_id": start["state_id"],
        "credential": {
            "id": base64url(CREDENTIAL_ID),
            "rawId": base64url(CREDENTIAL_ID),
            "type": "public-key",
            "extensions": {},
            "response": {
                "authenticatorData": base64url(&authenticator_data),
                "clientDataJSON": base64url(client_data.as_bytes()),
                "signature": base64url(&sign(&signed)),
                "userHandle": base64url(user_handle.as_bytes()),
            },
        },
    })
}

async fn passkey_user(h: &Harness, username: &str, role: Role) -> i64 {
    let id = h.user(username, role).await;
    enroll(h, id).await;
    id
}

fn finish(ip: &str, body: serde_json::Value) -> Request<Body> {
    request(
        Method::POST,
        "/auth/passkey/authenticate/finish",
        ip,
        None,
        Some(body),
    )
}

#[tokio::test]
async fn account_access_passkey_requires_a_fresh_ceremony_after_enable() {
    use sakka_db::{
        grant_authority::GrantActor,
        users::{AccessUpdate, set_disabled_authorized},
    };

    let h = Harness::new().await;
    let id = passkey_user(&h, "access-passkey", Role::User).await;
    let before_disable = signed_assertion(&h, WAN, id).await;
    assert_eq!(
        set_disabled_authorized(h.pool(), id, true, GrantActor::GlobalToken)
            .await
            .unwrap(),
        AccessUpdate::Applied
    );
    let while_disabled = signed_assertion(&h, WAN, id).await;
    assert_eq!(
        set_disabled_authorized(h.pool(), id, false, GrantActor::GlobalToken)
            .await
            .unwrap(),
        AccessUpdate::Applied
    );
    for assertion in [before_disable, while_disabled] {
        let reply = h.send(finish(WAN, assertion)).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
        assert!(reply.session_cookie.is_none());
    }
    assert_eq!(h.sessions_of(id).await, 0);
    let fresh = signed_assertion(&h, WAN, id).await;
    let reply = h.send(finish(WAN, fresh)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(reply.session_cookie.is_some());
}

/// The homemade assertion is accepted, so refusals below come from policy.
#[tokio::test]
async fn passkey_sign_in_from_wan_creates_a_session_when_policy_allows() {
    let h = Harness::new().await;
    let id = passkey_user(&h, "pk-control", Role::User).await;
    let body = signed_assertion(&h, WAN, id).await;
    let reply = h.send(finish(WAN, body)).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert!(reply.session_cookie.is_some());
    assert_eq!(h.sessions_of(id).await, 1);
}

#[tokio::test]
pub(super) async fn passkey_session_refused_when_wan_deny_lands_after_policy_check() {
    let h = Harness::new().await;
    let id = passkey_user(&h, "pk-deny-race", Role::User).await;
    let body = signed_assertion(&h, WAN, id).await;
    let (started, resume) = install("passkey-session", "pk-deny-race");
    let task = h.spawn(finish(WAN, body));
    reached(started).await;
    h.set_network_policy(DENY_USER_WAN).await;
    resume.send(()).unwrap();
    let reply = joined(task).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_eq!(reply.session_cookie, None);
    assert_eq!(h.sessions_of(id).await, 0);
}

#[tokio::test]
async fn passkey_session_refused_when_mfa_requirement_lands_after_policy_check() {
    let h = Harness::new().await;
    let id = passkey_user(&h, "pk-mfa-race", Role::User).await;
    let body = signed_assertion(&h, WAN, id).await;
    let (started, resume) = install("passkey-session", "pk-mfa-race");
    let task = h.spawn(finish(WAN, body));
    reached(started).await;
    h.set_network_policy(MFA_USER_WAN).await;
    resume.send(()).unwrap();
    let reply = joined(task).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_eq!(reply.session_cookie, None);
    assert_eq!(h.sessions_of(id).await, 0);
}

#[tokio::test]
pub(super) async fn passkey_session_refused_when_address_block_lands_during_request() {
    let h = Harness::new().await;
    let id = passkey_user(&h, "pk-block-race", Role::User).await;
    let body = signed_assertion(&h, WAN, id).await;
    let held = HeldRequest::new(
        Method::POST,
        "/auth/passkey/authenticate/finish",
        WAN,
        None,
        body,
    )
    .start(&h)
    .await;
    h.block_ip(WAN).await;
    let reply = held.finish().await;
    eprintln!(
        "held passkey finish after block: {} {}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.session_cookie, None,
        "the response set a session cookie"
    );
    assert_eq!(h.sessions_of(id).await, 0, "a session row was created");
}

#[tokio::test]
async fn passkey_sign_in_refused_from_blocked_address() {
    let h = Harness::new().await;
    let id = passkey_user(&h, "pk-blocked", Role::User).await;
    let body = signed_assertion(&h, WAN, id).await;
    h.block_ip(WAN).await;
    let reply = h.send(finish(WAN, body)).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_eq!(reply.session_cookie, None);
    assert_eq!(h.sessions_of(id).await, 0);
}

#[tokio::test]
async fn passkey_sign_in_refused_from_denied_zone() {
    let h = Harness::new().await;
    let id = passkey_user(&h, "pk-denied-zone", Role::User).await;
    h.set_network_policy(DENY_USER_WAN).await;
    let body = signed_assertion(&h, WAN, id).await;
    let reply = h.send(finish(WAN, body)).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_eq!(reply.session_cookie, None);
    assert_eq!(h.sessions_of(id).await, 0);
}

#[tokio::test]
async fn passkey_sign_in_refuses_admin_without_mfa_outside_localhost() {
    let h = Harness::new().await;
    let id = passkey_user(&h, "pk-admin", Role::Admin).await;
    for ip in [WAN, LAN] {
        let body = signed_assertion(&h, ip, id).await;
        let reply = h.send(finish(ip, body)).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{ip}: {}", reply.body);
        assert!(
            reply.body.contains("sakka setup totp pk-admin"),
            "{ip}: {}",
            reply.body
        );
        assert_eq!(reply.session_cookie, None, "{ip}");
    }
    assert_eq!(h.sessions_of(id).await, 0);
}

/// A failed lookup says nothing about the account, so the reply must not tell
/// its owner to set up two-factor authentication.
#[tokio::test]
async fn passkey_authenticator_lookup_failure_is_a_server_error() {
    let h = Harness::new().await;
    let id = passkey_user(&h, "pk-lookup", Role::Admin).await;
    let body = signed_assertion(&h, WAN, id).await;
    sqlx::query("ALTER TABLE user_totp RENAME TO user_totp_unavailable")
        .execute(h.pool())
        .await
        .unwrap();
    let reply = h.send(finish(WAN, body)).await;
    assert_eq!(
        reply.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "{}",
        reply.body
    );
    assert_eq!(reply.session_cookie, None);
    assert_eq!(h.sessions_of(id).await, 0);
}
