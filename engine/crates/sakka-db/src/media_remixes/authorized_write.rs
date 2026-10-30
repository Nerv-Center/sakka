//! Current administrator authority for remix row writes.
//! Validation of remix transforms remains in the HTTP layer.

use crate::Pool;
use crate::grant_authority::{GrantActor, GrantStatus};
use anyhow::Result;

pub enum BeginRemixWrite {
    Granted(RemixWrite),
    CredentialRevoked,
    AuthorityRevoked,
}

pub struct RemixWrite {
    tx: crate::WriteTransaction,
}

pub async fn begin(pool: &Pool, actor: GrantActor<'_>) -> Result<BeginRemixWrite> {
    let mut tx = crate::begin_write(pool).await?;
    match crate::grant_authority::current(&mut tx, actor, None).await? {
        GrantStatus::Current => Ok(BeginRemixWrite::Granted(RemixWrite { tx })),
        GrantStatus::CredentialRevoked => Ok(BeginRemixWrite::CredentialRevoked),
        GrantStatus::AuthorityRevoked => Ok(BeginRemixWrite::AuthorityRevoked),
    }
}

impl RemixWrite {
    pub async fn create(mut self, filename: &str, label: &str, transforms: &str) -> Result<i64> {
        let id = super::create_in(&mut self.tx, filename, label, transforms).await?;
        self.tx.commit().await?;
        Ok(id)
    }

    pub async fn update(mut self, id: i64, label: &str, transforms: &str) -> Result<bool> {
        let updated = super::update_in(&mut self.tx, id, label, transforms).await?;
        if updated {
            self.tx.commit().await?;
        }
        Ok(updated)
    }

    pub async fn delete(mut self, id: i64) -> Result<bool> {
        let deleted = super::delete_in(&mut self.tx, id).await?;
        if deleted {
            self.tx.commit().await?;
        }
        Ok(deleted)
    }
}
