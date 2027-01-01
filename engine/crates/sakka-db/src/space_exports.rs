//! Generation-pinned public export receipts. Private drafts are never selected.

use crate::{Pool, sq};
use sakka_content::navigation::identity::{ContentKind, OwnedSnapshots, ReferenceAddress};
pub mod restore;

pub async fn capture(
    pool: &Pool,
    generation: &str,
    snapshots: &OwnedSnapshots,
) -> anyhow::Result<()> {
    let json = serde_json::to_string(snapshots)?;
    anyhow::ensure!(
        json.len() <= 64 * 1024 * 1024,
        "Owned exports exceed build limits"
    );
    let mut tx = crate::begin_write(pool).await?;
    sqlx::query(sq(
        "INSERT INTO space_export_generations(generation,snapshot_json) VALUES($1,$2)",
    ))
    .bind(generation)
    .bind(json)
    .execute(&mut **tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn get(pool: &Pool, generation: &str) -> anyhow::Result<Option<OwnedSnapshots>> {
    let row: Option<String> = sqlx::query_scalar(sq(
        "SELECT snapshot_json FROM space_export_generations WHERE generation=$1",
    ))
    .bind(generation)
    .fetch_optional(pool)
    .await?;
    row.map(|snapshots| Ok(serde_json::from_str(&snapshots)?))
        .transpose()
}

/// Called while holding the output writer, after recovering the active receipt.
pub async fn retain_active(pool: &Pool, generation: Option<&str>) -> Result<(), sqlx::Error> {
    let mut tx = crate::begin_write(pool).await?;
    sqlx::query(sq(
        "DELETE FROM space_export_generations WHERE generation<>$1 OR $2 IS NULL",
    ))
    .bind(generation)
    .bind(generation)
    .execute(&mut **tx)
    .await?;
    tx.commit().await
}

/// A single reference scan; the content graph removes non-public or absent entries.
pub async fn references(pool: &Pool) -> anyhow::Result<Vec<ReferenceAddress>> {
    let rows: Vec<crate::content_references::ReferenceRecord> =
        sqlx::query_as("SELECT * FROM content_references WHERE state=0 ORDER BY key")
            .fetch_all(pool)
            .await?;
    rows.into_iter()
        .map(|row| {
            Ok(ReferenceAddress {
                key: row.key.try_into()?,
                kind: match row.kind.as_str() {
                    "space" => ContentKind::Space,
                    "category" => ContentKind::Category,
                    "post" => ContentKind::Post,
                    "page" => ContentKind::Page,
                    _ => anyhow::bail!("Unknown content identity kind"),
                },
                owner_key: if row.owner_key.is_empty() {
                    None
                } else {
                    Some(row.owner_key.try_into()?)
                },
                category: row.category,
                slug: row.slug,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
