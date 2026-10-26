//! Explicit operator assignments for trusted instance code and identity control.
//!
//! Assignment alone is insufficient: every capability check also requires the
//! account's current admin role. These permissions confer no space membership.

use crate::Pool;
use anyhow::{Result, anyhow};

/// An explicitly assigned operator, including the account's current role.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct OperatorAccount {
    pub user_id: i64,
    pub username: String,
    pub role: String,
    pub assigned_at: i64,
}

/// Check stored assignment, including an account whose admin role was removed.
/// Used to protect operator identities from ordinary account administrators.
pub async fn assigned(pool: &Pool, user_id: i64) -> Result<bool> {
    Ok(sqlx::query_scalar(crate::sq(
        "SELECT EXISTS (SELECT 1 FROM operator_permissions WHERE user_id = $1)",
    ))
    .bind(user_id)
    .fetch_one(pool)
    .await?)
}

/// Check both explicit assignment and the account's current admin role.
pub async fn has(pool: &Pool, user_id: i64) -> Result<bool> {
    Ok(sqlx::query_scalar(crate::sq(
        "SELECT EXISTS (SELECT 1 FROM operator_permissions o
         JOIN users u ON u.id = o.user_id WHERE o.user_id = $1 AND u.role = 'admin')",
    ))
    .bind(user_id)
    .fetch_one(pool)
    .await?)
}

/// Assign an existing admin account without changing its account role.
/// Repeating an assignment preserves its original timestamp.
pub async fn grant(pool: &Pool, user_id: i64) -> Result<()> {
    let assigned: Option<i64> = sqlx::query_scalar(crate::sq(
        "INSERT INTO operator_permissions (user_id, assigned_at)
         SELECT $1, $2 FROM users WHERE id = $3 AND role = 'admin'
         ON CONFLICT(user_id) DO UPDATE SET user_id = excluded.user_id
         RETURNING user_id",
    ))
    .bind(user_id)
    .bind(chrono::Utc::now().timestamp())
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    assigned.ok_or_else(|| anyhow!("operator permission requires an existing admin account"))?;
    Ok(())
}

/// Remove an assignment, returning whether an assignment existed.
pub async fn revoke(pool: &Pool, user_id: i64) -> Result<bool> {
    Ok(sqlx::query(crate::sq(
        "DELETE FROM operator_permissions WHERE user_id = $1",
    ))
    .bind(user_id)
    .execute(pool)
    .await?
    .rows_affected()
        != 0)
}

/// List explicit assignments, retaining a demoted account for local review.
pub async fn list(pool: &Pool) -> Result<Vec<OperatorAccount>> {
    Ok(sqlx::query_as(crate::sq(
        "SELECT o.user_id, u.username, u.role, o.assigned_at
         FROM operator_permissions o JOIN users u ON u.id = o.user_id
         ORDER BY u.username, o.user_id",
    ))
    .fetch_all(pool)
    .await?)
}

#[cfg(test)]
mod tests;
