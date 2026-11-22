//! Stores hashed session tokens and checks their authoritative expiry times.
//! New sessions are created by [`crate::admission`].

use super::Pool;
use anyhow::Result;
use sakka_auth::sha256_hex;

/// Create a session for `user_id` that expires in `ttl_secs` seconds.
/// Only the sha256 hash of `token` is stored — never the raw token.
pub async fn create(pool: &Pool, token: &str, user_id: i64, ttl_secs: i64) -> Result<()> {
    let hash = sha256_hex(token);
    let now = sakka_content::dates::now_seconds();
    let expires_at = now + ttl_secs;

    sqlx::query(crate::sq(
        "INSERT INTO sessions (token, created_at, expires_at, user_id) VALUES ($1, $2, $3, $4)",
    ))
    .bind(&hash)
    .bind(now)
    .bind(expires_at)
    .bind(user_id)
    .execute(pool)
    .await?;

    Ok(())
}

/// Return the user_id for a valid, non-expired, user-bound session.
/// Returns None if the token is invalid, expired, or not tied to a user.
pub async fn find_for_user(pool: &Pool, token: &str) -> Result<Option<i64>> {
    Ok(find_active_for_user(pool, token)
        .await?
        .map(|session| session.user_id))
}

/// A valid user-bound session and its database expiration time.
#[derive(Debug, PartialEq, Eq)]
pub struct ActiveSession {
    /// The authenticated user's ID.
    pub user_id: i64,
    /// Expiration as a Unix timestamp in seconds.
    pub expires_at: i64,
}

/// Return identity and expiry together so caches cannot extend session lifetime.
pub async fn find_active_for_user(pool: &Pool, token: &str) -> Result<Option<ActiveSession>> {
    let hash = sha256_hex(token);
    let now = sakka_content::dates::now_seconds();

    let row: Option<(i64, i64)> = sqlx::query_as(crate::sq(
        "SELECT user_id, expires_at FROM sessions
         WHERE token = $1 AND expires_at > $2 AND user_id IS NOT NULL",
    ))
    .bind(&hash)
    .bind(now)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|(user_id, expires_at)| ActiveSession {
        user_id,
        expires_at,
    }))
}

/// Delete a specific session by raw token (for logout).
pub async fn delete(pool: &Pool, token: &str) -> Result<()> {
    let hash = sha256_hex(token);
    let mut tx = crate::begin_write(pool).await?;
    let user: Option<i64> =
        sqlx::query_scalar(crate::sq("SELECT user_id FROM sessions WHERE token=$1"))
            .bind(&hash)
            .fetch_optional(&mut **tx)
            .await?;
    if let Some(user) = user {
        crate::grant_authority::lock_user(&mut tx, user).await?;
    }
    sqlx::query(crate::sq("DELETE FROM sessions WHERE token = $1"))
        .bind(&hash)
        .execute(&mut **tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Delete ALL sessions for a specific user (password change, account lockout).
pub async fn delete_for_user(pool: &Pool, user_id: i64) -> Result<()> {
    let mut tx = crate::begin_write(pool).await?;
    crate::grant_authority::lock_user(&mut tx, user_id).await?;
    sqlx::query(crate::sq("DELETE FROM sessions WHERE user_id = $1"))
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn delete_expired(pool: &Pool) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    let mut tx = crate::begin_write(pool).await?;
    // SQLite already owns the database writer. PostgreSQL must also wait for
    // admitted authority holders, in the same user-id order as other grants.
    #[cfg(feature = "postgres")]
    sqlx::query(
        "SELECT id FROM users WHERE id IN
        (SELECT user_id FROM sessions WHERE expires_at <= $1) ORDER BY id FOR UPDATE",
    )
    .bind(now)
    .execute(&mut **tx)
    .await?;
    sqlx::query(crate::sq("DELETE FROM sessions WHERE expires_at <= $1"))
        .bind(now)
        .execute(&mut **tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests;
