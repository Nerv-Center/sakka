use std::collections::HashMap;

use super::Pool;
use anyhow::Result;

/// Get a single preference value for a user.
pub async fn get(pool: &Pool, user_id: i64, key: &str) -> Result<Option<String>> {
    let row = sqlx::query_scalar::<_, String>(crate::sq(
        "SELECT value FROM user_preferences WHERE user_id = $1 AND key = $2",
    ))
    .bind(user_id)
    .bind(key)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// Get all preferences for a user as a key-value map.
pub async fn get_all(pool: &Pool, user_id: i64) -> Result<HashMap<String, String>> {
    let rows = sqlx::query_as::<_, (String, String)>(crate::sq(
        "SELECT key, value FROM user_preferences WHERE user_id = $1",
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Insert a preference or replace its value.
const UPSERT: &str = "INSERT INTO user_preferences (user_id, key, value) VALUES ($1, $2, $3)
     ON CONFLICT (user_id, key) DO UPDATE SET value = excluded.value";

/// Set a single preference value for a user (upsert), for tests. Requests
/// set preferences through [`set_batch`], under their credential write.
#[cfg(any(test, feature = "test-support"))]
pub async fn set(pool: &Pool, user_id: i64, key: &str, value: &str) -> Result<()> {
    sqlx::query(crate::sq(UPSERT))
        .bind(user_id)
        .bind(key)
        .bind(value)
        .execute(pool)
        .await?;
    Ok(())
}

/// Set the acting user's preferences (upsert each) under its credential
/// write. The caller commits `write`.
pub async fn set_batch(
    write: &mut crate::authorized::Authorized,
    prefs: &HashMap<String, String>,
) -> Result<()> {
    let Some(user_id) = write.user_id() else {
        anyhow::bail!("preferences belong to a user account");
    };
    for (key, value) in prefs {
        sqlx::query(crate::sq(UPSERT))
            .bind(user_id)
            .bind(key)
            .bind(value)
            .execute(&mut ***write.tx())
            .await?;
    }
    Ok(())
}

/// Delete a single preference.
pub async fn delete(pool: &Pool, user_id: i64, key: &str) -> Result<()> {
    sqlx::query(crate::sq(
        "DELETE FROM user_preferences WHERE user_id = $1 AND key = $2",
    ))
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
        let pool = crate::test_support::pool().await;

        // Create a test user
        crate::users::create(&pool, "testuser", "hash123", crate::users::Role::Admin)
            .await
            .unwrap();
        let user = crate::users::find_by_username(&pool, "testuser")
            .await
            .unwrap()
            .unwrap();

        // Initially empty
        let all = get_all(&pool, user.id).await.unwrap();
        assert!(all.is_empty());

        // Set a preference
        set(&pool, user.id, "sidebar-mode", "floating")
            .await
            .unwrap();
        assert_eq!(
            get(&pool, user.id, "sidebar-mode").await.unwrap(),
            Some("floating".into())
        );

        // Upsert
        set(&pool, user.id, "sidebar-mode", "inline").await.unwrap();
        assert_eq!(
            get(&pool, user.id, "sidebar-mode").await.unwrap(),
            Some("inline".into())
        );

        // Multiple
        let mut batch = HashMap::new();
        batch.insert("font-size".into(), "16".into());
        batch.insert("word-wrap".into(), "1".into());
        let hash = sakka_auth::sha256_hex("testuser");
        crate::api_tokens::create(&pool, user.id, "prefs", &hash, "user", None)
            .await
            .unwrap();
        let crate::authorized::Begin::Granted(mut write) = crate::authorized::begin(
            &pool,
            crate::grant_authority::GrantActor::Personal {
                user_id: user.id,
                presenting_hash: &hash,
            },
            crate::authorized::Scope::Credential,
        )
        .await
        .unwrap() else {
            panic!("the user's own token opens a credential write");
        };
        set_batch(&mut write, &batch).await.unwrap();
        write.commit().await.unwrap();

        let all = get_all(&pool, user.id).await.unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all["font-size"], "16");
        assert_eq!(all["word-wrap"], "1");

        // Delete
        delete(&pool, user.id, "word-wrap").await.unwrap();
        assert_eq!(get(&pool, user.id, "word-wrap").await.unwrap(), None);
    }
}
