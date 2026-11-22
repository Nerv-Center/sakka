//! A TOTP step whose first factor was a passkey, completed after that passkey
//! was removed.

use super::passkey::{enroll, signed_assertion};
use super::*;
use sakka_db::users::Role;

#[tokio::test]
#[ignore = "the TOTP step creates a session after its passkey first factor was deleted"]
async fn totp_step_refused_after_its_passkey_first_factor_is_removed() {
    let h = Harness::new().await;
    let id = h.user("pk-totp-admin", Role::Admin).await;
    sakka_db::totp::set_secret(h.pool(), id, TOTP_SECRET)
        .await
        .unwrap();
    let passkey = enroll(&h, id).await;

    // The admin MFA floor turns the LAN passkey sign-in into a TOTP challenge.
    let body = signed_assertion(&h, LAN, id).await;
    let first = h
        .send(request(
            Method::POST,
            "/auth/passkey/authenticate/finish",
            LAN,
            None,
            Some(body),
        ))
        .await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(first.session_cookie, None);
    let mfa = first.json()["mfa_token"].as_str().unwrap().to_owned();

    // The account owner removes the passkey from another signed-in device.
    let owner_session = session_for(h.pool(), id).await;
    let removed = h
        .send(request(
            Method::DELETE,
            &format!("/auth/passkeys/{passkey}"),
            LOCAL,
            Some(&owner_session),
            None,
        ))
        .await;
    assert_eq!(removed.status, StatusCode::OK, "{}", removed.body);
    assert!(
        sakka_db::passkeys::load_passkeys(h.pool(), id)
            .await
            .unwrap()
            .is_empty()
    );

    let before = h.sessions_of(id).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/totp/verify",
            LAN,
            None,
            Some(serde_json::json!({"mfa_token": mfa, "code": totp_code(TOTP_SECRET)})),
        ))
        .await;
    eprintln!(
        "TOTP step after passkey removal: {} cookie set: {}",
        reply.status,
        reply.session_cookie.is_some()
    );
    assert_eq!(
        reply.session_cookie, None,
        "the response set a session cookie"
    );
    assert_eq!(h.sessions_of(id).await, before, "a session row was created");
}
