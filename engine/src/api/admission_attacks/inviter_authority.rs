//! Invitation redemption (`POST /auth/register` with `invitation_token`):
//! network policy during redemption and the inviter's authority at redemption.

use super::*;
use crate::api::auth::credential_race_tests::install;
use sakka_db::users::Role;

fn redeem(username: &str, token: &str) -> serde_json::Value {
    serde_json::json!({"username": username, "password": PASSWORD, "invitation_token": token})
}

/// Create an invitation through `POST /admin/invitations` as `session`.
async fn admin_invitation(h: &Harness, session: &str, role: &str) -> String {
    let reply = h
        .send(request(
            Method::POST,
            "/admin/invitations",
            LOCAL,
            Some(session),
            Some(serde_json::json!({"role": role})),
        ))
        .await;
    assert_eq!(
        reply.status,
        StatusCode::OK,
        "create invitation: {}",
        reply.body
    );
    reply.json()["token"].as_str().unwrap().to_owned()
}

async fn use_count(h: &Harness, token: &str) -> i64 {
    sqlx::query_scalar("SELECT use_count FROM invitations WHERE token_hash=$1")
        .bind(sakka_auth::sha256_hex(token))
        .fetch_one(h.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn invitation_redemption_refused_when_wan_deny_lands_after_policy_check() {
    let h = Harness::new().await;
    let token = admin_invitation(&h, &h.operator_session.clone(), "user").await;
    let (started, resume) = install("register-open-check", "inv-deny-race");
    let task = h.spawn(request(
        Method::POST,
        "/auth/register",
        WAN,
        None,
        Some(redeem("inv-deny-race", &token)),
    ));
    reached(started).await;
    h.set_network_policy(DENY_USER_WAN).await;
    resume.send(()).unwrap();
    let reply = joined(task).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_eq!(reply.session_cookie, None);
    assert!(h.account("inv-deny-race").await.is_none());
    assert_eq!(use_count(&h, &token).await, 0);
}

#[tokio::test]
#[ignore = "an in-flight redemption creates an account after its address is blocked"]
async fn invitation_redemption_refused_when_address_block_lands_during_request() {
    let h = Harness::new().await;
    let token = admin_invitation(&h, &h.operator_session.clone(), "user").await;
    let held = HeldRequest::new(
        Method::POST,
        "/auth/register",
        WAN,
        None,
        redeem("inv-block-race", &token),
    )
    .start(&h)
    .await;
    h.block_ip(WAN).await;
    let reply = held.finish().await;
    eprintln!(
        "held invitation redemption after block: {} {}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.session_cookie, None,
        "the response set a session cookie"
    );
    assert!(
        h.account("inv-block-race").await.is_none(),
        "an account row was created"
    );
}

#[tokio::test]
async fn invitation_redemption_refused_from_denied_zone() {
    let h = Harness::new().await;
    let token = admin_invitation(&h, &h.operator_session.clone(), "user").await;
    h.set_network_policy(DENY_USER_WAN).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/register",
            WAN,
            None,
            Some(redeem("inv-denied-zone", &token)),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert!(h.account("inv-denied-zone").await.is_none());
    assert_eq!(use_count(&h, &token).await, 0);
}

#[tokio::test]
async fn invitation_redemption_refused_from_blocked_address() {
    let h = Harness::new().await;
    let token = admin_invitation(&h, &h.operator_session.clone(), "user").await;
    h.block_ip(WAN).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/register",
            WAN,
            None,
            Some(redeem("inv-blocked", &token)),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert!(h.account("inv-blocked").await.is_none());
}

/// An admin-role invitation redeemed on localhost after its inviter lost the
/// admin role. Localhost keeps the admin MFA floor out of the way, so only the
/// inviter's authority can refuse it.
#[tokio::test]
#[ignore = "an admin invitation from a demoted admin still creates an admin"]
async fn admin_invitation_grants_no_admin_role_after_inviter_demotion() {
    let h = Harness::new().await;
    let inviter = h.user("demoted-inviter", Role::Admin).await;
    let inviter_session = session_for(h.pool(), inviter).await;
    let token = admin_invitation(&h, &inviter_session, "admin").await;
    let demote = h
        .operator(
            Method::PATCH,
            &format!("/admin/users/{inviter}/role"),
            Some(serde_json::json!({"role": "user"})),
        )
        .await;
    assert_eq!(demote.status, StatusCode::OK, "{}", demote.body);

    let reply = h
        .send(request(
            Method::POST,
            "/auth/register",
            LOCAL,
            None,
            Some(redeem("invited-by-demoted", &token)),
        ))
        .await;
    let role = h.account("invited-by-demoted").await.map(|user| user.role);
    eprintln!(
        "redeemed after inviter demotion: {} {}; new account role: {role:?}",
        reply.status, reply.body
    );
    assert_ne!(
        role.as_deref(),
        Some("admin"),
        "the new account is an admin"
    );
}

#[tokio::test]
#[ignore = "an admin invitation from a deleted admin still creates an admin"]
async fn admin_invitation_grants_no_admin_role_after_inviter_deletion() {
    let h = Harness::new().await;
    let inviter = h.user("deleted-inviter", Role::Admin).await;
    let inviter_session = session_for(h.pool(), inviter).await;
    let token = admin_invitation(&h, &inviter_session, "admin").await;
    let delete = h
        .operator(Method::DELETE, &format!("/admin/users/{inviter}"), None)
        .await;
    assert!(
        delete.status.is_success(),
        "{} {}",
        delete.status,
        delete.body
    );
    assert!(
        sakka_db::users::find_by_id(h.pool(), inviter)
            .await
            .unwrap()
            .is_none()
    );

    let reply = h
        .send(request(
            Method::POST,
            "/auth/register",
            LOCAL,
            None,
            Some(redeem("invited-by-deleted", &token)),
        ))
        .await;
    let role = h.account("invited-by-deleted").await.map(|user| user.role);
    eprintln!(
        "redeemed after inviter deletion: {} {}; new account role: {role:?}",
        reply.status, reply.body
    );
    assert_ne!(
        role.as_deref(),
        Some("admin"),
        "the new account is an admin"
    );
}

/// A space invitation redeemed after its inviter lost the space-admin grant.
#[tokio::test]
#[ignore = "a space invitation still grants its role after the inviter lost space-admin"]
async fn space_invitation_grants_no_space_role_after_inviter_loses_space_admin() {
    let h = Harness::new().await;
    crate::api::rbac_http_test::seed_space(h.pool(), &h.state.project_dir, "club", "public").await;
    let inviter = h.user("space-inviter", Role::User).await;
    let inviter_session = session_for(h.pool(), inviter).await;
    // The default role ceiling refuses a space-admin grant over HTTP, so the
    // grant is setup.
    sakka_db::permissions::set(h.pool(), inviter, "club", "space-admin")
        .await
        .unwrap();
    let created = h
        .send(request(
            Method::POST,
            "/spaces/club/invitations",
            LOCAL,
            Some(&inviter_session),
            Some(serde_json::json!({"role": "author"})),
        ))
        .await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.body);
    let token = created.json()["token"].as_str().unwrap().to_owned();
    let revoke = h
        .operator(
            Method::DELETE,
            &format!("/admin/spaces/club/permissions/{inviter}"),
            None,
        )
        .await;
    assert!(
        revoke.status.is_success(),
        "{} {}",
        revoke.status,
        revoke.body
    );
    assert!(
        sakka_db::permissions::get(h.pool(), inviter, "club")
            .await
            .unwrap()
            .is_none()
    );

    let reply = h
        .send(request(
            Method::POST,
            "/auth/register",
            WAN,
            None,
            Some(redeem("space-invitee", &token)),
        ))
        .await;
    let account = h.account("space-invitee").await;
    let space_role = match &account {
        Some(user) => sakka_db::permissions::get(h.pool(), user.id, "club")
            .await
            .unwrap()
            .map(|permission| permission.role),
        None => None,
    };
    eprintln!(
        "space invitation redeemed after inviter lost space-admin: {} {}; account: {}; space role: {space_role:?}",
        reply.status,
        reply.body,
        account.is_some()
    );
    assert_eq!(
        space_role, None,
        "the new account holds a role in the space"
    );
}
