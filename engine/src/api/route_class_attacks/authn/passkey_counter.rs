//! The signature counter of a passkey across sign-ins at
//! `POST /auth/passkey/authenticate/{start,finish}`.
//!
//! A hardware authenticator raises its counter on every assertion, so an
//! assertion whose counter is not above the last one seen comes from a
//! copy of the key. The passkey is stored with counter 0, signs in with
//! counter 5, then presents counter 3, and in a second test presents one
//! counter in two sign-ins at once. Asserts that the later sign-in is refused
//! and creates no session. A passkey synced between devices reports 0 every
//! time and keeps working.

use axum::http::{Method, StatusCode};
use sha2::{Digest, Sha256};

use super::base64url;
use super::passkey_signer::{PUBLIC_X, PUBLIC_Y, hex32, sign};
use crate::api::admission_attacks::{Harness, Reply, WAN, request};
use sakka_db::users::Role;

const CREDENTIAL_ID: &[u8] = b"route-class-counter-credential";
/// The relying party origin of `test_app_state`'s WebAuthn configuration.
const ORIGIN: &str = "http://localhost:8080";

/// Store the test key as a discoverable passkey of `user_id` with sign
/// counter 0.
async fn enroll(h: &Harness, user_id: i64) {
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
        "Hardware key",
        &sakka_db::passkeys::cred_id_to_hex(CREDENTIAL_ID),
    )
    .await
    .unwrap();
}

/// Start a passkey sign-in from the WAN and answer it with the test key,
/// reporting `counter` as the authenticator's signature counter.
async fn sign_in(h: &Harness, user_id: i64, counter: u32) -> Reply {
    let start = h
        .send(request(
            Method::POST,
            "/auth/passkey/authenticate/start",
            WAN,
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
    // User present and user verified, then the counter in big-endian order.
    authenticator_data.push(0x05);
    authenticator_data.extend(counter.to_be_bytes());
    let mut signed = authenticator_data.clone();
    signed.extend(Sha256::digest(client_data.as_bytes()));
    let user_handle = uuid::Uuid::from_u128(user_id as u128);
    let body = serde_json::json!({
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
    });
    h.send(request(
        Method::POST,
        "/auth/passkey/authenticate/finish",
        WAN,
        None,
        Some(body),
    ))
    .await
}

#[tokio::test]
async fn a_passkey_assertion_with_a_lower_counter_than_the_last_is_refused() {
    let h = Harness::new().await;
    let id = h.user("counter-holder", Role::User).await;
    enroll(&h, id).await;

    let first = sign_in(&h, id, 5).await;
    assert_eq!(
        first.status,
        StatusCode::OK,
        "sign-in with counter 5: {}",
        first.body
    );
    assert!(first.session_cookie.is_some());
    assert_eq!(h.sessions_of(id).await, 1);

    let copied = sign_in(&h, id, 3).await;
    assert_ne!(
        copied.status,
        StatusCode::OK,
        "a sign-in with counter 3 after counter 5 was accepted: {}",
        copied.body
    );
    assert!(
        copied.session_cookie.is_none(),
        "the sign-in with counter 3 set a session cookie"
    );
    assert_eq!(
        h.sessions_of(id).await,
        1,
        "the sign-in with counter 3 created a session"
    );
}

#[tokio::test]
async fn two_passkey_sign_ins_with_one_counter_give_one_session() {
    let h = Harness::new().await;
    let id = h.user("counter-twin", Role::User).await;
    enroll(&h, id).await;

    let (first, second) = tokio::join!(sign_in(&h, id, 5), sign_in(&h, id, 5));
    let accepted = [&first, &second]
        .into_iter()
        .filter(|reply| reply.status == StatusCode::OK)
        .count();
    assert_eq!(
        accepted, 1,
        "two sign-ins with counter 5 answered {}: {} and {}: {}",
        first.status, first.body, second.status, second.body
    );
    assert_eq!(h.sessions_of(id).await, 1);
}

#[tokio::test]
async fn a_passkey_that_always_reports_counter_zero_signs_in_again() {
    let h = Harness::new().await;
    let id = h.user("counter-synced", Role::User).await;
    enroll(&h, id).await;

    for attempt in 1..=3 {
        let reply = sign_in(&h, id, 0).await;
        assert_eq!(
            reply.status,
            StatusCode::OK,
            "sign-in {attempt} with counter 0: {}",
            reply.body
        );
        assert_eq!(h.sessions_of(id).await, attempt);
    }
}
