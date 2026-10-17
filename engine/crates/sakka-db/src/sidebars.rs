//! Private sidebar drafts and published snapshots. Assignment reservations cover
//! both versions and accepted publication inputs, so edits cannot steal a live
//! region or release a target while its publication is still pending.

use crate::{Db, Pool};
use anyhow::{Result, ensure};
use sakka_content::sidebar_document::{
    SidebarDraft, SidebarEditorState, SidebarSnapshot, SidebarSummary,
};

pub(crate) async fn lock_queue(
    tx: &mut sqlx::Transaction<'_, Db>,
) -> std::result::Result<i64, sqlx::Error> {
    let now = chrono::Utc::now().timestamp_millis();
    Ok(sqlx::query_scalar(crate::sq("UPDATE publication_queue_state SET last_created_at=CASE WHEN last_created_at >= $1 THEN last_created_at+1 ELSE $2 END WHERE id=1 RETURNING last_created_at"))
        .bind(now).bind(now).fetch_one(&mut **tx).await?)
}

pub async fn get(pool: &Pool, slug: &str) -> Result<Option<SidebarEditorState>> {
    let row: Option<(String, i64, Option<i64>)> = sqlx::query_as(crate::sq(
        "SELECT draft_json,revision,published_revision FROM sidebars WHERE slug=$1",
    ))
    .bind(slug)
    .fetch_optional(pool)
    .await?;
    let Some((json, revision, published_revision)) = row else {
        return Ok(None);
    };
    Ok(Some(SidebarEditorState {
        slug: slug.into(),
        draft: serde_json::from_str(&json)?,
        revision,
        published_revision,
        publication: crate::publications::latest_sidebar(pool, slug)
            .await?
            .map(|op| op.response())
            .transpose()?,
    }))
}

pub async fn list(pool: &Pool) -> Result<Vec<SidebarSummary>> {
    let rows: Vec<(String, String, i64, Option<i64>)> = sqlx::query_as(crate::sq(
        "SELECT slug,draft_json,revision,published_revision FROM sidebars ORDER BY slug",
    ))
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(slug, json, revision, published_revision)| {
            let draft: SidebarDraft = serde_json::from_str(&json)?;
            Ok(SidebarSummary {
                slug,
                title: draft.title,
                targets: draft.targets,
                revision,
                published_revision,
            })
        })
        .collect()
}

pub async fn create(pool: &Pool, slug: &str, draft: &SidebarDraft) -> Result<()> {
    draft.validate(slug)?;
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sidebars")
        .fetch_one(&mut *tx)
        .await?;
    ensure!(count < 64, "At most 64 shared sidebars are allowed");
    let id: i64 = sqlx::query_scalar(crate::sq(
        "INSERT INTO sidebars (slug,draft_json) VALUES ($1,$2) RETURNING id",
    ))
    .bind(slug)
    .bind(serde_json::to_string(draft)?)
    .fetch_one(&mut *tx)
    .await?;
    reserve(&mut tx, id).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn save_state(
    pool: &Pool,
    slug: &str,
    draft: &SidebarDraft,
    expected: i64,
) -> Result<Option<SidebarEditorState>> {
    draft.validate(slug)?;
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    let row:Option<(i64,i64,Option<i64>)>=sqlx::query_as(crate::sq("UPDATE sidebars SET draft_json=$1,revision=revision+1 WHERE slug=$2 AND revision=$3 RETURNING id,revision,published_revision"))
        .bind(serde_json::to_string(draft)?).bind(slug).bind(expected).fetch_optional(&mut *tx).await?;
    let Some((id, revision, published_revision)) = row else {
        return Ok(None);
    };
    reserve(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Some(SidebarEditorState {
        slug: slug.into(),
        draft: draft.clone(),
        revision,
        published_revision,
        publication: None,
    }))
}

pub async fn list_published(pool: &Pool) -> Result<Vec<SidebarSnapshot>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT slug,published_json FROM sidebars WHERE published_json IS NOT NULL ORDER BY slug",
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(slug, json)| {
            Ok(SidebarSnapshot {
                slug,
                draft: serde_json::from_str(&json)?,
            })
        })
        .collect()
}

pub(crate) async fn reserve(tx: &mut sqlx::Transaction<'_, Db>, id: i64) -> Result<()> {
    let (draft, published): (String, Option<String>) = sqlx::query_as(crate::sq(
        "SELECT draft_json,published_json FROM sidebars WHERE id=$1",
    ))
    .bind(id)
    .fetch_one(&mut **tx)
    .await?;
    let mut versions = vec![draft];
    versions.extend(published);
    let pending:Vec<String>=sqlx::query_scalar(crate::sq("SELECT snapshot_json FROM publication_operations WHERE resource_kind='sidebar' AND resource_id=$1 AND status IN ('queued','building')"))
        .bind(id).fetch_all(&mut **tx).await?;
    versions.extend(pending);
    let mut targets = std::collections::HashSet::new();
    for json in versions {
        targets.extend(serde_json::from_str::<SidebarDraft>(&json)?.targets);
    }
    sqlx::query(crate::sq(
        "DELETE FROM sidebar_assignments WHERE sidebar_id=$1",
    ))
    .bind(id)
    .execute(&mut **tx)
    .await?;
    for target in targets {
        sqlx::query(crate::sq("INSERT INTO sidebar_assignments (target_kind,target_slug,sidebar_id) VALUES ($1,$2,$3)"))
            .bind(target.kind()).bind(target.slug()).bind(id).execute(&mut **tx).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
