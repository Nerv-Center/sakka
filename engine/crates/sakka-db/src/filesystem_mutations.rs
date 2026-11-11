//! Commit receipts for journaled filesystem work. Settlement waits for the
//! business transaction; an absent row alone never proves it aborted.

use crate::{Db, Pool, sq};
use anyhow::{Result, ensure};

/// The settled business transaction outcome, independent of its acknowledgment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Committed,
    Aborted,
}

/// Proof that a business transaction recorded this operation's receipt.
pub struct Receipt {
    operation_id: String,
}

impl Receipt {
    /// The canonical UUID of the journal this receipt belongs to.
    pub fn operation_id(&self) -> &str {
        &self.operation_id
    }
}

/// Enlist filesystem work in its existing data/authority transaction.
pub async fn record(tx: &mut sqlx::Transaction<'_, Db>, id: &str) -> Result<Receipt> {
    validate_id(id)?;
    sqlx::query(sq(
        "INSERT INTO filesystem_mutation_outcomes (operation_id, outcome) VALUES ($1, 'committed')",
    ))
    .bind(id)
    .execute(&mut **tx)
    .await?;
    Ok(Receipt {
        operation_id: id.into(),
    })
}

/// Wait for an earlier insertion, then establish commit versus abort durably.
pub async fn settle(pool: &Pool, id: &str) -> Result<Outcome> {
    validate_id(id)?;
    let mut tx = crate::begin_write(pool).await?;
    // A plain absent-row read could race an uncommitted business transaction.
    // The unique-key insertion waits for that transaction to commit or abort.
    sqlx::query(sq(
        "INSERT INTO filesystem_mutation_outcomes (operation_id, outcome)
         VALUES ($1, 'aborted') ON CONFLICT (operation_id) DO NOTHING",
    ))
    .bind(id)
    .execute(&mut **tx)
    .await?;
    // Separate statement: PostgreSQL READ COMMITTED takes a fresh snapshot
    // after an INSERT that waited on a previously uncommitted unique key.
    let value: String = sqlx::query_scalar(sq(
        "SELECT outcome FROM filesystem_mutation_outcomes WHERE operation_id=$1",
    ))
    .bind(id)
    .fetch_one(&mut **tx)
    .await?;
    let outcome = match value.as_str() {
        "committed" => Outcome::Committed,
        "aborted" => Outcome::Aborted,
        _ => anyhow::bail!("Unrecognized filesystem transaction outcome"),
    };
    // If this acknowledgment fails, callers must retry settlement, retaining
    // the journal and independent gate. The insertion is idempotent.
    tx.commit().await?;
    Ok(outcome)
}

/// Forget a settled receipt only after its journal has been resolved and removed.
/// The caller must hold the project's independent mutation gate.
pub async fn forget(pool: &Pool, id: &str) -> Result<()> {
    validate_id(id)?;
    sqlx::query(sq(
        "DELETE FROM filesystem_mutation_outcomes WHERE operation_id=$1",
    ))
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Remove at most 256 orphan receipts. The caller must own the project gate,
/// have finished prior recovery, and have verified that no journal remains.
pub async fn prune_resolved(pool: &Pool) -> Result<u64> {
    Ok(sqlx::query(
        "DELETE FROM filesystem_mutation_outcomes WHERE operation_id IN
         (SELECT operation_id FROM filesystem_mutation_outcomes ORDER BY operation_id LIMIT 256)",
    )
    .execute(pool)
    .await?
    .rows_affected())
}

fn validate_id(id: &str) -> Result<()> {
    ensure!(
        uuid::Uuid::parse_str(id)?.to_string() == id,
        "Invalid filesystem operation ID"
    );
    Ok(())
}

#[cfg(test)]
mod tests;
