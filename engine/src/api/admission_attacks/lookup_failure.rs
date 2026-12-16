//! A credential whose lookup fails is refused with 503, not 401.
//!
//! The web app treats every 401 as "signed out" and sends the person to the
//! sign-in page. A database error while checking a credential says nothing
//! about the credential, so the request is refused as unavailable instead,
//! and the cause goes to the server log.

use super::*;
use sakka_db::users::Role;

fn assert_unavailable(reply: &Reply) {
    assert_eq!(
        reply.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        reply.body
    );
    assert_eq!(
        reply.json()["error"],
        "credential check unavailable",
        "{}",
        reply.body
    );
}

#[tokio::test]
async fn session_lookup_failure_is_not_answered_as_signed_out() {
    let h = Harness::new().await;
    let id = h.user("lookup-session", Role::User).await;
    let session = session_for(h.pool(), id).await;
    h.pool().close().await;

    let reply = h
        .send(request(
            Method::GET,
            "/auth/me",
            LOCAL,
            Some(&session),
            None,
        ))
        .await;

    assert_unavailable(&reply);
}

#[tokio::test]
async fn personal_token_lookup_failure_is_not_answered_as_signed_out() {
    let h = Harness::new().await;
    let id = h.user("lookup-token", Role::User).await;
    let session = session_for(h.pool(), id).await;
    let minted = h
        .send(request(
            Method::POST,
            "/auth/tokens",
            LOCAL,
            Some(&session),
            Some(serde_json::json!({"name": "automation"})),
        ))
        .await;
    assert_eq!(minted.status, StatusCode::OK, "{}", minted.body);
    let token = minted.json()["token"].as_str().unwrap().to_owned();
    // The session lookup still answers; only the token lookup fails.
    sqlx::query("ALTER TABLE api_tokens RENAME TO api_tokens_unavailable")
        .execute(h.pool())
        .await
        .unwrap();

    let reply = h
        .send(bearer_request(Method::GET, "/auth/me", LOCAL, &token))
        .await;

    assert_unavailable(&reply);
}

#[tokio::test]
async fn instance_token_policy_failure_is_not_answered_as_signed_out() {
    let h = Harness::new().await;
    // The session and personal-token lookups find no row for the instance
    // token and never read the policy; the instance check does, and fails.
    sakka_db::settings::set(h.pool(), sakka_db::settings::MAC_CONFIG, "{")
        .await
        .unwrap();

    let reply = h
        .send(bearer_request(Method::GET, "/auth/me", LOCAL, GLOBAL_TOKEN))
        .await;

    assert_unavailable(&reply);
}

/// A source read checks again that the credential is still current, after
/// the request was authenticated. A database error there is not a sign-out
/// either.
#[tokio::test]
async fn source_recheck_failure_is_not_answered_as_signed_out() {
    let h = Harness::new().await;
    let id = h.user("lookup-source", Role::User).await;
    let session = session_for(h.pool(), id).await;
    let previous = crate::api::auth::AuthUser {
        id,
        username: "lookup-source".into(),
        role: "user".into(),
    };
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        header::COOKIE,
        format!("sakka_session={session}").parse().unwrap(),
    );
    h.pool().close().await;

    let error = crate::api::web_host::SakkaWebHost::new(h.state.clone())
        .source_principal(previous, &headers)
        .await
        .unwrap_err();

    assert_eq!(error.status(), StatusCode::SERVICE_UNAVAILABLE);
}
