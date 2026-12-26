//! The one statement that deletes an account row. Every delete path calls
//! [`delete_user_row`] inside its own transaction, so the account's unrevoked
//! submit keys are revoked in the same commit and a submit key never outlives
//! its owner. A source scan test refuses `DELETE FROM users` anywhere else.

use super::{is_last_admin, lock_admin_changes};
use crate::Pool;
use anyhow::Result;

/// A submit key revoked because its owner's account was deleted or disabled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevokedSubmitKey {
    pub id: i64,
    pub label: String,
}

/// Revoke `id`'s unrevoked submit keys and return them in id order.
pub(super) async fn revoke_submit_keys(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    id: i64,
) -> Result<Vec<RevokedSubmitKey>> {
    let mut revoked = sqlx::query_as::<_, (i64, String)>(crate::sq(
        "UPDATE baitai_api_keys SET revoked = TRUE
          WHERE owner_user_id = $1 AND role = 'submit' AND revoked = FALSE
         RETURNING id, label",
    ))
    .bind(id)
    .fetch_all(&mut **tx)
    .await?;
    revoked.sort_unstable();
    Ok(revoked
        .into_iter()
        .map(|(id, label)| RevokedSubmitKey { id, label })
        .collect())
}

/// Revoke `id`'s unrevoked submit keys and block its scheduled posts, then
/// delete the account row. Returns the revoked keys in id order. The caller
/// holds the publication queue.
pub(crate) async fn delete_user_row(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    id: i64,
) -> Result<Vec<RevokedSubmitKey>> {
    let revoked = revoke_submit_keys(tx, id).await?;
    crate::post_schedules::block_scheduled_in(tx, id, None).await?;
    sqlx::query(crate::sq("DELETE FROM users WHERE id = $1"))
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(revoked)
}

/// What [`delete_preserving_admin`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum PreservingDelete {
    /// The account is gone, with these submit keys revoked.
    Deleted(Vec<RevokedSubmitKey>),
    /// The target is the last administrator; nothing changed.
    LastAdmin,
}

/// Delete an account while preserving at least one administrator.
pub async fn delete_preserving_admin(pool: &Pool, id: i64) -> Result<PreservingDelete> {
    let mut tx = crate::content_references::begin_write(pool).await?;
    lock_admin_changes(&mut tx, sakka_content::dates::now_seconds()).await?;
    if is_last_admin(&mut tx, id).await? {
        tx.rollback().await?;
        return Ok(PreservingDelete::LastAdmin);
    }
    let revoked = delete_user_row(&mut tx, id).await?;
    tx.commit().await?;
    Ok(PreservingDelete::Deleted(revoked))
}

/// Delete an account with no admin check. Returns the revoked submit keys.
pub async fn delete(pool: &Pool, id: i64) -> Result<Vec<RevokedSubmitKey>> {
    let mut tx = crate::begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let revoked = delete_user_row(&mut tx, id).await?;
    tx.commit().await?;
    Ok(revoked)
}

#[cfg(test)]
mod tests;
