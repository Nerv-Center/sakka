//! Current presenting credentials at passkey enrollment commit.

use super::*;

async fn fixture(name: &str) -> (Pool, i64) {
    let pool = crate::test_support::pool().await;
    let user_id = crate::users::create(&pool, name, "old-hash", crate::users::Role::User)
        .await
        .unwrap();
    (pool, user_id)
}

async fn attempt(pool: &Pool, user_id: i64, hash: &str, credential_id: &str) -> Option<i64> {
    insert_if_credential_active(pool, user_id, hash, "{}", "Synthetic key", credential_id)
        .await
        .unwrap()
}

#[tokio::test]
async fn current_session_inserts_key_but_password_revocation_blocks_late_key() {
    let (pool, user_id) = fixture("passkey-session-enrollment").await;
    let token = "synthetic-passkey-session";
    crate::sessions::create(&pool, token, user_id, 3600)
        .await
        .unwrap();
    let presenting_hash = sakka_auth::sha256_hex(token);
    assert!(
        attempt(&pool, user_id, &presenting_hash, "aabb01")
            .await
            .is_some()
    );
    crate::users::update_password_by_id(&pool, user_id, "new-hash")
        .await
        .unwrap();
    assert!(
        attempt(&pool, user_id, &presenting_hash, "aabb02")
            .await
            .is_none()
    );
    assert_eq!(list_for_user(&pool, user_id).await.unwrap().len(), 1);
}

#[tokio::test]
async fn current_personal_token_inserts_key_but_revoked_token_cannot() {
    let (pool, user_id) = fixture("passkey-token-enrollment").await;
    let presenting_hash = sakka_auth::sha256_hex("synthetic-personal-token");
    crate::api_tokens::create(
        &pool,
        user_id,
        "Personal token",
        &presenting_hash,
        "user",
        None,
    )
    .await
    .unwrap();
    assert!(
        attempt(&pool, user_id, &presenting_hash, "ccdd01")
            .await
            .is_some()
    );
    crate::users::update_password_by_id(&pool, user_id, "new-hash")
        .await
        .unwrap();
    assert!(
        attempt(&pool, user_id, &presenting_hash, "ccdd02")
            .await
            .is_none()
    );
    assert_eq!(list_for_user(&pool, user_id).await.unwrap().len(), 1);
}

#[tokio::test]
async fn machine_expired_and_unknown_credentials_cannot_enroll_keys() {
    let (pool, user_id) = fixture("passkey-machine-enrollment").await;
    let machine_hash = sakka_auth::sha256_hex("synthetic-machine-token");
    crate::api_tokens::create(&pool, user_id, "Machine", &machine_hash, "baitai", None)
        .await
        .unwrap();
    let expired_hash = sakka_auth::sha256_hex("synthetic-expired-token");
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
    for (hash, credential_id) in [
        (machine_hash.as_str(), "eeff01"),
        (expired_hash.as_str(), "eeff02"),
        ("synthetic-global-or-unknown-hash", "eeff03"),
    ] {
        assert!(attempt(&pool, user_id, hash, credential_id).await.is_none());
    }
    assert!(list_for_user(&pool, user_id).await.unwrap().is_empty());
}
