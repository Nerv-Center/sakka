//! The claim of a moved file after its row has the new name: the new name is
//! free, and the old one stays claimed while its derivatives are deleted.

use super::Claim;
use crate::Db;
use anyhow::Result;
use sqlx::Transaction;

impl Claim {
    /// Release every claimed name but `held` in the transaction that commits
    /// the move. Call [`Self::narrow_to`] once it is committed.
    pub async fn release_except(&self, tx: &mut Transaction<'_, Db>, held: &str) -> Result<()> {
        for name in self.names.iter().filter(|name| *name != held) {
            self.release_name(tx, name, true).await?;
        }
        Ok(())
    }

    /// The names that [`Self::release_except`] released are no longer this
    /// claim's.
    pub fn narrow_to(&mut self, held: &str) {
        self.names.retain(|name| name == held);
    }

    /// End the claim of a refused move that left a copy under its new name
    /// `held`: that name stays blocked, and the others are freed as by
    /// [`Self::finish_unchanged`].
    pub async fn finish_unchanged_except(mut self, held: &str) -> Result<()> {
        let mut tx = self.transaction().await?;
        self.keep_encodes(&mut tx).await?;
        self.release_except(&mut tx, held).await?;
        tx.commit().await?;
        self.narrow_to(held);
        self.uncertain().await
    }
}
