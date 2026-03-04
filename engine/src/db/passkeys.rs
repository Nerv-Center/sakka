use anyhow::Result;
use sqlx::SqlitePool;
use webauthn_rs::prelude::{DiscoverableKey, Passkey};

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PasskeyRow {
    pub id:              i64,
    pub user_id:         i64,
    pub credential_json: String,
    pub name:            String,
    pub created_at:      i64,
    pub last_used_at:    Option<i64>,
}

/// List all passkey rows for a user (for display in the profile UI).
pub async fn list_for_user(pool: &SqlitePool, user_id: i64) -> Result<Vec<PasskeyRow>> {
    Ok(sqlx::query_as::<_, PasskeyRow>(
        "SELECT id, user_id, credential_json, name, created_at, last_used_at
           FROM passkeys WHERE user_id = ? ORDER BY created_at ASC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?)
}

/// Insert a newly registered passkey.  Returns the new row id.
pub async fn insert(
    pool:            &SqlitePool,
    user_id:         i64,
    credential_json: &str,
    name:            &str,
) -> Result<i64> {
    let now = chrono::Utc::now().timestamp();
    let id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO passkeys (user_id, credential_json, name, created_at)
         VALUES (?, ?, ?, ?) RETURNING id",
    )
    .bind(user_id)
    .bind(credential_json)
    .bind(name)
    .bind(now)
    .fetch_one(pool)
    .await?;
    Ok(id)
}

/// Delete a passkey row, enforcing that it belongs to `user_id`.
pub async fn delete(pool: &SqlitePool, id: i64, user_id: i64) -> Result<bool> {
    let rows = sqlx::query("DELETE FROM passkeys WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(user_id)
        .execute(pool)
        .await?
        .rows_affected();
    Ok(rows > 0)
}

/// Update `last_used_at` for a credential after a successful authentication.
pub async fn update_last_used(pool: &SqlitePool, id: i64) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query("UPDATE passkeys SET last_used_at = ? WHERE id = ?")
        .bind(now)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Load and deserialize all passkeys for a user as `Passkey` structs.
/// Rows that fail to deserialize are silently skipped (handles future
/// format changes gracefully).
pub async fn load_passkeys(pool: &SqlitePool, user_id: i64) -> Result<Vec<Passkey>> {
    let rows = list_for_user(pool, user_id).await?;
    let passkeys = rows
        .into_iter()
        .filter_map(|r| serde_json::from_str::<Passkey>(&r.credential_json).ok())
        .collect();
    Ok(passkeys)
}

/// Load all passkeys for a user as `DiscoverableKey` (needed for
/// `finish_discoverable_authentication`).
pub async fn load_discoverable(pool: &SqlitePool, user_id: i64) -> Result<Vec<DiscoverableKey>> {
    let passkeys = load_passkeys(pool, user_id).await?;
    Ok(passkeys.into_iter().map(DiscoverableKey::from).collect())
}

/// Find the DB row id matching the credential id bytes returned by
/// `AuthenticationResult::cred_id()` (used to update `last_used_at`).
pub async fn find_row_id_by_cred_id(
    pool:    &SqlitePool,
    user_id: i64,
    cred_id: &[u8],
) -> Result<Option<i64>> {
    let rows = list_for_user(pool, user_id).await?;
    for row in rows {
        if let Ok(pk) = serde_json::from_str::<Passkey>(&row.credential_json) {
            if pk.cred_id().as_ref() == cred_id {
                return Ok(Some(row.id));
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn pool() -> SqlitePool {
        crate::db::init_in_memory().await.unwrap()
    }

    async fn create_user(pool: &SqlitePool) -> i64 {
        let ph = bcrypt::hash("password123", 4).unwrap();
        crate::db::users::create(pool, "alice", &ph, crate::db::users::Role::Author)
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
        insert(&pool, uid, r#"{"fake":"json"}"#, "My Key").await.unwrap();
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
        let ph = bcrypt::hash("password123", 4).unwrap();
        let uid_b = crate::db::users::create(&pool, "bob", &ph, crate::db::users::Role::Author)
            .await
            .unwrap();

        let row_id = insert(&pool, uid_a, r#"{"fake":"json"}"#, "Alice Key").await.unwrap();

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
        let row_id = insert(&pool, uid, r#"{"fake":"json"}"#, "Key").await.unwrap();
        let before = list_for_user(&pool, uid).await.unwrap()[0].last_used_at;
        assert!(before.is_none());
        update_last_used(&pool, row_id).await.unwrap();
        let after = list_for_user(&pool, uid).await.unwrap()[0].last_used_at;
        assert!(after.is_some());
    }
}
