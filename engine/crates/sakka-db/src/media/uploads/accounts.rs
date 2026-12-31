//! The accounts that a claim's transaction locks before any other row, unless
//! it holds the publication queue, as the record of a move does.
//!
//! Deleting an account clears it from its files and from the claims on them,
//! the files first. It has locked the account by then. A claim's transaction
//! changes its own row first and the file's row after it, so on PostgreSQL the
//! two could wait for each other. They cannot when both start with the account.

use crate::WriteTransaction;
use anyhow::Result;

/// Lock `actor`, who makes the change, and the owners of the files that `token`
/// claims until `tx` ends. Returns `actor` while its account exists: a claim
/// can finish the work it authorized after the account was deleted, and what
/// it writes must not name the missing account.
///
/// The actor comes first, as in every other change to someone else's account,
/// and with the lock that a later check of its rights takes: the weaker lock
/// of an owner does not keep a deletion from starting, and asking for more
/// after that deadlocks with it.
///
/// On SQLite the transaction already has the database to itself.
pub(super) async fn lock(
    tx: &mut WriteTransaction,
    token: &str,
    actor: Option<i64>,
) -> Result<Option<i64>> {
    let actor = match actor {
        Some(id) if crate::grant_authority::lock_user(tx, id).await? => Some(id),
        _ => None,
    };
    #[cfg(feature = "postgres")]
    sqlx::query(
        "SELECT id FROM users WHERE id IN (
           SELECT uploaded_by FROM media_uploads WHERE token = $1
           UNION
           SELECT m.uploaded_by FROM media m JOIN media_uploads c ON c.filename = m.filename
            WHERE c.token = $1
         ) ORDER BY id FOR KEY SHARE",
    )
    .bind(token)
    .execute(&mut ***tx)
    .await?;
    #[cfg(feature = "sqlite")]
    let _ = token;
    Ok(actor)
}
