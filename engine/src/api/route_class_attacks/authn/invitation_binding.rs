//! Invitations bound to a sign-in provider identity (`oauth`) or an eID
//! (`euid`). Registration cannot check either identity, so anyone holding
//! the link could redeem one.
//!
//! Asserts that neither create route makes such an invitation, and that one
//! already stored registers no account, opens no invitation page and stays
//! unused. An unbound invitation and one bound to an email address keep
//! working, so the refusals come from the binding.

use axum::http::{Method, StatusCode};
use serde_json::json;

use super::SPACE;
use crate::api::admission_attacks::{Harness, PASSWORD, Reply, WAN, request};
use crate::api::auth::sha256_hex;

/// The identity types no invitation may be bound to, with a value each.
const UNCHECKED: [(&str, &str); 2] = [("oauth", "test:alice-sub"), ("euid", "synthetic-eid-0001")];

/// Store an invitation bound to `identity`, as one created before the server
/// refused them. Returns its raw token.
async fn stored_invitation(h: &Harness, identity_type: &str, identity_value: &str) -> String {
    let token = format!("stored-{identity_type}-invitation-token");
    sakka_db::invitations::create(
        h.pool(),
        &sakka_db::invitations::CreateParams {
            token_hash: &sha256_hex(&token),
            email: None,
            role: "user",
            invited_by: Some(h.operator_id),
            issuer: sakka_db::invitations::Issuer::User,
            ttl_secs: 72 * 3600,
            identity_type: Some(identity_type),
            identity_value: Some(identity_value),
            scope_type: "site",
            scope_value: None,
            max_uses: 1,
            theme: None,
            message: None,
        },
    )
    .await
    .unwrap();
    token
}

/// Create an invitation through the API and return its raw token.
async fn created_invitation(h: &Harness, body: serde_json::Value) -> String {
    let reply = h
        .operator(Method::POST, "/admin/invitations", Some(body))
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    reply.json()["token"].as_str().unwrap().to_owned()
}

async fn stored_invitations(h: &Harness) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM invitations")
        .fetch_one(h.pool())
        .await
        .unwrap()
}

async fn use_count(h: &Harness, token: &str) -> i64 {
    sakka_db::invitations::find_by_token_hash(h.pool(), &sha256_hex(token))
        .await
        .unwrap()
        .expect("the invitation is stored")
        .use_count
}

async fn register(h: &Harness, username: &str, email: Option<&str>, token: &str) -> Reply {
    h.send(request(
        Method::POST,
        "/auth/register",
        WAN,
        None,
        Some(json!({
            "username": username,
            "password": PASSWORD,
            "email": email,
            "invitation_token": token,
        })),
    ))
    .await
}

#[tokio::test]
async fn no_route_creates_an_invitation_bound_to_an_identity_registration_cannot_check() {
    let h = Harness::new().await;
    crate::api::rbac_http_test::seed_space(h.pool(), &h.state.project_dir, SPACE, "public").await;

    let mut wrong = Vec::new();
    for (uri, role) in [
        ("/admin/invitations".to_owned(), "user"),
        (format!("/spaces/{SPACE}/invitations"), "author"),
    ] {
        for (identity_type, identity_value) in UNCHECKED {
            let reply = h
                .operator(
                    Method::POST,
                    &uri,
                    Some(json!({
                        "role": role,
                        "identity_type": identity_type,
                        "identity_value": identity_value,
                    })),
                )
                .await;
            if reply.status != StatusCode::BAD_REQUEST {
                wrong.push(format!(
                    "POST {uri} with {identity_type}: {} {}",
                    reply.status, reply.body
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!(stored_invitations(&h).await, 0);
}

#[tokio::test]
async fn a_stored_invitation_bound_to_an_unchecked_identity_no_longer_works() {
    let h = Harness::new().await;
    for (identity_type, identity_value) in UNCHECKED {
        let token = stored_invitation(&h, identity_type, identity_value).await;

        let page = h
            .send(request(
                Method::GET,
                &format!("/invite/{token}"),
                WAN,
                None,
                None,
            ))
            .await;
        assert_eq!(
            page.status,
            StatusCode::NOT_FOUND,
            "the page of an invitation bound to {identity_type}: {}",
            page.body
        );

        let reply = register(&h, "mallory", None, &token).await;
        assert_eq!(
            reply.status,
            StatusCode::FORBIDDEN,
            "password registration with an invitation bound to {identity_type}: {}",
            reply.body
        );
        assert!(
            h.account("mallory").await.is_none(),
            "an account was created from an invitation bound to {identity_type}"
        );
        assert_eq!(
            use_count(&h, &token).await,
            0,
            "the invitation bound to {identity_type} was spent"
        );
    }
}

#[tokio::test]
async fn unbound_and_email_invitations_still_register() {
    let h = Harness::new().await;

    let link = created_invitation(&h, json!({"role": "user"})).await;
    let reply = register(&h, "link-invitee", None, &link).await;
    assert!(
        reply.status.is_success(),
        "an unbound invitation did not register: {} {}",
        reply.status,
        reply.body
    );
    assert!(h.account("link-invitee").await.is_some());

    let address = "invitee@example.test";
    let email = created_invitation(
        &h,
        json!({
            "role": "user",
            "identity_type": "email",
            "identity_value": address,
            "email": address,
        }),
    )
    .await;
    let reply = register(&h, "email-invitee", Some(address), &email).await;
    assert!(
        reply.status.is_success(),
        "an email invitation did not register: {} {}",
        reply.status,
        reply.body
    );
    assert!(h.account("email-invitee").await.is_some());
}
