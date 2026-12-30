//! Stores hashed session tokens and checks their authoritative expiry times.
//! New sessions are created by [`crate::admission`].

use super::Pool;
use anyhow::Result;
use sakka_auth::sha256_hex;

#[cfg(any(test, feature = "test-support"))]
pub use crate::test_support::create_session as create;

/// Return the user_id for a valid, non-expired, user-bound session.
/// Returns None if the token is invalid, expired, or not tied to a user.
/// Requests authenticate sessions through [`crate::admission::access`];
/// this lookup is for tests.
#[cfg(any(test, feature = "test-support"))]
pub async fn find_for_user(pool: &Pool, token: &str) -> Result<Option<i64>> {
    Ok(find_active_for_user(pool, token)
        .await?
        .map(|session| session.user_id))
}

/// A valid user-bound session and its database expiration time.
#[cfg(any(test, feature = "test-support"))]
#[derive(Debug, PartialEq, Eq)]
pub struct ActiveSession {
    /// The authenticated user's ID.
    pub user_id: i64,
    /// Expiration as a Unix timestamp in seconds.
    pub expires_at: i64,
}

/// Return identity and expiry together so caches cannot extend session lifetime.
/// Requests authenticate sessions through [`crate::admission::access`].
#[cfg(any(test, feature = "test-support"))]
pub(crate) async fn find_active_for_user(
    pool: &Pool,
    token: &str,
) -> Result<Option<ActiveSession>> {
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

/// Delete a specific session by raw token, for tests. Requests sign out
/// through [`logout`], which writes the audit row in the same transaction.
#[cfg(any(test, feature = "test-support"))]
pub async fn delete(pool: &Pool, token: &str) -> Result<()> {
    let mut tx = crate::begin_write(pool).await?;
    delete_in(&mut tx, &sha256_hex(token)).await?;
    tx.commit().await?;
    Ok(())
}

/// Sign out: delete the session and, only when a row was removed, record
/// the logout audit row in the same transaction. False when no session had
/// this token, so nothing was written.
pub async fn logout(pool: &Pool, token: &str) -> Result<bool> {
    let mut tx = crate::begin_write(pool).await?;
    let Some(user) = delete_in(&mut tx, &sha256_hex(token)).await? else {
        return Ok(false);
    };
    crate::audit::log_in(
        &mut tx,
        user,
        crate::audit::actions::USER_LOGOUT,
        None,
        None,
        None,
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(true)
}

/// Delete the session with token hash `hash`, after locking its user's row
/// so the delete waits for a write admitted on it. `Some(user)` when a row
/// was removed.
async fn delete_in(tx: &mut crate::WriteTransaction, hash: &str) -> Result<Option<Option<i64>>> {
    let user: Option<Option<i64>> =
        sqlx::query_scalar(crate::sq("SELECT user_id FROM sessions WHERE token=$1"))
            .bind(hash)
            .fetch_optional(&mut ***tx)
            .await?;
    if let Some(Some(user)) = user {
        crate::grant_authority::lock_user(tx, user).await?;
    }
    let removed = sqlx::query(crate::sq("DELETE FROM sessions WHERE token = $1"))
        .bind(hash)
        .execute(&mut ***tx)
        .await?;
    Ok((removed.rows_affected() > 0).then_some(user.flatten()))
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

/// Remove the sessions that have expired. No lookup accepts them before that
/// either.
///
/// PostgreSQL leaves out the accounts that another transaction holds, until the
/// next run: it may rely on such a session, and waiting for one account while
/// holding others deadlocks with a transaction that needs two of them.
pub async fn delete_expired(pool: &Pool) -> Result<()> {
    #[cfg(feature = "postgres")]
    let sql = "WITH free AS (
           SELECT id FROM users
            WHERE id IN (SELECT user_id FROM sessions WHERE expires_at <= $1)
              FOR UPDATE SKIP LOCKED
         )
         DELETE FROM sessions WHERE expires_at <= $1
           AND (user_id IS NULL OR user_id IN (SELECT id FROM free))";
    #[cfg(feature = "sqlite")]
    let sql = "DELETE FROM sessions WHERE expires_at <= $1";
    let mut tx = crate::begin_write(pool).await?;
    sqlx::query(crate::sq(sql))
        .bind(sakka_content::dates::now_seconds())
        .execute(&mut **tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests;
