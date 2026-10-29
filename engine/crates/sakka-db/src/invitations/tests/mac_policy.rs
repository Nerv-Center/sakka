//! Network-policy admission for anonymous invitation redemption.

use super::*;
use sakka_auth::NetworkZone;

async fn invitation(pool: &Pool, token: &str, role: &str) {
    create(
        pool,
        &CreateParams {
            role,
            ..default_params(token)
        },
    )
    .await
    .unwrap();
}

async fn assert_unclaimed(pool: &Pool, token: &str, username: &str) {
    assert_eq!(find_valid(pool, token).await.unwrap().unwrap().use_count, 0);
    assert!(
        crate::users::find_by_username(pool, username)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn denied_zone_does_not_claim_invitation_or_create_account() {
    let pool = test_database().await;
    invitation(&pool, "denied-invite", "user").await;
    crate::settings::set(
        &pool,
        crate::settings::MAC_CONFIG,
        r#"{"roles":{"user":{"wan":{"allowed":false}}}}"#,
    )
    .await
    .unwrap();
    let result = claim_and_create_user(
        &pool,
        "denied-invite",
        "user",
        "denied-user",
        "hash",
        false,
        None,
        NetworkZone::Wan,
    )
    .await
    .unwrap();
    assert!(matches!(result, InvitationAdmission::ZoneDenied));
    assert_unclaimed(&pool, "denied-invite", "denied-user").await;
}

#[tokio::test]
async fn required_mfa_does_not_claim_invitation_or_create_account() {
    let pool = test_database().await;
    invitation(&pool, "mfa-invite", "user").await;
    crate::settings::set(
        &pool,
        crate::settings::MAC_CONFIG,
        r#"{"roles":{"user":{"wan":{"mfa":"required"}}}}"#,
    )
    .await
    .unwrap();
    let result = claim_and_create_user(
        &pool,
        "mfa-invite",
        "user",
        "mfa-user",
        "hash",
        false,
        None,
        NetworkZone::Wan,
    )
    .await
    .unwrap();
    assert!(matches!(result, InvitationAdmission::MfaRequired));
    assert_unclaimed(&pool, "mfa-invite", "mfa-user").await;
}

#[tokio::test]
async fn administrator_invitation_uses_nonlocal_mfa_floor() {
    let pool = test_database().await;
    invitation(&pool, "admin-floor-invite", "admin").await;
    let result = claim_and_create_user(
        &pool,
        "admin-floor-invite",
        "admin",
        "floor-admin",
        "hash",
        false,
        None,
        NetworkZone::Wan,
    )
    .await
    .unwrap();
    assert!(matches!(result, InvitationAdmission::MfaRequired));
    assert_unclaimed(&pool, "admin-floor-invite", "floor-admin").await;
}

#[tokio::test]
async fn malformed_policy_and_missing_lock_row_fail_closed() {
    let pool = test_database().await;
    invitation(&pool, "broken-policy-invite", "user").await;
    crate::settings::set(&pool, crate::settings::MAC_CONFIG, "{")
        .await
        .unwrap();
    assert!(
        claim_and_create_user(
            &pool,
            "broken-policy-invite",
            "user",
            "broken-policy-user",
            "hash",
            false,
            None,
            NetworkZone::Wan,
        )
        .await
        .is_err()
    );
    assert_unclaimed(&pool, "broken-policy-invite", "broken-policy-user").await;
    crate::settings::set(&pool, crate::settings::MAC_CONFIG, "{}")
        .await
        .unwrap();
    sqlx::query(crate::sq("DELETE FROM settings WHERE key=$1"))
        .bind(crate::settings::REGISTRATION_OPEN)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        claim_and_create_user(
            &pool,
            "broken-policy-invite",
            "user",
            "missing-lock-user",
            "hash",
            false,
            None,
            NetworkZone::Wan,
        )
        .await
        .is_err()
    );
    assert_unclaimed(&pool, "broken-policy-invite", "missing-lock-user").await;
}

#[tokio::test]
async fn allowed_local_invitation_creates_user_once() {
    let pool = test_database().await;
    invitation(&pool, "allowed-invite", "user").await;
    crate::settings::set(
        &pool,
        crate::settings::MAC_CONFIG,
        r#"{"roles":{"user":{"wan":{"allowed":false}}}}"#,
    )
    .await
    .unwrap();
    let result = claim_and_create_user(
        &pool,
        "allowed-invite",
        "user",
        "allowed-user",
        "hash",
        false,
        None,
        NetworkZone::Local,
    )
    .await
    .unwrap();
    assert!(matches!(result, InvitationAdmission::Created(_, _)));
    assert!(
        crate::users::find_by_username(&pool, "allowed-user")
            .await
            .unwrap()
            .is_some()
    );
}
