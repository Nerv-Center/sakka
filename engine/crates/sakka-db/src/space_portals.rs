//! Private space Portal snapshots with compare-and-swap revisions. Reads never
//! create drafts; publication updates a captured snapshot independently.

use crate::Pool;
use anyhow::Result;
use sakka_content::space_portal::{PortalSnapshot, SpacePortalDraft};

#[derive(Debug, Clone)]
pub struct StoredPortal {
    pub id: i64,
    pub draft: SpacePortalDraft,
    pub revision: i64,
    pub published_revision: Option<i64>,
}

pub async fn get(pool: &Pool, space: &str) -> Result<Option<StoredPortal>> {
    let row: Option<(i64, String, i64, Option<i64>)> = sqlx::query_as(crate::sq(
        "SELECT id,draft_json,revision,published_revision FROM space_portals WHERE space_slug=$1",
    ))
    .bind(space)
    .fetch_optional(pool)
    .await?;
    row.map(|(id, json, revision, published_revision)| {
        Ok(StoredPortal {
            id,
            draft: serde_json::from_str(&json)?,
            revision,
            published_revision,
        })
    })
    .transpose()
}

/// The first save and later updates each use one conditional write. An old tab
/// cannot recreate an existing owner or receive a later writer's draft back.
pub async fn save_state(
    pool: &Pool,
    space: &str,
    draft: &SpacePortalDraft,
    expected: i64,
) -> Result<Option<StoredPortal>> {
    draft.validate(space)?;
    let mut tx = pool.begin().await?;
    let saved = save_state_in(&mut tx, space, draft, expected).await?;
    if saved.is_some() {
        tx.commit().await?;
    }
    Ok(saved)
}

/// Save a Portal draft in the caller's authority transaction.
pub(crate) async fn save_state_in(
    tx: &mut crate::Transaction<'_>,
    space: &str,
    draft: &SpacePortalDraft,
    expected: i64,
) -> Result<Option<StoredPortal>> {
    draft.validate(space)?;
    // Ownership lives in the cascading FK, never a stale copy in the document.
    let mut draft = draft.clone();
    draft.document.space = None;
    let json = serde_json::to_string(&draft)?;
    let row: Option<(i64, i64, Option<i64>)> = if expected == 0 {
        sqlx::query_as(crate::sq("INSERT INTO space_portals (space_slug,draft_json) SELECT slug,$1 FROM spaces WHERE slug=$2 ON CONFLICT (space_slug) DO NOTHING RETURNING id,revision,published_revision"))
            .bind(json).bind(space).fetch_optional(&mut **tx).await?
    } else {
        sqlx::query_as(crate::sq("UPDATE space_portals SET draft_json=$1,revision=revision+1 WHERE space_slug=$2 AND revision=$3 RETURNING id,revision,published_revision"))
            .bind(json).bind(space).bind(expected).fetch_optional(&mut **tx).await?
    };
    Ok(row.map(|(id, revision, published_revision)| StoredPortal {
        id,
        draft: draft.clone(),
        revision,
        published_revision,
    }))
}

pub async fn list_published(pool: &Pool) -> Result<Vec<PortalSnapshot>> {
    let rows: Vec<(String,String,i64)> = sqlx::query_as("SELECT space_slug,published_json,published_revision FROM space_portals WHERE published_json IS NOT NULL ORDER BY space_slug").fetch_all(pool).await?;
    rows.into_iter()
        .map(|(space, json, revision)| {
            Ok(PortalSnapshot {
                space,
                draft: serde_json::from_str(&json)?,
                revision,
            })
        })
        .collect()
}

pub async fn has_published(pool: &Pool, space: &str) -> Result<bool> {
    let found: Option<i64> = sqlx::query_scalar(crate::sq(
        "SELECT id FROM space_portals WHERE space_slug=$1 AND published_json IS NOT NULL",
    ))
    .bind(space)
    .fetch_optional(pool)
    .await?;
    Ok(found.is_some())
}

#[cfg(test)]
mod tests;
