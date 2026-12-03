//! Atomic space creation under the presenting administrator's authority.
//!
//! The publication queue and user row remain locked while the caller writes
//! the space's database records and local directory, then commits once.

use anyhow::Result;

use crate::grant_authority::{GrantActor, GrantStatus};
use crate::spaces::SpaceRow;
use crate::{Db, Pool, sq};

pub enum BeginSpaceCreate<'a> {
    Granted(SpaceCreate<'a>),
    CredentialRevoked,
    AuthorityRevoked,
}

pub struct SpaceCreate<'a> {
    tx: sqlx::Transaction<'a, Db>,
}

pub async fn begin<'a>(pool: &'a Pool, actor: GrantActor<'_>) -> Result<BeginSpaceCreate<'a>> {
    let mut tx = crate::content_references::begin_write(pool).await?;
    match crate::grant_authority::current(&mut tx, actor, None).await? {
        GrantStatus::Current => Ok(BeginSpaceCreate::Granted(SpaceCreate { tx })),
        GrantStatus::CredentialRevoked => Ok(BeginSpaceCreate::CredentialRevoked),
        GrantStatus::AuthorityRevoked => Ok(BeginSpaceCreate::AuthorityRevoked),
    }
}

impl SpaceCreate<'_> {
    /// Enlist the new directories in the transaction creating their space.
    pub async fn record_filesystem_mutation(
        &mut self,
        id: &str,
    ) -> Result<crate::filesystem_mutations::Receipt> {
        crate::filesystem_mutations::record(&mut self.tx, id).await
    }

    /// Returns false if this slug already exists, before changing any record.
    /// Writes the `SPACE_CREATE` audit row naming `creator_id`.
    pub async fn insert(
        &mut self,
        row: &SpaceRow,
        creator_id: i64,
        theme: Option<&str>,
    ) -> Result<bool> {
        let exists: bool =
            sqlx::query_scalar(sq("SELECT EXISTS(SELECT 1 FROM spaces WHERE slug=$1)"))
                .bind(&row.slug)
                .fetch_one(&mut *self.tx)
                .await?;
        if exists {
            return Ok(false);
        }
        crate::spaces::insert_in(&mut self.tx, row).await?;
        crate::permissions::set_in(&mut self.tx, creator_id, &row.slug, "space-admin").await?;
        if let Some(theme) = theme {
            crate::theme_assignments::set_in(&mut self.tx, &format!("space.{}", row.slug), theme)
                .await?;
        }
        crate::categories::insert_in(
            &mut self.tx,
            &crate::categories::CategoryRow {
                space: row.slug.clone(),
                slug: "general".into(),
                name: "General".into(),
                description: None,
                icon: None,
                color: None,
                sort_order: 0,
            },
        )
        .await?;
        crate::audit::log_in(
            &mut self.tx,
            Some(creator_id),
            crate::audit::actions::SPACE_CREATE,
            Some("space"),
            Some(&row.slug),
            None,
            None,
        )
        .await?;
        Ok(true)
    }

    pub async fn commit(self) -> Result<()> {
        self.tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
