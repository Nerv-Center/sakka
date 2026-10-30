//! Owner-scoped menu drafts with independent published snapshots.
use crate::{Pool, content_references, sq};
use anyhow::Result;
use sakka_content::navigation::{NavigationDraft, NavigationSnapshot};

#[derive(Debug, Clone)]
pub struct StoredNavigation {
    pub id: i64,
    pub draft: NavigationDraft,
    pub revision: i64,
    pub published_revision: Option<i64>,
}

pub async fn get(pool: &Pool, space: &str) -> Result<Option<StoredNavigation>> {
    let row:Option<(i64,String,i64,Option<i64>)>=sqlx::query_as(sq("SELECT id,draft_json,revision,published_revision FROM space_navigation WHERE space_slug=$1")).bind(space).fetch_optional(pool).await?;
    row.map(|(id, json, revision, published_revision)| {
        Ok(StoredNavigation {
            id,
            draft: serde_json::from_str(&json)?,
            revision,
            published_revision,
        })
    })
    .transpose()
}

pub async fn save_state(
    pool: &Pool,
    space: &str,
    draft: &NavigationDraft,
    expected: i64,
) -> Result<Option<StoredNavigation>> {
    draft.validate()?;
    let mut tx = content_references::begin_write(pool).await?;
    let saved = save_state_in(&mut tx, space, draft, expected).await?;
    tx.commit().await?;
    Ok(saved)
}

/// Save a draft inside the caller's content and authority transaction.
pub(crate) async fn save_state_in(
    tx: &mut crate::Transaction<'_>,
    space: &str,
    draft: &NavigationDraft,
    expected: i64,
) -> Result<Option<StoredNavigation>> {
    draft.validate()?;
    crate::space_pages::require_blog(&mut **tx, space).await?;
    content_references::ensure(&mut **tx, "space", "", "", space).await?;
    let json = serde_json::to_string(draft)?;
    let row: Option<(i64, i64, Option<i64>)> = if expected == 0 {
        sqlx::query_as(sq("INSERT INTO space_navigation(space_slug,draft_json) VALUES($1,$2) ON CONFLICT(space_slug) DO NOTHING RETURNING id,revision,published_revision"))
            .bind(space).bind(json).fetch_optional(&mut **tx).await?
    } else {
        sqlx::query_as(sq("UPDATE space_navigation SET draft_json=$1,revision=revision+1 WHERE space_slug=$2 AND revision=$3 RETURNING id,revision,published_revision"))
            .bind(json).bind(space).bind(expected).fetch_optional(&mut **tx).await?
    };
    Ok(
        row.map(|(id, revision, published_revision)| StoredNavigation {
            id,
            draft: draft.clone(),
            revision,
            published_revision,
        }),
    )
}

pub async fn list_published(pool: &Pool) -> Result<Vec<NavigationSnapshot>> {
    let rows:Vec<(String,String,i64)>=sqlx::query_as("SELECT space_slug,published_json,published_revision FROM space_navigation WHERE published_json IS NOT NULL ORDER BY space_slug").fetch_all(pool).await?;
    rows.into_iter()
        .map(|(space, json, revision)| {
            Ok(NavigationSnapshot {
                space,
                draft: serde_json::from_str(&json)?,
                revision,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
