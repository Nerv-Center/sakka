//! Per-request access: the zone policy applied to existing credentials.

use super::*;
use crate::test_support::{create_api_token_with_factor, create_session_with_factor};
use crate::users::Role;

const DENY_USER_WAN: &str = r#"{"roles":{"user":{"wan":{"allowed":false}}},"users":{}}"#;
const MFA_USER_WAN: &str =
    r#"{"roles":{"user":{"wan":{"allowed":true,"mfa":"required"}}},"users":{}}"#;

async fn session(pool: &Pool, user_id: i64, factor: Option<SecondFactor>) -> String {
    let raw = sakka_auth::generate_token();
    create_session_with_factor(pool, &raw, user_id, 3600, factor)
        .await
        .unwrap();
    raw
}

async fn personal_token(pool: &Pool, user_id: i64, scope: &str) -> String {
    let raw = sakka_auth::generate_token();
    create_api_token_with_factor(
        pool,
        user_id,
        "laptop",
        &sakka_auth::sha256_hex(&raw),
        scope,
        None,
        None,
    )
    .await
    .unwrap();
    raw
}

#[track_caller]
fn granted(access: Result<Access>) -> Principal {
    match access.unwrap() {
        Access::Granted(principal) => principal,
        other => panic!("expected access, got {other:?}"),
    }
}

#[track_caller]
fn refused_access(access: Result<Access>) -> Refusal {
    match access.unwrap() {
        Access::Refused(refusal) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[tokio::test]
async fn admin_session_without_factor_works_only_on_localhost() {
    let pool = test_database().await;
    let id = user(&pool, "no-factor-admin", Role::Admin).await;
    let token = session(&pool, id, None).await;
    let principal = granted(access(&pool, from(LOCAL), Presented::Session(&token)).await);
    assert_eq!(principal.user_id, id);
    assert_eq!(principal.role, "admin");
    assert!(principal.expires_at.is_some());
    for ip in [LAN, WAN] {
        assert_eq!(
            refused_access(access(&pool, from(ip), Presented::Session(&token)).await),
            Refusal::MfaRequired,
            "{ip}"
        );
    }
}

#[tokio::test]
async fn admin_session_with_totp_works_outside_localhost() {
    let pool = test_database().await;
    let id = user(&pool, "totp-admin", Role::Admin).await;
    let token = session(&pool, id, Some(SecondFactor::Totp)).await;
    for ip in [LOCAL, LAN, WAN] {
        granted(access(&pool, from(ip), Presented::Session(&token)).await);
    }
}

#[tokio::test]
async fn setup_token_session_satisfies_the_admin_floor_only() {
    let pool = test_database().await;
    let id = user(&pool, "setup-admin", Role::Admin).await;
    let token = session(&pool, id, Some(SecondFactor::SetupToken)).await;
    granted(access(&pool, from(LAN), Presented::Session(&token)).await);

    let user_id = user(&pool, "setup-user", Role::User).await;
    let user_token = session(&pool, user_id, Some(SecondFactor::SetupToken)).await;
    set_policy(&pool, MFA_USER_WAN).await;
    assert_eq!(
        refused_access(access(&pool, from(WAN), Presented::Session(&user_token)).await),
        Refusal::MfaRequired
    );
}

#[tokio::test]
async fn user_session_follows_the_current_policy() {
    let pool = test_database().await;
    let id = user(&pool, "plain-user", Role::User).await;
    let token = session(&pool, id, None).await;
    granted(access(&pool, from(WAN), Presented::Session(&token)).await);

    set_policy(&pool, DENY_USER_WAN).await;
    assert_eq!(
        refused_access(access(&pool, from(WAN), Presented::Session(&token)).await),
        Refusal::ZoneDenied
    );
    granted(access(&pool, from(LAN), Presented::Session(&token)).await);

    set_policy(&pool, MFA_USER_WAN).await;
    assert_eq!(
        refused_access(access(&pool, from(WAN), Presented::Session(&token)).await),
        Refusal::MfaRequired
    );
}

#[tokio::test]
async fn unknown_and_expired_credentials_are_unknown() {
    let pool = test_database().await;
    let id = user(&pool, "expired-user", Role::User).await;
    let raw = sakka_auth::generate_token();
    create_session_with_factor(&pool, &raw, id, -10, None)
        .await
        .unwrap();
    assert_eq!(
        access(&pool, from(LOCAL), Presented::Session(&raw))
            .await
            .unwrap(),
        Access::Unknown
    );
    assert_eq!(
        access(&pool, from(LOCAL), Presented::Session("no-such-session"))
            .await
            .unwrap(),
        Access::Unknown
    );
}

#[tokio::test]
async fn personal_token_follows_the_admin_floor_and_ignores_machine_tokens() {
    let pool = test_database().await;
    let id = user(&pool, "token-admin", Role::Admin).await;
    let token = personal_token(&pool, id, "user").await;
    let principal = granted(access(&pool, from(LOCAL), Presented::PersonalToken(&token)).await);
    assert!(principal.token_id.is_some());
    assert_eq!(
        refused_access(access(&pool, from(WAN), Presented::PersonalToken(&token)).await),
        Refusal::MfaRequired
    );

    let machine = personal_token(&pool, id, "baitai").await;
    assert_eq!(
        access(&pool, from(LOCAL), Presented::PersonalToken(&machine))
            .await
            .unwrap(),
        Access::Unknown
    );
}

#[tokio::test]
async fn instance_token_is_an_admin_without_a_factor() {
    let pool = test_database().await;
    granted(access(&pool, from(LOCAL), Presented::Instance).await);
    for ip in [LAN, WAN] {
        assert_eq!(
            refused_access(access(&pool, from(ip), Presented::Instance).await),
            Refusal::MfaRequired,
            "{ip}"
        );
    }
    assert_eq!(
        Origin::local_process().zone(),
        sakka_auth::NetworkZone::Local
    );
}

#[tokio::test]
async fn bound_credential_takes_the_policy_of_the_credential_it_is_bound_to() {
    let pool = test_database().await;
    let id = user(&pool, "bound-admin", Role::Admin).await;
    let token = session(&pool, id, None).await;
    let hash = sakka_auth::sha256_hex(&token);
    let bound = Presented::BoundTo {
        user_id: id,
        credential_hash: &hash,
    };
    granted(access(&pool, from(LOCAL), bound).await);
    assert_eq!(
        refused_access(access(&pool, from(LAN), bound).await),
        Refusal::MfaRequired
    );
    let other = user(&pool, "other-user", Role::User).await;
    assert_eq!(
        access(
            &pool,
            from(LOCAL),
            Presented::BoundTo {
                user_id: other,
                credential_hash: &hash
            }
        )
        .await
        .unwrap(),
        Access::Unknown
    );
}

#[tokio::test]
async fn malformed_policy_fails_closed() {
    let pool = test_database().await;
    let id = user(&pool, "malformed-user", Role::User).await;
    let token = session(&pool, id, None).await;
    set_policy(&pool, "{not json").await;
    assert!(
        access(&pool, from(LOCAL), Presented::Session(&token))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn current_confirms_a_credential_without_the_zone_policy() {
    let pool = test_database().await;
    let id = user(&pool, "current-admin", Role::Admin).await;
    let token = session(&pool, id, None).await;
    let principal = current(&pool, Presented::Session(&token))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(principal.user_id, id);
    crate::sessions::delete(&pool, &token).await.unwrap();
    assert!(
        current(&pool, Presented::Session(&token))
            .await
            .unwrap()
            .is_none()
    );
}
