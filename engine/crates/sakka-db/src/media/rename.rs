//! Rename a media row inside a caller's transaction.
//! Metadata keyed by the filename follows the row through the rename.

use anyhow::{Context, Result};

use crate::{Db, media::MediaRow};

/// Renames `old` to `new_row.filename`: writes the new row, points the
/// metadata row at it, then deletes the old row, so the delete's cascade finds
/// no metadata left. Renaming a row to its own name only rewrites it.
pub async fn rename_row(
    tx: &mut sqlx::Transaction<'_, Db>,
    old: &str,
    new_row: &MediaRow,
) -> Result<()> {
    if old == new_row.filename {
        super::upsert(&mut **tx, new_row)
            .await
            .with_context(|| format!("writing media row '{}'", new_row.filename))?;
        return Ok(());
    }

    super::upsert(&mut **tx, new_row)
        .await
        .with_context(|| format!("writing new media row '{}'", new_row.filename))?;
    sqlx::query(crate::sq(
        "UPDATE media_metadata SET filename = $1 WHERE filename = $2",
    ))
    .bind(&new_row.filename)
    .bind(old)
    .execute(&mut **tx)
    .await
    .with_context(|| format!("moving metadata from '{old}' to '{}'", new_row.filename))?;
    super::delete(&mut **tx, old)
        .await
        .with_context(|| format!("deleting old media row '{old}'"))?;
    Ok(())
}
