use super::Pool;
use anyhow::Result;
use webauthn_rs::prelude::{AuthenticationResult, DiscoverableKey, Passkey};

#[cfg(test)]
mod enrollment_tests;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PasskeyRow {
    pub id: i64,
    pub user_id: i64,
    pub credential_json: String,
    pub name: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

/// List all passkey rows for a user (for display in the profile UI).
pub async fn list_for_user(pool: &Pool, user_id: i64) -> Result<Vec<PasskeyRow>> {
    Ok(sqlx::query_as::<_, PasskeyRow>(crate::sq(
        "SELECT id, user_id, credential_json, name, created_at, last_used_at
           FROM passkeys WHERE user_id = $1 ORDER BY created_at ASC",
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await?)
}

/// Insert a newly registered passkey.  Returns the new row id.
///
/// `cred_id_hex` is the hex-encoded credential ID extracted from the
/// credential JSON — stored in its own indexed column for O(1) lookup.
pub async fn insert(
    pool: &Pool,
    user_id: i64,
    credential_json: &str,
    name: &str,
    cred_id_hex: &str,
) -> Result<i64> {
    let now = sakka_content::dates::now_seconds();
    let id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO passkeys (user_id, credential_json, name, created_at, cred_id)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    ))
    .bind(user_id)
    .bind(credential_json)
    .bind(name)
    .bind(now)
    .bind(cred_id_hex)
    .fetch_one(pool)
    .await?;
    Ok(id)
}

/// Insert a verified passkey only while the presenting personal credential is
/// active. The user-row lock serializes this write with password replacement
/// and its revocation of sessions and personal tokens.
pub async fn insert_if_credential_active(
    pool: &Pool,
    user_id: i64,
    presenting_hash: &str,
    credential_json: &str,
    name: &str,
    cred_id_hex: &str,
) -> Result<Option<i64>> {
    let mut tx = pool.begin().await?;
    if !crate::users::lock_active_credential(&mut tx, user_id, presenting_hash).await? {
        tx.rollback().await?;
        return Ok(None);
    }
    let now = sakka_content::dates::now_seconds();
    let id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO passkeys (user_id, credential_json, name, created_at, cred_id)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    ))
    .bind(user_id)
    .bind(credential_json)
    .bind(name)
    .bind(now)
    .bind(cred_id_hex)
    .fetch_one(&mut *tx)
    .await?;
    crate::audit::log_in(
        &mut tx,
        Some(user_id),
        crate::audit::actions::PASSKEY_ADD,
        Some("passkey"),
        Some(name),
        None,
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(Some(id))
}

/// Delete a passkey row, enforcing that it belongs to `user_id`.
pub async fn delete(pool: &Pool, id: i64, user_id: i64) -> Result<bool> {
    let rows = sqlx::query(crate::sq(
        "DELETE FROM passkeys WHERE id = $1 AND user_id = $2",
    ))
    .bind(id)
    .bind(user_id)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(rows > 0)
}

/// Delete an owned passkey only while the presenting personal credential is
/// active. The user lock orders this write with password replacement and its
/// session and token revocation. `None` means revoked; `Some(false)` means the
/// passkey was absent or owned by someone else.
pub async fn delete_if_credential_active(
    pool: &Pool,
    id: i64,
    user_id: i64,
    presenting_hash: &str,
) -> Result<Option<bool>> {
    let mut tx = pool.begin().await?;
    if !crate::users::lock_active_credential(&mut tx, user_id, presenting_hash).await? {
        tx.rollback().await?;
        return Ok(None);
    }
    let deleted = sqlx::query(crate::sq(
        "DELETE FROM passkeys WHERE id = $1 AND user_id = $2",
    ))
    .bind(id)
    .bind(user_id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;
    if deleted {
        crate::audit::log_in(
            &mut tx,
            Some(user_id),
            crate::audit::actions::PASSKEY_DELETE,
            Some("passkey"),
            Some(&id.to_string()),
            None,
            None,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Some(deleted))
}

/// Load and deserialize all passkeys for a user as `Passkey` structs.
/// Rows that fail to deserialize are silently skipped (handles future
/// format changes gracefully).
pub async fn load_passkeys(pool: &Pool, user_id: i64) -> Result<Vec<Passkey>> {
    let rows = list_for_user(pool, user_id).await?;
    let passkeys = rows
        .into_iter()
        .filter_map(|r| serde_json::from_str::<Passkey>(&r.credential_json).ok())
        .collect();
    Ok(passkeys)
}

/// Encode credential ID bytes as a hex string for DB storage/lookup.
pub fn cred_id_to_hex(cred_id: &[u8]) -> String {
    cred_id.iter().map(|b| format!("{b:02x}")).collect()
}

/// Checks a sign-in with the passkey `cred_id` of `user_id`, and stores the
/// signature counter and time of use it reports.
///
/// `verify` gets the passkey as it is stored now and answers `None` when the
/// assertion does not match it. The row stays locked from that read until the
/// new counter is stored, so of two sign-ins that report one counter only the
/// first passes.
///
/// `false` when the account has no such passkey or `verify` refused it.
/// Nothing is stored then.
pub async fn sign_in(
    pool: &Pool,
    user_id: i64,
    cred_id: &[u8],
    verify: impl FnOnce(&DiscoverableKey) -> Option<AuthenticationResult>,
) -> Result<bool> {
    let cred_id = cred_id_to_hex(cred_id);
    let mut tx = crate::begin_write(pool).await?;
    // The update takes the row lock on PostgreSQL.
    let stored: Option<String> = sqlx::query_scalar(crate::sq(
        "UPDATE passkeys SET last_used_at = $1 WHERE cred_id = $2 AND user_id = $3
         RETURNING credential_json",
    ))
    .bind(sakka_content::dates::now_seconds())
    .bind(&cred_id)
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(mut passkey) = stored.and_then(|json| serde_json::from_str::<Passkey>(&json).ok())
    else {
        return Ok(false);
    };
    let Some(result) = verify(&DiscoverableKey::from(passkey.clone())) else {
        return Ok(false);
    };
    if passkey.update_credential(&result) == Some(true) {
        sqlx::query(crate::sq(
            "UPDATE passkeys SET credential_json = $1 WHERE cred_id = $2 AND user_id = $3",
        ))
        .bind(serde_json::to_string(&passkey)?)
        .bind(&cred_id)
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn pool() -> Pool {
        crate::test_support::pool().await
    }

    /// Opaque password-hash placeholder. These tests exercise passkey CRUD,
    /// not password verification, so the stored value is never checked.
    const TEST_PW_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$dGVzdHNhbHQ$dGVzdGhhc2g";

    async fn create_user(pool: &Pool) -> i64 {
        crate::users::create(pool, "alice", TEST_PW_HASH, crate::users::Role::User)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn test_passkey_list_empty_for_new_user() {
        let pool = pool().await;
        let uid = create_user(&pool).await;
        let rows = list_for_user(&pool, uid).await.unwrap();
        assert!(rows.is_empty());
    }

    #[tokio::test]
    async fn test_passkey_insert_and_list() {
        let pool = pool().await;
        let uid = create_user(&pool).await;
        insert(&pool, uid, r#"{"fake":"json"}"#, "My Key", "aabb01")
            .await
            .unwrap();
        let rows = list_for_user(&pool, uid).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "My Key");
        assert_eq!(rows[0].user_id, uid);
    }

    #[tokio::test]
    async fn test_passkey_delete_ownership() {
        let pool = pool().await;
        let uid_a = create_user(&pool).await;
        // Create a second user
        let uid_b = crate::users::create(&pool, "bob", TEST_PW_HASH, crate::users::Role::User)
            .await
            .unwrap();

        let row_id = insert(&pool, uid_a, r#"{"fake":"json"}"#, "Alice Key", "cc01")
            .await
            .unwrap();

        // Bob cannot delete Alice's passkey
        let deleted = delete(&pool, row_id, uid_b).await.unwrap();
        assert!(!deleted, "Bob should not be able to delete Alice's passkey");

        // Alice can delete her own
        let deleted = delete(&pool, row_id, uid_a).await.unwrap();
        assert!(deleted);
    }

    /// A stored passkey with the credential id `aabbcc`.
    const PASSKEY: &str = r#"{"cred":{"cred_id":"qrvM","cred":{"type_":"ES256","key":{"EC_EC2":{"curve":"SECP256R1","x":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA","y":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}}},"counter":0,"transports":null,"user_verified":true,"backup_eligible":false,"backup_state":false,"registration_policy":"required","extensions":{},"attestation":{"data":"None","metadata":"None"},"attestation_format":"none"}}"#;

    /// The result of an assertion by [`PASSKEY`] that reports `counter`.
    fn assertion(counter: u32) -> AuthenticationResult {
        serde_json::from_value(serde_json::json!({
            "cred_id": "qrvM",
            "needs_update": true,
            "user_verified": true,
            "backup_state": false,
            "backup_eligible": false,
            "counter": counter,
            "extensions": {},
        }))
        .unwrap()
    }

    fn stored_counter(row: &PasskeyRow) -> u64 {
        let json: serde_json::Value = serde_json::from_str(&row.credential_json).unwrap();
        json["cred"]["counter"].as_u64().unwrap()
    }

    #[tokio::test]
    async fn a_sign_in_stores_the_counter_and_the_time_of_use() {
        let pool = pool().await;
        let uid = create_user(&pool).await;
        insert(&pool, uid, PASSKEY, "Key", "aabbcc").await.unwrap();

        let verified = sign_in(&pool, uid, &[0xaa, 0xbb, 0xcc], |_| Some(assertion(7)))
            .await
            .unwrap();

        assert!(verified);
        let row = list_for_user(&pool, uid).await.unwrap().remove(0);
        assert_eq!(stored_counter(&row), 7);
        assert!(row.last_used_at.is_some());
    }

    #[tokio::test]
    async fn a_refused_sign_in_stores_nothing() {
        let pool = pool().await;
        let uid = create_user(&pool).await;
        let other = crate::users::create(&pool, "bob", TEST_PW_HASH, crate::users::Role::User)
            .await
            .unwrap();
        insert(&pool, uid, PASSKEY, "Key", "aabbcc").await.unwrap();

        // The assertion does not match, the passkey is someone else's, or no
        // passkey has the id.
        assert!(
            !sign_in(&pool, uid, &[0xaa, 0xbb, 0xcc], |_| None)
                .await
                .unwrap()
        );
        assert!(
            !sign_in(&pool, other, &[0xaa, 0xbb, 0xcc], |_| Some(assertion(7)))
                .await
                .unwrap()
        );
        assert!(
            !sign_in(&pool, uid, &[0xff], |_| Some(assertion(7)))
                .await
                .unwrap()
        );

        let row = list_for_user(&pool, uid).await.unwrap().remove(0);
        assert_eq!(stored_counter(&row), 0);
        assert!(row.last_used_at.is_none());
    }

    /// Duplicate cred_id (same passkey registered twice) must be rejected
    /// by the UNIQUE index on cred_id.
    #[tokio::test]
    async fn test_duplicate_cred_id_rejected() {
        let pool = pool().await;
        let uid = create_user(&pool).await;
        insert(&pool, uid, r#"{"fake":"json1"}"#, "Key1", "dupe01")
            .await
            .unwrap();
        let result = insert(&pool, uid, r#"{"fake":"json2"}"#, "Key2", "dupe01").await;
        assert!(
            result.is_err(),
            "duplicate cred_id must be rejected by UNIQUE index"
        );
    }
}
