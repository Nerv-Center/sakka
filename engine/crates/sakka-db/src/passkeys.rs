use super::Pool;
use anyhow::Result;
use webauthn_rs::prelude::{DiscoverableKey, Passkey};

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

/// Update `last_used_at` for a credential after a successful authentication.
/// Enforces ownership: the passkey must belong to `user_id`.
pub async fn update_last_used(pool: &Pool, id: i64, user_id: i64) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    sqlx::query(crate::sq(
        "UPDATE passkeys SET last_used_at = $1 WHERE id = $2 AND user_id = $3",
    ))
    .bind(now)
    .bind(id)
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(())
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

/// Load all passkeys for a user as `DiscoverableKey` (needed for
/// `finish_discoverable_authentication`).
pub async fn load_discoverable(pool: &Pool, user_id: i64) -> Result<Vec<DiscoverableKey>> {
    let passkeys = load_passkeys(pool, user_id).await?;
    Ok(passkeys.into_iter().map(DiscoverableKey::from).collect())
}

/// Encode credential ID bytes as a hex string for DB storage/lookup.
pub fn cred_id_to_hex(cred_id: &[u8]) -> String {
    cred_id.iter().map(|b| format!("{b:02x}")).collect()
}

/// Find the DB row id matching the credential id bytes returned by
/// `AuthenticationResult::cred_id()` (used to update `last_used_at`).
///
/// Uses the indexed `cred_id` column for O(1) lookup instead of
/// deserializing every credential JSON blob.
pub async fn find_row_id_by_cred_id(
    pool: &Pool,
    user_id: i64,
    cred_id: &[u8],
) -> Result<Option<i64>> {
    let hex = cred_id_to_hex(cred_id);
    let row: Option<(i64,)> = sqlx::query_as(crate::sq(
        "SELECT id FROM passkeys WHERE cred_id = $1 AND user_id = $2",
    ))
    .bind(&hex)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(id,)| id))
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

    #[tokio::test]
    async fn test_passkey_update_last_used() {
        let pool = pool().await;
        let uid = create_user(&pool).await;
        let row_id = insert(&pool, uid, r#"{"fake":"json"}"#, "Key", "dd01")
            .await
            .unwrap();
        let before = list_for_user(&pool, uid).await.unwrap()[0].last_used_at;
        assert!(before.is_none());
        update_last_used(&pool, row_id, uid).await.unwrap();
        let after = list_for_user(&pool, uid).await.unwrap()[0].last_used_at;
        assert!(after.is_some());
    }

    /// update_last_used must enforce ownership — another user cannot update
    /// someone else's passkey timestamp.
    #[tokio::test]
    async fn test_update_last_used_ownership() {
        let pool = pool().await;
        let uid_a = create_user(&pool).await;
        let uid_b = crate::users::create(&pool, "bob", TEST_PW_HASH, crate::users::Role::User)
            .await
            .unwrap();

        let row_id = insert(&pool, uid_a, r#"{"fake":"json"}"#, "Key", "ee01")
            .await
            .unwrap();

        // Bob tries to update Alice's passkey — must be a no-op
        update_last_used(&pool, row_id, uid_b).await.unwrap();
        let row = list_for_user(&pool, uid_a).await.unwrap();
        assert!(
            row[0].last_used_at.is_none(),
            "Bob must not be able to update Alice's passkey"
        );

        // Alice updates her own — must succeed
        update_last_used(&pool, row_id, uid_a).await.unwrap();
        let row = list_for_user(&pool, uid_a).await.unwrap();
        assert!(row[0].last_used_at.is_some());
    }

    /// claim on an already-claimed invitation must return None (TOCTOU-safe).
    #[tokio::test]
    async fn test_cred_id_indexed_lookup() {
        let pool = pool().await;
        let uid = create_user(&pool).await;
        let cred_bytes: &[u8] = &[0xaa, 0xbb, 0xcc];
        let hex = cred_id_to_hex(cred_bytes);
        insert(&pool, uid, r#"{"fake":"json"}"#, "Key", &hex)
            .await
            .unwrap();

        // Lookup by hex should find the row
        let found = find_row_id_by_cred_id(&pool, uid, cred_bytes)
            .await
            .unwrap();
        assert!(found.is_some());

        // Different cred_id should not find anything
        let not_found = find_row_id_by_cred_id(&pool, uid, &[0xff]).await.unwrap();
        assert!(not_found.is_none());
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
