use anyhow::Result;
use sqlx::SqlitePool;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct OidcIdentityRow {
    pub id:         i64,
    pub user_id:    i64,
    pub provider:   String,
    pub subject:    String,
    pub created_at: i64,
}

/// Find the local user_id for a given (provider, subject) pair.
/// Returns `None` if no account is linked.
pub async fn find_by_subject(
    pool:     &SqlitePool,
    provider: &str,
    subject:  &str,
) -> Result<Option<i64>> {
    let row: Option<(i64,)> = sqlx::query_as(
        "SELECT user_id FROM oidc_identities WHERE provider = ? AND subject = ?",
    )
    .bind(provider)
    .bind(subject)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(id,)| id))
}

/// Link an external (provider, subject) identity to an existing user.
pub async fn link(
    pool:     &SqlitePool,
    user_id:  i64,
    provider: &str,
    subject:  &str,
) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(
        "INSERT INTO oidc_identities (user_id, provider, subject, created_at) VALUES (?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(provider)
    .bind(subject)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// List all OIDC identities linked to a user.
pub async fn list_for_user(pool: &SqlitePool, user_id: i64) -> Result<Vec<OidcIdentityRow>> {
    let rows = sqlx::query_as::<_, OidcIdentityRow>(
        "SELECT * FROM oidc_identities WHERE user_id = ? ORDER BY created_at ASC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Unlink a provider from a user (remove the identity row).
pub async fn unlink(pool: &SqlitePool, user_id: i64, provider: &str) -> Result<bool> {
    let result = sqlx::query(
        "DELETE FROM oidc_identities WHERE user_id = ? AND provider = ?",
    )
    .bind(user_id)
    .bind(provider)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init_in_memory;

    async fn make_user(pool: &SqlitePool) -> i64 {
        crate::users::create(pool, "oidcuser", "$2b$hash", crate::users::Role::Author)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn test_link_and_find() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        link(&pool, uid, "github", "gh|12345").await.unwrap();
        let found = find_by_subject(&pool, "github", "gh|12345").await.unwrap();
        assert_eq!(found, Some(uid));
    }

    #[tokio::test]
    async fn test_find_missing_returns_none() {
        let pool = init_in_memory().await.unwrap();
        let found = find_by_subject(&pool, "github", "unknown").await.unwrap();
        assert!(found.is_none());
    }

    #[tokio::test]
    async fn test_list_for_user() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        link(&pool, uid, "github", "gh|1").await.unwrap();
        link(&pool, uid, "google", "goog|2").await.unwrap();
        let ids = list_for_user(&pool, uid).await.unwrap();
        assert_eq!(ids.len(), 2);
    }

    #[tokio::test]
    async fn test_unlink() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        link(&pool, uid, "github", "gh|1").await.unwrap();
        let removed = unlink(&pool, uid, "github").await.unwrap();
        assert!(removed);
        assert!(find_by_subject(&pool, "github", "gh|1").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_unique_constraint() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        link(&pool, uid, "github", "gh|1").await.unwrap();
        let dup = link(&pool, uid, "github", "gh|1").await;
        assert!(dup.is_err(), "duplicate (provider, subject) must be rejected");
    }
}
