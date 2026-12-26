//! TOTP continuations after a passkey or linked provider first factor.

use super::passkey::{enroll, signed_assertion};
use super::*;
use sakka_db::{
    admission::access_revision,
    grant_authority::GrantActor,
    users::{AccessUpdate, Role, set_disabled_authorized},
};

async fn change_access(h: &Harness, user_id: i64, disabled: bool) {
    assert_eq!(
        set_disabled_authorized(h.pool(), user_id, disabled, GrantActor::GlobalToken)
            .await
            .unwrap(),
        AccessUpdate::Applied
    );
}

async fn assert_mfa_cannot_cross_access_change(
    h: &Harness,
    user_id: i64,
    starting_revision: i64,
    mfa_token: &str,
) {
    {
        let pending = h.state.mfa_pending.lock().await;
        let challenge = pending.get(mfa_token).expect("pending TOTP challenge");
        assert_eq!(challenge.user_id, user_id);
        assert_eq!(challenge.access_revision, starting_revision);
    }

    change_access(h, user_id, true).await;
    change_access(h, user_id, false).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/totp/verify",
            WAN,
            None,
            Some(serde_json::json!({"mfa_token": mfa_token, "code": totp_code(TOTP_SECRET)})),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    assert!(reply.session_cookie.is_none());
    assert_eq!(h.sessions_of(user_id).await, 0);
}

#[tokio::test]
async fn account_access_passkey_totp_preserves_the_ceremony_revision() {
    let h = Harness::new().await;
    let id = h.user("access-passkey-totp", Role::User).await;
    let other = h.user("unrelated-passkey-account", Role::User).await;
    sakka_db::totp::set_secret(h.pool(), id, TOTP_SECRET)
        .await
        .unwrap();
    enroll(&h, id).await;
    h.set_network_policy(MFA_USER_WAN).await;
    let starting_revision = access_revision(h.pool()).await.unwrap();
    let body = signed_assertion(&h, WAN, id).await;
    // Advance the site revision without changing this account's ability to sign in.
    change_access(&h, other, true).await;
    let first = h
        .send(request(
            Method::POST,
            "/auth/passkey/authenticate/finish",
            WAN,
            None,
            Some(body),
        ))
        .await;
    assert_eq!(first.status, StatusCode::OK);
    let first = first.json();
    let mfa_token = first["mfa_token"].as_str().expect("passkey TOTP challenge");
    assert_mfa_cannot_cross_access_change(&h, id, starting_revision, mfa_token).await;
}

#[tokio::test]
async fn account_access_oidc_totp_preserves_the_authorization_revision() {
    let (h, provider) = oidc::oidc_harness("access-oidc-totp").await;
    let id = oidc::linked(&h, "access-oidc-totp").await;
    let other = h.user("unrelated-oidc-account", Role::User).await;
    sakka_db::totp::set_secret(h.pool(), id, TOTP_SECRET)
        .await
        .unwrap();
    h.set_network_policy(MFA_USER_WAN).await;
    let starting_revision = access_revision(h.pool()).await.unwrap();
    let callback = oidc::begin(&h, WAN, &mut oidc::Cookies::default())
        .await
        .unwrap_or_else(|reply| panic!("OIDC start returned {}", reply.status));
    change_access(&h, other, true).await;
    let first = h.send(callback).await;
    assert_eq!(first.status, StatusCode::SEE_OTHER);
    let location = first.location.expect("OIDC callback redirect");
    let query = location
        .strip_prefix("/_kanri/login?")
        .expect("login redirect");
    let mfa_token = url::form_urlencoded::parse(query.as_bytes())
        .find_map(|(key, value)| (key == "oidc_mfa").then_some(value))
        .expect("OIDC TOTP challenge");
    assert_mfa_cannot_cross_access_change(&h, id, starting_revision, &mfa_token).await;
    provider.abort();
}

#[tokio::test]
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
