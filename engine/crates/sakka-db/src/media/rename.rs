//! Record the new name of a moved file inside a caller's transaction.
//! Metadata and tags keyed by the filename follow the row through the rename,
//! and so do the covers of spaces and the icons of categories that name the
//! file. The text of posts is not changed here.

use std::ops::{Deref, DerefMut};

use anyhow::{Context, Result};
use sakka_content::media_scope::{CoverSource, cover_source};

use crate::{Db, audit, media::MediaRow};

/// The transaction that records moved files, from [`begin`]. It holds the
/// publication queue before any space: the covers of further spaces can follow
/// the files, and a transaction that locks several spaces, like the claim that
/// starts a move or the offer of one space's tag list to another, takes the
/// queue first, so that two of them never wait for each other.
pub struct Recording(crate::WriteTransaction);

/// Begin a [`Recording`].
pub async fn begin(pool: &crate::Pool) -> Result<Recording> {
    let mut tx = crate::begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    Ok(Recording(tx))
}

impl Recording {
    pub async fn commit(self) -> Result<(), sqlx::Error> {
        self.0.commit().await
    }
}

impl Deref for Recording {
    type Target = crate::WriteTransaction;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for Recording {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// Record moved files, given as old and new name: in the covers and icons that
/// name them, and in the media `rows`, given as old name and new row. The
/// spaces come first, because adding a tag list to a space holds the space
/// while it waits for the list.
pub async fn record(
    tx: &mut Recording,
    actor: Option<i64>,
    moved: &[(&str, &str)],
    rows: &[(String, MediaRow)],
) -> Result<()> {
    let tx: &mut sqlx::Transaction<'_, Db> = tx;
    rename_covers_and_icons(tx, actor, moved).await?;
    for (old, row) in rows {
        rename_row(tx, old, row).await?;
        if let Some(probe) = &row.probe_json {
            super::set_probe_json(&mut **tx, &row.filename, probe).await?;
        }
    }
    Ok(())
}

/// Renames `old` to `new_row.filename`: locks the old row and the lists of its
/// tags, writes the new row, points the metadata row and the tags at it (tags
/// the new name already had are replaced), then deletes the old row, so the
/// delete's cascade finds nothing left. Renaming a row to its own name only
/// rewrites it.
///
/// The file keeps the owner its row has now. `new_row` was made before the file
/// moved, and the account it names can have been deleted since.
pub async fn rename_row(
    tx: &mut sqlx::Transaction<'_, Db>,
    old: &str,
    new_row: &MediaRow,
) -> Result<()> {
    #[cfg(feature = "postgres")]
    let media_lock_sql = "SELECT uploaded_by FROM media WHERE filename = $1 FOR NO KEY UPDATE";
    #[cfg(feature = "sqlite")]
    let media_lock_sql = "SELECT uploaded_by FROM media WHERE filename = $1";
    let current_owner = sqlx::query_scalar::<_, Option<i64>>(crate::sq(media_lock_sql))
        .bind(old)
        .fetch_optional(&mut **tx)
        .await?;
    let mut new_row = new_row.clone();
    if let Some(owner) = current_owner {
        new_row.uploaded_by = owner;
    }
    let new_row = &new_row;
    if old == new_row.filename {
        super::upsert(&mut **tx, new_row)
            .await
            .with_context(|| format!("writing media row '{}'", new_row.filename))?;
        return Ok(());
    }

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

/// Write the new names of moved files into the covers and cover videos of
/// spaces and the icons of categories, each with an audit row naming `actor`.
///
/// No role in those spaces is needed, because the picture stays the same. The
/// old name stays where the file went into another space that not everyone can
/// read: a cover is public with its space and must not name that one.
async fn rename_covers_and_icons(
    tx: &mut sqlx::Transaction<'_, Db>,
    actor: Option<i64>,
    moved: &[(&str, &str)],
) -> Result<()> {
    let mut uses = Vec::new();
    for (from, to) in moved {
        let spaces: Vec<String> = sqlx::query_scalar(crate::sq(
            "SELECT slug FROM spaces WHERE cover = $1 OR cover_video = $2
             UNION SELECT space FROM categories WHERE icon = $3",
        ))
        .bind(from)
        .bind(from)
        .bind(from)
        .fetch_all(&mut **tx)
        .await?;
        uses.extend(spaces.into_iter().map(|space| (space, *from, *to)));
    }
    uses.sort();
    // All of them before the first change: a change also locks the build
    // revision, for which the holder of one of these spaces may be waiting.
    for of_one_space in uses.chunk_by(|a, b| a.0 == b.0) {
        crate::grant_authority::lock_space(tx, &of_one_space[0].0).await?;
    }
    for (space, from, to) in &uses {
        rename_in_space(tx, actor, space, from, to).await?;
    }
    Ok(())
}

async fn rename_in_space(
    tx: &mut sqlx::Transaction<'_, Db>,
    actor: Option<i64>,
    space: &str,
    from: &str,
    to: &str,
) -> Result<()> {
    let is_cover: bool = sqlx::query_scalar(crate::sq(
        "SELECT EXISTS (SELECT 1 FROM spaces WHERE slug = $1 AND (cover = $2 OR cover_video = $3))",
    ))
    .bind(space)
    .bind(from)
    .bind(from)
    .fetch_one(&mut **tx)
    .await?;
    let categories: Vec<String> = sqlx::query_scalar(crate::sq(
        "SELECT slug FROM categories WHERE space = $1 AND icon = $2 ORDER BY slug",
    ))
    .bind(space)
    .bind(from)
    .fetch_all(&mut **tx)
    .await?;
    if (!is_cover && categories.is_empty()) || !may_name(tx, space, to).await? {
        return Ok(());
    }
    let detail = format!("File renamed from {from} to {to}");
    if is_cover {
        sqlx::query(crate::sq(
            "UPDATE spaces SET cover = CASE WHEN cover = $1 THEN $2 ELSE cover END,
             cover_video = CASE WHEN cover_video = $3 THEN $4 ELSE cover_video END
             WHERE slug = $5",
        ))
        .bind(from)
        .bind(to)
        .bind(from)
        .bind(to)
        .bind(space)
        .execute(&mut **tx)
        .await?;
        let action = audit::actions::SPACE_UPDATE;
        audit::log_in(
            tx,
            actor,
            action,
            Some("space"),
            Some(space),
            Some(&detail),
            None,
        )
        .await?;
    }
    for category in categories {
        sqlx::query(crate::sq(
            "UPDATE categories SET icon = $1 WHERE space = $2 AND slug = $3",
        ))
        .bind(to)
        .bind(space)
        .bind(&category)
        .execute(&mut **tx)
        .await?;
        let action = audit::actions::CATEGORY_UPDATE;
        let target = format!("{space}/{category}");
        audit::log_in(
            tx,
            actor,
            action,
            Some("category"),
            Some(&target),
            Some(&detail),
            None,
        )
        .await?;
    }
    Ok(())
}

/// Whether `space` may use the file `name`: one of its own, one without a
/// space, or one of a space that everyone can read.
async fn may_name(tx: &mut sqlx::Transaction<'_, Db>, space: &str, name: &str) -> Result<bool> {
    Ok(match cover_source(name, space) {
        CoverSource::OwnSpace | CoverSource::PlainName | CoverSource::Meta => true,
        CoverSource::OtherSpace(other) => crate::spaces::get_in(tx, other)
            .await?
            .is_some_and(|row| row.visibility.is_readable_without_role()),
        CoverSource::Unusable => false,
    })
}

#[cfg(test)]
mod tests;
