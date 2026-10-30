//! Passkey session admission at the credential and network policy boundary.

use super::*;

async fn fixture() -> (Pool, i64, String) {
    let pool = test_database().await;
    let user_id = crate::users::create(
        &pool,
        "passkey-admission-user",
        "observed-hash",
        crate::users::Role::User,
    )
    .await
    .unwrap();
    let credential_id = "aabbccdd".to_string();
    crate::passkeys::insert(&pool, user_id, "{}", "Synthetic key", &credential_id)
        .await
        .unwrap();
    (pool, user_id, credential_id)
}

#[tokio::test]
async fn committed_wan_deny_prevents_verified_passkey_session() {
    let (pool, user_id, credential_id) = fixture().await;
    crate::settings::set(
        &pool,
        crate::settings::MAC_CONFIG,
        r#"{"roles":{"user":{"wan":{"allowed":false}}}}"#,
    )
    .await
    .unwrap();
    let outcome = create_if_passkey_current(
        &pool,
        "denied-passkey-session",
        user_id,
        "observed-hash",
        "user",
        &credential_id,
        NetworkZone::Wan,
        3600,
    )
    .await
    .unwrap();
    assert_eq!(outcome, PasskeySessionOutcome::ZoneDenied);
    assert!(
        find_for_user(&pool, "denied-passkey-session")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn deleted_verified_passkey_cannot_create_session() {
    let (pool, user_id, credential_id) = fixture().await;
    let row_id = crate::passkeys::find_row_id_by_cred_id(&pool, user_id, &[0xaa, 0xbb, 0xcc, 0xdd])
        .await
        .unwrap()
        .unwrap();
    assert!(
        crate::passkeys::delete(&pool, row_id, user_id)
            .await
            .unwrap()
    );
    let outcome = create_if_passkey_current(
        &pool,
        "deleted-passkey-session",
        user_id,
        "observed-hash",
        "user",
        &credential_id,
        NetworkZone::Local,
        3600,
    )
    .await
    .unwrap();
    assert_eq!(outcome, PasskeySessionOutcome::PasskeyRemoved);
    assert!(
        find_for_user(&pool, "deleted-passkey-session")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn user_override_and_new_mfa_rule_are_checked_before_session() {
    let (pool, user_id, credential_id) = fixture().await;
    let mut policy = serde_json::json!({
        "roles": {"user": {"wan": {"allowed": false}}},
        "users": {}
    });
    policy["users"][user_id.to_string()] =
        serde_json::json!({"wan": {"allowed": true, "mfa": "required"}});
    crate::settings::set(&pool, crate::settings::MAC_CONFIG, &policy.to_string())
        .await
        .unwrap();
    assert_eq!(
        create_if_passkey_current(
            &pool,
            "mfa-passkey-session",
            user_id,
            "observed-hash",
            "user",
            &credential_id,
            NetworkZone::Wan,
            3600,
        )
        .await
        .unwrap(),
        PasskeySessionOutcome::MfaRequired,
    );
    assert!(
        find_for_user(&pool, "mfa-passkey-session")
            .await
            .unwrap()
            .is_none()
    );
    policy["users"][user_id.to_string()]["wan"]["mfa"] = serde_json::json!("optional");
    crate::settings::set(&pool, crate::settings::MAC_CONFIG, &policy.to_string())
        .await
        .unwrap();
    assert_eq!(
        create_if_passkey_current(
            &pool,
            "allowed-passkey-session",
            user_id,
            "observed-hash",
            "user",
            &credential_id,
            NetworkZone::Wan,
            3600,
        )
        .await
        .unwrap(),
        PasskeySessionOutcome::Created,
    );
    assert!(
        find_for_user(&pool, "allowed-passkey-session")
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn changed_account_and_foreign_key_are_rejected() {
    let (pool, user_id, credential_id) = fixture().await;
    assert_eq!(
        create_if_passkey_current(
            &pool,
            "changed-passkey-session",
            user_id,
            "old-hash",
            "user",
            &credential_id,
            NetworkZone::Local,
            3600,
        )
        .await
        .unwrap(),
        PasskeySessionOutcome::CredentialsChanged,
    );
    let other_id = crate::users::create(
        &pool,
        "other-passkey-user",
        "observed-hash",
        crate::users::Role::User,
    )
    .await
    .unwrap();
    assert_eq!(
        create_if_passkey_current(
            &pool,
            "foreign-passkey-session",
            other_id,
            "observed-hash",
            "user",
            &credential_id,
            NetworkZone::Local,
            3600,
        )
        .await
        .unwrap(),
        PasskeySessionOutcome::PasskeyRemoved,
    );
    assert!(
        find_for_user(&pool, "changed-passkey-session")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        find_for_user(&pool, "foreign-passkey-session")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn unreadable_policy_and_missing_lock_row_fail_closed() {
    let (pool, user_id, credential_id) = fixture().await;
    crate::settings::set(&pool, crate::settings::MAC_CONFIG, "{")
        .await
        .unwrap();
    assert!(
        create_if_passkey_current(
            &pool,
            "malformed-passkey-session",
            user_id,
            "observed-hash",
            "user",
            &credential_id,
            NetworkZone::Wan,
            3600,
        )
        .await
        .is_err()
    );
    crate::settings::delete(&pool, crate::settings::MAC_CONFIG)
        .await
        .unwrap();
    crate::settings::delete(&pool, crate::settings::REGISTRATION_OPEN)
        .await
        .unwrap();
    assert!(
        create_if_passkey_current(
            &pool,
            "missing-row-passkey-session",
            user_id,
            "observed-hash",
            "user",
            &credential_id,
            NetworkZone::Local,
            3600,
        )
        .await
        .is_err()
    );
    for token in ["malformed-passkey-session", "missing-row-passkey-session"] {
        assert!(find_for_user(&pool, token).await.unwrap().is_none());
    }
}
