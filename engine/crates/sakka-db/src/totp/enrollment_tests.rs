//! TOTP enrollment requires the presenting personal credential at commit.

use super::*;

async fn fixture(username: &str) -> (Pool, i64) {
    let pool = crate::test_support::pool().await;
    let user_id = crate::users::create(&pool, username, "old-hash", crate::users::Role::User)
        .await
        .unwrap();
    (pool, user_id)
}

#[tokio::test]
async fn current_session_enrolls_but_revoked_session_cannot() {
    let (pool, user_id) = fixture("totp-session-enrollment").await;
    let raw = "synthetic-totp-session";
    crate::sessions::create(&pool, raw, user_id, 3600)
        .await
        .unwrap();
    let hash = sakka_auth::sha256_hex(raw);
    assert_eq!(
        enroll_secret_if_credential_active(&pool, user_id, &hash, "SYNTHETIC-SECRET-A")
            .await
            .unwrap(),
        TotpEnrollmentOutcome::Created
    );
    assert_eq!(
        enroll_secret_if_credential_active(&pool, user_id, &hash, "SYNTHETIC-SECRET-B")
            .await
            .unwrap(),
        TotpEnrollmentOutcome::AlreadyEnrolled
    );
    crate::users::update_password_by_id(&pool, user_id, "new-hash")
        .await
        .unwrap();
    assert_eq!(
        enroll_secret_if_credential_active(&pool, user_id, &hash, "SYNTHETIC-SECRET-C")
            .await
            .unwrap(),
        TotpEnrollmentOutcome::CredentialRevoked
    );
    assert_eq!(
        get_secret(&pool, user_id).await.unwrap().as_deref(),
        Some("SYNTHETIC-SECRET-A")
    );
}

#[tokio::test]
async fn current_personal_token_enrolls_but_revoked_token_cannot() {
    let (pool, user_id) = fixture("totp-token-enrollment").await;
    let hash = sakka_auth::sha256_hex("synthetic-totp-token");
    crate::api_tokens::create(&pool, user_id, "Personal", &hash, "user", None)
        .await
        .unwrap();
    assert_eq!(
        enroll_secret_if_credential_active(&pool, user_id, &hash, "SYNTHETIC-SECRET-D")
            .await
            .unwrap(),
        TotpEnrollmentOutcome::Created
    );
    crate::users::update_password_by_id(&pool, user_id, "new-hash")
        .await
        .unwrap();
    assert_eq!(
        enroll_secret_if_credential_active(&pool, user_id, &hash, "SYNTHETIC-SECRET-E")
            .await
            .unwrap(),
        TotpEnrollmentOutcome::CredentialRevoked
    );
    assert_eq!(
        get_secret(&pool, user_id).await.unwrap().as_deref(),
        Some("SYNTHETIC-SECRET-D")
    );
}

#[tokio::test]
async fn expired_machine_and_unknown_credentials_cannot_enroll() {
    let (pool, user_id) = fixture("totp-machine-enrollment").await;
    let machine_hash = sakka_auth::sha256_hex("synthetic-totp-machine");
    crate::api_tokens::create(&pool, user_id, "Machine", &machine_hash, "baitai", None)
        .await
        .unwrap();
    let expired_hash = sakka_auth::sha256_hex("synthetic-totp-expired");
    crate::api_tokens::create(
        &pool,
        user_id,
        "Expired",
        &expired_hash,
        "user",
        Some(sakka_content::dates::now_seconds() - 1),
    )
    .await
    .unwrap();
    for hash in [
        machine_hash.as_str(),
        expired_hash.as_str(),
        "synthetic-global-or-unknown-hash",
    ] {
        assert_eq!(
            enroll_secret_if_credential_active(&pool, user_id, hash, "SYNTHETIC-SECRET-F")
                .await
                .unwrap(),
            TotpEnrollmentOutcome::CredentialRevoked
        );
    }
    assert!(get_secret(&pool, user_id).await.unwrap().is_none());
}
