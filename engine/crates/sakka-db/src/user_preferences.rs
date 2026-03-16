use std::collections::HashMap;

use anyhow::Result;
use sqlx::SqlitePool;

/// Get a single preference value for a user.
pub async fn get(pool: &SqlitePool, user_id: i64, key: &str) -> Result<Option<String>> {
    let row = sqlx::query_scalar::<_, String>(
        "SELECT value FROM user_preferences WHERE user_id = ? AND key = ?",
    )
    .bind(user_id)
    .bind(key)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// Get all preferences for a user as a key-value map.
pub async fn get_all(pool: &SqlitePool, user_id: i64) -> Result<HashMap<String, String>> {
    let rows = sqlx::query_as::<_, (String, String)>(
        "SELECT key, value FROM user_preferences WHERE user_id = ?",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Set a single preference value for a user (upsert).
pub async fn set(pool: &SqlitePool, user_id: i64, key: &str, value: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO user_preferences (user_id, key, value) VALUES (?, ?, ?)
         ON CONFLICT (user_id, key) DO UPDATE SET value = excluded.value",
    )
    .bind(user_id)
    .bind(key)
    .bind(value)
    .execute(pool)
    .await?;
    Ok(())
}

/// Set multiple preferences at once (upsert each).
pub async fn set_batch(
    pool: &SqlitePool,
    user_id: i64,
    prefs: &HashMap<String, String>,
) -> Result<()> {
    for (key, value) in prefs {
        set(pool, user_id, key, value).await?;
    }
    Ok(())
}

/// Delete a single preference.
pub async fn delete(pool: &SqlitePool, user_id: i64, key: &str) -> Result<()> {
    sqlx::query("DELETE FROM user_preferences WHERE user_id = ? AND key = ?")
        .bind(user_id)
        .bind(key)
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn crud_preferences() {
        let pool = crate::init_in_memory().await.unwrap();

        // Create a test user
        crate::users::create(&pool, "testuser", "hash123", crate::users::Role::Admin).await.unwrap();
        let user = crate::users::find_by_username(&pool, "testuser").await.unwrap().unwrap();

        // Initially empty
        let all = get_all(&pool, user.id).await.unwrap();
        assert!(all.is_empty());

        // Set a preference
        set(&pool, user.id, "sidebar-mode", "floating").await.unwrap();
        assert_eq!(get(&pool, user.id, "sidebar-mode").await.unwrap(), Some("floating".into()));

        // Upsert
        set(&pool, user.id, "sidebar-mode", "inline").await.unwrap();
        assert_eq!(get(&pool, user.id, "sidebar-mode").await.unwrap(), Some("inline".into()));

        // Multiple
        let mut batch = HashMap::new();
        batch.insert("font-size".into(), "16".into());
        batch.insert("word-wrap".into(), "1".into());
        set_batch(&pool, user.id, &batch).await.unwrap();

        let all = get_all(&pool, user.id).await.unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all["font-size"], "16");
        assert_eq!(all["word-wrap"], "1");

        // Delete
        delete(&pool, user.id, "word-wrap").await.unwrap();
        assert_eq!(get(&pool, user.id, "word-wrap").await.unwrap(), None);
    }
}
