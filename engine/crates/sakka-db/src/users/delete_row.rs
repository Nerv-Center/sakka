//! Account deletion.

use super::{is_last_admin, lock_admin_changes};
use crate::Pool;
use anyhow::Result;

/// Delete an account while preserving at least one administrator. Returns
/// false when the target is the last administrator.
pub async fn delete_preserving_admin(pool: &Pool, id: i64) -> Result<bool> {
    let mut tx = pool.begin().await?;
    lock_admin_changes(&mut tx, sakka_content::dates::now_seconds()).await?;
    if is_last_admin(&mut tx, id).await? {
        tx.rollback().await?;
        return Ok(false);
    }
    sqlx::query(crate::sq("DELETE FROM users WHERE id = $1"))
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}

pub async fn delete(pool: &Pool, id: i64) -> Result<()> {
    sqlx::query(crate::sq("DELETE FROM users WHERE id = $1"))
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}
