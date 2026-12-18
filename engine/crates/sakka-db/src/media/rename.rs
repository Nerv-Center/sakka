//! Rename a media row inside a caller's transaction.
//! Metadata and tags keyed by the filename follow the row through the rename.

use anyhow::{Context, Result};

use crate::{Db, media::MediaRow};

/// Renames `old` to `new_row.filename`: locks the old row and the lists of its
/// tags, writes the new row, points the metadata row and the tags at it (tags
/// the new name already had are replaced), then deletes the old row, so the
/// delete's cascade finds nothing left. Renaming a row to its own name only
/// rewrites it.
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

    #[cfg(feature = "postgres")]
    let media_lock_sql = "SELECT filename FROM media WHERE filename = $1 FOR NO KEY UPDATE";
    #[cfg(feature = "sqlite")]
    let media_lock_sql = "SELECT filename FROM media WHERE filename = $1";
    let _locked = sqlx::query_scalar::<_, String>(crate::sq(media_lock_sql))
        .bind(old)
        .fetch_optional(&mut **tx)
        .await?;

    #[cfg(feature = "postgres")]
    let list_lock_sql = "SELECT id FROM tag_lists
                         WHERE id IN (SELECT list_id FROM media_tags WHERE filename = $1)
                         ORDER BY id FOR SHARE";
    #[cfg(feature = "sqlite")]
    let list_lock_sql = "SELECT id FROM tag_lists
                         WHERE id IN (SELECT list_id FROM media_tags WHERE filename = $1)
                         ORDER BY id";
    let _locked_lists: Vec<i64> = sqlx::query_scalar(crate::sq(list_lock_sql))
        .bind(old)
        .fetch_all(&mut **tx)
        .await?;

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
    sqlx::query(crate::sq("DELETE FROM media_tags WHERE filename = $1"))
        .bind(&new_row.filename)
        .execute(&mut **tx)
        .await
        .with_context(|| format!("replacing tags on '{}'", new_row.filename))?;
    sqlx::query(crate::sq(
        "UPDATE media_tags SET filename = $1 WHERE filename = $2",
    ))
    .bind(&new_row.filename)
    .bind(old)
    .execute(&mut **tx)
    .await
    .with_context(|| format!("moving tags from '{old}' to '{}'", new_row.filename))?;
    super::delete(&mut **tx, old)
        .await
        .with_context(|| format!("deleting old media row '{old}'"))?;
    Ok(())
}
