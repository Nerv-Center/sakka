//! Generation-pinned public export receipts. Private drafts are never selected.

use crate::{Pool, sq};
use sakka_content::navigation::ContentKey;
use sakka_content::navigation::identity::{ContentKind, OwnedSnapshots, ReferenceAddress};
use std::collections::HashSet;
pub mod restore;

/// A generation's export snapshot and the content keys its build left out
/// of the site, so recovery keeps the same export files that build kept.
pub struct StoredExports {
    pub snapshots: OwnedSnapshots,
    pub left_out: HashSet<ContentKey>,
}

pub async fn capture(
    pool: &Pool,
    generation: &str,
    snapshots: &OwnedSnapshots,
    left_out: &HashSet<ContentKey>,
) -> anyhow::Result<()> {
    let json = serde_json::to_string(snapshots)?;
    anyhow::ensure!(
        json.len() <= 64 * 1024 * 1024,
        "Owned exports exceed build limits"
    );
    let mut keys: Vec<&ContentKey> = left_out.iter().collect();
    keys.sort();
    sqlx::query(sq(
        "INSERT INTO space_export_generations(generation,snapshot_json,left_out_json) VALUES($1,$2,$3)",
    ))
    .bind(generation)
    .bind(json)
    .bind(serde_json::to_string(&keys)?)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get(pool: &Pool, generation: &str) -> anyhow::Result<Option<StoredExports>> {
    let row: Option<(String, String)> = sqlx::query_as(sq(
        "SELECT snapshot_json,left_out_json FROM space_export_generations WHERE generation=$1",
    ))
    .bind(generation)
    .fetch_optional(pool)
    .await?;
    row.map(|(snapshots, left_out)| {
        Ok(StoredExports {
            snapshots: serde_json::from_str(&snapshots)?,
            left_out: serde_json::from_str(&left_out)?,
        })
    })
    .transpose()
}

/// Called while holding the output writer, after recovering the active receipt.
pub async fn retain_active(pool: &Pool, generation: Option<&str>) -> Result<(), sqlx::Error> {
    sqlx::query(sq(
        "DELETE FROM space_export_generations WHERE generation<>$1 OR $2 IS NULL",
    ))
    .bind(generation)
    .bind(generation)
    .execute(pool)
    .await?;
    Ok(())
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
