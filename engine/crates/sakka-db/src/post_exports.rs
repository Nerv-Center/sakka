//! Generation-pinned post export receipts; filesystem work belongs to the engine.
use crate::{Db, Pool, begin_write, sq};
use sakka_content::content::published_inputs::PublishedInputOverlay;
mod storage;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostExportReceipt {
    pub overlay: PublishedInputOverlay,
    pub exported_post_ids: BTreeSet<String>,
    pub finalized: bool,
}
fn generation(value: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        !value.is_empty() && value.len() <= 255 && !value.chars().any(char::is_control),
        "Invalid post export generation"
    );
    Ok(())
}
/// Capture the exact graph input and the engine's eligible public-export subset.
pub async fn record_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    id: &str,
    overlay: &PublishedInputOverlay,
    exported: &BTreeSet<String>,
) -> anyhow::Result<()> {
    generation(id)?;
    overlay.validate()?;
    anyhow::ensure!(
        exported
            .iter()
            .all(|post| overlay.posts.iter().any(|input| &input.post_id == post)),
        "Exported post is absent from its generation input"
    );
    crate::sidebars::lock_queue(tx).await?;
    if storage::record(&mut **tx, id, overlay, exported).await? {
        return Ok(());
    }
    for input in &overlay.posts {
        if !exported.contains(&input.post_id) {
            continue;
        }
        crate::publications::posts::reserve_route(tx, &input.post_id, &input.location).await?;
        sqlx::query(sq("INSERT INTO post_export_routes(generation,post_id,space,category,slug) VALUES($1,$2,$3,$4,$5)")).bind(id).bind(&input.post_id).bind(&input.location.space).bind(&input.location.category).bind(&input.location.slug).execute(&mut **tx).await?;
    }
    Ok(())
}
pub(crate) async fn get_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    id: &str,
) -> anyhow::Result<Option<PostExportReceipt>> {
    storage::get(&mut **tx, id).await
}

pub async fn get(pool: &Pool, id: &str) -> anyhow::Result<Option<PostExportReceipt>> {
    let mut tx = pool.begin().await?;
    let result = get_in(&mut tx, id).await?;
    tx.commit().await?;
    Ok(result)
}
/// The output writer calls this only after activation and exact export cleanup.
/// A replay cannot move the active-generation marker back to an older receipt.
pub async fn finish(pool: &Pool, id: &str) -> anyhow::Result<()> {
    let mut tx = begin_write(pool).await?;
    finish_in(&mut tx, id).await?;
    tx.commit().await?;
    Ok(())
}

/// Finalize source-mirror state in the transaction that owns its file receipt.
pub async fn finish_in(tx: &mut sqlx::Transaction<'_, crate::Db>, id: &str) -> anyhow::Result<()> {
    crate::sidebars::lock_queue(tx).await?;
    let finalized = storage::validate(&mut **tx, id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Post export receipt is missing"))?;
    if finalized {
        return Ok(());
    }
    sqlx::query(sq(
        "UPDATE post_export_generations SET finalized=TRUE WHERE generation=$1",
    ))
    .bind(id)
    .execute(&mut **tx)
    .await?;
    sqlx::query(sq(
        "UPDATE post_export_state SET active_generation=$1 WHERE id=1",
    ))
    .bind(id)
    .execute(&mut **tx)
    .await?;
    crate::publications::posts::reconcile_routes(tx).await?;
    Ok(())
}
/// Retain the active receipt and every unfinished generation for reconciliation.
pub async fn retain_active(pool: &Pool, active: Option<&str>) -> anyhow::Result<()> {
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    if let Some(id) = active {
        anyhow::ensure!(
            storage::validate(&mut **tx, id).await?.is_some(),
            "Active post export receipt is missing"
        );
    }
    sqlx::query(sq(
        "UPDATE post_export_state SET active_generation=$1 WHERE id=1",
    ))
    .bind(active)
    .execute(&mut **tx)
    .await?;
    sqlx::query(sq("DELETE FROM post_export_generations WHERE finalized=TRUE AND (generation<>$1 OR $2 IS NULL)")).bind(active).bind(active).execute(&mut **tx).await?;
    crate::publications::posts::reconcile_routes(&mut tx).await?;
    tx.commit().await?;
    Ok(())
}
/// The engine must first prove this generation is inactive and preactivation.
pub async fn abandon(pool: &Pool, id: &str) -> anyhow::Result<()> {
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let active: Option<String> =
        sqlx::query_scalar("SELECT active_generation FROM post_export_state WHERE id=1")
            .fetch_one(&mut **tx)
            .await?;
    anyhow::ensure!(
        active.as_deref() != Some(id),
        "Cannot abandon active post exports"
    );
    let finalized: Option<bool> = sqlx::query_scalar(sq(
        "SELECT finalized FROM post_export_generations WHERE generation=$1",
    ))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    anyhow::ensure!(
        finalized != Some(true),
        "Cannot abandon finalized post exports"
    );
    sqlx::query(sq(
        "DELETE FROM post_export_generations WHERE generation=$1",
    ))
    .bind(id)
    .execute(&mut **tx)
    .await?;
    crate::publications::posts::reconcile_routes(&mut tx).await?;
    tx.commit().await?;
    Ok(())
}
#[cfg(test)]
mod tests;

/// Return the previously finalized generation receipt for exact mirror cleanup.
pub async fn active_receipt(pool: &Pool) -> anyhow::Result<Option<PostExportReceipt>> {
    let active: Option<String> =
        sqlx::query_scalar("SELECT active_generation FROM post_export_state WHERE id=1")
            .fetch_one(pool)
            .await?;
    match active {
        Some(id) => get(pool, &id).await,
        None => Ok(None),
    }
}
/// Unfinished receipts survive crashes until the output writer proves inactivity.
pub async fn unfinished_generations(pool: &Pool) -> anyhow::Result<Vec<String>> {
    Ok(
        sqlx::query_scalar("SELECT generation FROM post_export_generations WHERE finalized=FALSE")
            .fetch_all(pool)
            .await?,
    )
}

/// Recognize exact finalized or pending export bytes without loading a site's sources.
pub(crate) async fn contains_source_in(
    conn: &mut crate::content_references::Connection,
    post: &str,
    raw: &str,
) -> anyhow::Result<bool> {
    storage::contains_source(conn, post, raw).await
}
