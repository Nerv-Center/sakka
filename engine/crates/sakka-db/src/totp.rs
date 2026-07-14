use anyhow::Result;
use super::Pool;

/// Retrieve the base32-encoded TOTP secret for a user, if enrolled.
pub async fn get_secret(pool: &Pool, user_id: i64) -> Result<Option<String>> {
    let row: Option<(String,)> =
        sqlx::query_as(crate::sq("SELECT secret FROM user_totp WHERE user_id = $1"))
            .bind(user_id)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|(s,)| s))
}

/// Enrol or update the TOTP secret for a user (upsert).
pub async fn set_secret(pool: &Pool, user_id: i64, secret: &str) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(
        crate::sq("INSERT INTO user_totp (user_id, secret, created_at) VALUES ($1, $2, $3)
         ON CONFLICT(user_id) DO UPDATE SET secret = excluded.secret, created_at = excluded.created_at"),
    )
    .bind(user_id)
    .bind(secret)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// Remove the TOTP enrolment for a user. No-op if the user has no TOTP.
pub async fn delete(pool: &Pool, user_id: i64) -> Result<()> {
    sqlx::query(crate::sq("DELETE FROM user_totp WHERE user_id = $1"))
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Returns `true` if the user has a TOTP secret enrolled.
pub async fn has_totp(pool: &Pool, user_id: i64) -> Result<bool> {
    let row: (i64,) = sqlx::query_as(crate::sq("SELECT COUNT(*) FROM user_totp WHERE user_id = $1"))
        .bind(user_id)
        .fetch_one(pool)
        .await?;
    Ok(row.0 > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init_in_memory;

    async fn make_user(pool: &Pool) -> i64 {
        crate::users::create(pool, "totpuser", "$2b$hash", crate::users::Role::User)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn test_set_and_get_secret() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        set_secret(&pool, uid, "JBSWY3DPEHPK3PXP").await.unwrap();
        let s = get_secret(&pool, uid).await.unwrap();
        assert_eq!(s.as_deref(), Some("JBSWY3DPEHPK3PXP"));
    }

    #[tokio::test]
    async fn test_get_secret_missing() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        let s = get_secret(&pool, uid).await.unwrap();
        assert!(s.is_none());
    }

    #[tokio::test]
    async fn test_has_totp() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        assert!(!has_totp(&pool, uid).await.unwrap());
        set_secret(&pool, uid, "JBSWY3DPEHPK3PXP").await.unwrap();
        assert!(has_totp(&pool, uid).await.unwrap());
    }

    #[tokio::test]
    async fn test_delete_totp() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        set_secret(&pool, uid, "JBSWY3DPEHPK3PXP").await.unwrap();
        delete(&pool, uid).await.unwrap();
        assert!(!has_totp(&pool, uid).await.unwrap());
    }

    #[tokio::test]
    async fn test_upsert_secret() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        set_secret(&pool, uid, "SECRET1").await.unwrap();
        set_secret(&pool, uid, "SECRET2").await.unwrap();
        let s = get_secret(&pool, uid).await.unwrap();
        assert_eq!(s.as_deref(), Some("SECRET2"));
    }
}
