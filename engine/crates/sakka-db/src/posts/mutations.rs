//! Transactional post-address mutations and stable reference lifecycle.

use super::PostRow;
use crate::content_references::{self as references, Connection, ReferenceState};
use crate::post_documents::DocumentError;
use crate::{Pool, sq};
use anyhow::{Context, Result, ensure};

pub async fn upsert(pool: &Pool, row: &PostRow) -> Result<()> {
    let mut tx = pool.begin().await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    upsert_in(&mut tx, row).await?;
    tx.commit().await?;
    Ok(())
}

/// Record the source timestamp after a successful write, within its post transaction.
pub async fn update_file_mtime_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
    slug: &str,
    file_mtime: i64,
) -> Result<()> {
    let updated = sqlx::query(sq(
        "UPDATE posts SET file_mtime=$1 WHERE space=$2 AND category=$3 AND slug=$4",
    ))
    .bind(file_mtime)
    .bind(space)
    .bind(category)
    .bind(slug)
    .execute(conn)
    .await?;
    ensure!(
        updated.rows_affected() == 1,
        "Post disappeared during source write"
    );
    Ok(())
}

pub async fn delete(pool: &Pool, space: &str, category: &str, slug: &str) -> Result<()> {
    remove(pool, space, category, slug, ReferenceState::Deleted).await
}
pub async fn trash(pool: &Pool, space: &str, category: &str, slug: &str) -> Result<()> {
    remove(pool, space, category, slug, ReferenceState::Trashed).await
}
async fn remove(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: &str,
    state: ReferenceState,
) -> Result<()> {
    let mut tx = references::begin_write(pool).await?;
    remove_in(&mut tx, space, category, slug, state).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn remove_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
    slug: &str,
    state: ReferenceState,
) -> Result<()> {
    super::managed::guard_legacy_in(conn, space, category, slug).await?;
    remove_row_in(conn, space, category, slug, state).await
}

pub(crate) async fn remove_row_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
    slug: &str,
    state: ReferenceState,
) -> Result<()> {
    if let Some(record) = references::owned(
        &mut *conn,
        "post",
        space,
        category,
        slug,
        ReferenceState::Active,
    )
    .await?
    {
        references::set_state(&mut *conn, &record.key, state).await?;
        if matches!(state, ReferenceState::Trashed) {
            save_trashed_author_in(&mut *conn, &record.key, space, category, slug).await?;
        }
    }
    sqlx::query(sq(
        "DELETE FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Keep the author of the post row at this address, who set its time, when one
/// of them lost access and whether it is a draft under the post's reference key,
/// replacing what was kept for that key before, so a restore from the trash can
/// give all back.
async fn save_trashed_author_in(
    conn: &mut Connection,
    key: &str,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<()> {
    forget_trashed_author_in(&mut *conn, key).await?;
    sqlx::query(sq(
        "INSERT INTO trashed_post_authors (reference_key, author_id, access_lost_at, scheduled_by, draft) SELECT $1, author_id, access_lost_at, scheduled_by, draft FROM posts WHERE space=$2 AND category=$3 AND slug=$4 AND (author_id IS NOT NULL OR access_lost_at IS NOT NULL OR scheduled_by IS NOT NULL)",
    ))
    .bind(key)
    .bind(space)
    .bind(category)
    .bind(slug)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// What the trash keeps of a post row besides the file.
#[derive(Default, sqlx::FromRow)]
struct TrashedAuthor {
    author_id: Option<i64>,
    access_lost_at: Option<i64>,
    scheduled_by: Option<i64>,
    /// Empty for a post trashed before the trash kept it.
    draft: Option<bool>,
}

/// Take what [`save_trashed_author_in`] kept for this reference key, removing
/// the kept row.
async fn take_trashed_author_in(conn: &mut Connection, key: &str) -> Result<TrashedAuthor> {
    let kept = sqlx::query_as(sq(
        "DELETE FROM trashed_post_authors WHERE reference_key=$1 RETURNING author_id, access_lost_at, scheduled_by, draft",
    ))
    .bind(key)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(kept.unwrap_or_default())
}

/// Drop the author kept for a trashed post whose reference leaves the
/// trash without a restore.
pub(crate) async fn forget_trashed_author_in(conn: &mut Connection, key: &str) -> Result<()> {
    sqlx::query(sq(
        "DELETE FROM trashed_post_authors WHERE reference_key=$1",
    ))
    .bind(key)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

pub async fn restore(pool: &Pool, row: &PostRow) -> Result<()> {
    let mut tx = references::begin_write(pool).await?;
    restore_in(&mut tx, row).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn restore_in(conn: &mut Connection, row: &PostRow) -> Result<()> {
    super::managed::guard_legacy_in(conn, &row.space, &row.category, &row.slug).await?;
    restore_row_in(conn, row, row.draft).await
}

/// [`restore_in`] under an administrator's authorized write, opened with
/// [`crate::authorized::begin_content`]. `was_draft` is the draft state in the
/// trashed file, which `row` may have changed.
pub async fn restore_authorized(
    write: &mut crate::authorized::Authorized,
    row: &PostRow,
    was_draft: bool,
) -> Result<()> {
    let conn = write.tx();
    super::managed::guard_legacy_in(conn, &row.space, &row.category, &row.slug).await?;
    restore_row_in(conn, row, was_draft).await
}

/// [`relocate_in`] under an administrator's authorized write, opened with
/// [`crate::authorized::begin_content`].
pub async fn relocate_authorized(
    write: &mut crate::authorized::Authorized,
    space: &str,
    category: &str,
    slug: &str,
    row: &PostRow,
) -> Result<()> {
    relocate_in(write.tx(), space, category, slug, row).await
}

/// [`forget_trashed_in`] under an administrator's authorized write, opened
/// with [`crate::authorized::begin_content`].
pub async fn forget_trashed_authorized(
    write: &mut crate::authorized::Authorized,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<()> {
    forget_trashed_in(write.tx(), space, category, slug).await
}

/// [`update_file_mtime_in`] under an authorized write.
pub async fn update_file_mtime_authorized(
    write: &mut crate::authorized::Authorized,
    space: &str,
    category: &str,
    slug: &str,
    file_mtime: i64,
) -> Result<()> {
    update_file_mtime_in(write.tx(), space, category, slug, file_mtime).await
}

/// Put `row` back into the index with what the trash kept of it. `was_draft` is
/// the draft state in the trashed file.
pub(crate) async fn restore_row_in(
    conn: &mut Connection,
    row: &PostRow,
    was_draft: bool,
) -> Result<()> {
    let exists: i64 = sqlx::query_scalar(sq(
        "SELECT COUNT(*) FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(&row.space)
    .bind(&row.category)
    .bind(&row.slug)
    .fetch_one(&mut *conn)
    .await?;
    ensure!(exists == 0, "A post already occupies the restore path");
    let mut saved = TrashedAuthor::default();
    if let Some(record) = references::owned(
        &mut *conn,
        "post",
        &row.space,
        &row.category,
        &row.slug,
        ReferenceState::Trashed,
    )
    .await?
    {
        references::set_state(&mut *conn, &record.key, ReferenceState::Active).await?;
        saved = take_trashed_author_in(&mut *conn, &record.key).await?;
    }
    // Nobody knew whether this post was a draft, so it was marked like a
    // scheduled one. Its file says it is an ordinary draft.
    if saved.draft.is_none() && was_draft {
        saved.access_lost_at = None;
    }
    // The upgrade named the author without knowing whether the post has a time.
    if row.draft || row.publish_at.as_deref().unwrap_or_default().is_empty() {
        saved.scheduled_by = None;
    }
    let row = PostRow {
        author_id: row.author_id.or(saved.author_id),
        ..row.clone()
    };
    upsert_index_in(&mut *conn, &row).await?;
    if saved.access_lost_at.is_some() || saved.scheduled_by.is_some() {
        sqlx::query(sq(
            "UPDATE posts SET access_lost_at=$1,scheduled_by=$2 WHERE space=$3 AND category=$4 AND slug=$5",
        ))
        .bind(saved.access_lost_at)
        .bind(saved.scheduled_by)
        .bind(&row.space)
        .bind(&row.category)
        .bind(&row.slug)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

pub async fn forget_trashed_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<()> {
    super::managed::guard_legacy_in(conn, space, category, slug).await?;
    forget_trashed_row_in(conn, space, category, slug).await
}

pub(crate) async fn forget_trashed_row_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<()> {
    if let Some(record) = references::owned(
        &mut *conn,
        "post",
        space,
        category,
        slug,
        ReferenceState::Trashed,
    )
    .await?
    {
        references::set_state(&mut *conn, &record.key, ReferenceState::Deleted).await?;
        forget_trashed_author_in(&mut *conn, &record.key).await?;
    }
    let replacement: i64 = sqlx::query_scalar(sq(
        "SELECT COUNT(*) FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .fetch_one(&mut *conn)
    .await?;
    if replacement == 0 {
        sqlx::query(sq("UPDATE posts SET parent_category=NULL,parent_slug=NULL WHERE space=$1 AND parent_category=$2 AND parent_slug=$3"))
            .bind(space).bind(category).bind(slug).execute(conn).await?;
    }
    Ok(())
}

/// Relocate the row rather than delete/reinsert it, preserving access identity and shares.
pub async fn relocate(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: &str,
    row: &PostRow,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    relocate_in(&mut tx, space, category, slug, row).await?;
    tx.commit().await?;
    Ok(())
}

/// Caller holds `content_references::begin_write` until its source change succeeds.
pub async fn relocate_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
    slug: &str,
    row: &PostRow,
) -> Result<()> {
    let record = crate::posts::managed::managed_at_in(conn, space, category, slug).await?;
    let target =
        crate::posts::managed::managed_at_in(conn, &row.space, &row.category, &row.slug).await?;
    if target.is_some() && target != record {
        return Err(anyhow::Error::new(
            crate::post_documents::DocumentError::AddressInUse,
        ));
    }
    if row.space != space || row.category != category || row.slug != slug {
        let occupied: i64 = sqlx::query_scalar(sq(
            "SELECT COUNT(*) FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
        ))
        .bind(&row.space)
        .bind(&row.category)
        .bind(&row.slug)
        .fetch_one(&mut *conn)
        .await?;
        if occupied != 0 {
            return Err(anyhow::Error::new(DocumentError::AddressInUse));
        }
    }
    crate::posts::managed::carry_record_in(
        conn,
        &crate::post_documents::PostLocation {
            space: space.into(),
            category: category.into(),
            slug: slug.into(),
        },
        &crate::post_documents::PostLocation {
            space: row.space.clone(),
            category: row.category.clone(),
            slug: row.slug.clone(),
        },
    )
    .await
    .map_err(anyhow::Error::new)?;
    relocate_row_in(conn, space, category, slug, row).await
}

pub(crate) async fn relocate_row_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
    slug: &str,
    row: &PostRow,
) -> Result<()> {
    references::ensure_owned(&mut *conn, "post", space, category, slug).await?;
    let record = references::owned(
        &mut *conn,
        "post",
        space,
        category,
        slug,
        ReferenceState::Active,
    )
    .await?;
    let result = sqlx::query(sq(
        "UPDATE posts SET space=$1,category=$2,slug=$3,history_start_oid=NULL WHERE space=$4 AND category=$5 AND slug=$6",
    ))
    .bind(&row.space)
    .bind(&row.category)
    .bind(&row.slug)
    .bind(space)
    .bind(category)
    .bind(slug)
    .execute(&mut *conn)
    .await?;
    ensure!(result.rows_affected() == 1, "Post no longer exists");
    if let Some(record) = record {
        let owner = references::at_address(&mut *conn, "space", "", "", &row.space)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;
        references::rekey(
            &mut *conn,
            &record.key,
            &owner.key,
            &row.category,
            &row.slug,
        )
        .await?;
    }
    // Identity rows are authored history, not foreign-key-cascaded records.
    sqlx::query(sq("UPDATE post_contributors SET space=$1,category=$2,slug=$3 WHERE space=$4 AND category=$5 AND slug=$6"))
        .bind(&row.space).bind(&row.category).bind(&row.slug).bind(space).bind(category).bind(slug).execute(&mut *conn).await?;
    if space == row.space {
        sqlx::query(sq("UPDATE posts SET parent_category=$1,parent_slug=$2 WHERE space=$3 AND parent_category=$4 AND parent_slug=$5"))
            .bind(&row.category).bind(&row.slug).bind(space).bind(category).bind(slug).execute(&mut *conn).await?;
    }
    upsert_index_in(conn, row).await?;
    Ok(())
}

pub async fn rename_category(pool: &Pool, space: &str, old: &str, new: &str) -> Result<u64> {
    let mut tx = pool.begin().await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let changed = rename_category_in(&mut tx, space, old, new).await?;
    tx.commit().await?;
    Ok(changed)
}
pub(crate) async fn rename_category_in(
    conn: &mut Connection,
    space: &str,
    old: &str,
    new: &str,
) -> Result<u64, sqlx::Error> {
    super::managed::guard_category_in(conn, space, old).await?;
    super::managed::carry_category_records_in(conn, space, old, new)
        .await
        .map_err(|error| match error {
            DocumentError::PublishingInProgress => sqlx::Error::Protocol(
                "A post in this category is being published. Try again in a moment.".into(),
            ),
            DocumentError::AddressInUse => {
                sqlx::Error::Protocol("A post already exists at one of the new addresses".into())
            }
            DocumentError::Storage(error) => match error.downcast::<sqlx::Error>() {
                Ok(error) => error,
                Err(error) => sqlx::Error::Decode(error.into()),
            },
            other => sqlx::Error::Decode(anyhow::Error::new(other).into()),
        })?;
    let result = sqlx::query(sq(
        "UPDATE posts SET category=$1,history_start_oid=NULL WHERE space=$2 AND category=$3",
    ))
    .bind(new)
    .bind(space)
    .bind(old)
    .execute(&mut *conn)
    .await?;
    sqlx::query(sq(
        "UPDATE posts SET parent_category=$1 WHERE space=$2 AND parent_category=$3",
    ))
    .bind(new)
    .bind(space)
    .bind(old)
    .execute(&mut *conn)
    .await?;
    sqlx::query(sq(
        "UPDATE post_contributors SET category=$1 WHERE space=$2 AND category=$3",
    ))
    .bind(new)
    .bind(space)
    .bind(old)
    .execute(&mut *conn)
    .await?;
    if let Some(owner) = references::at_address(&mut *conn, "space", "", "", space).await? {
        sqlx::query(sq("UPDATE content_references SET category=$1 WHERE owner_key=$2 AND kind='post' AND category=$3 AND state=0"))
            .bind(new).bind(owner.key).bind(old).execute(conn).await?;
    }
    Ok(result.rows_affected())
}

pub async fn move_category_posts(
    pool: &Pool,
    from_space: &str,
    from_cat: &str,
    to_space: &str,
    to_cat: &str,
) -> Result<u64> {
    let mut tx = pool.begin().await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    super::managed::guard_category_in(&mut tx, from_space, from_cat).await?;
    if from_space != to_space
        && super::managed::category_has_heads_in(&mut tx, from_space, from_cat).await?
    {
        return Err(anyhow::Error::new(DocumentError::CrossSpaceMove));
    }
    if from_space == to_space {
        super::managed::carry_category_records_in(&mut tx, from_space, from_cat, to_cat)
            .await
            .map_err(anyhow::Error::new)?;
    }
    if from_space != to_space
        && references::at_address(&mut *tx, "space", "", "", from_space)
            .await?
            .is_some()
    {
        let target = references::at_address(&mut *tx, "space", "", "", to_space)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;
        let keys:Vec<String>=sqlx::query_scalar(sq("SELECT r.key FROM content_references r JOIN content_references owner ON owner.key=r.owner_key WHERE owner.kind='space' AND owner.slug=$1 AND owner.state=0 AND r.kind='post' AND r.category=$2 AND r.state=0"))
            .bind(from_space).bind(from_cat).fetch_all(&mut *tx).await?;
        for key in keys {
            crate::content_dependencies::guard_move(&mut tx, &key, &target.key).await?;
        }
    }
    let result = sqlx::query(sq(
        "UPDATE posts SET space=$1,category=$2,history_start_oid=NULL WHERE space=$3 AND category=$4",
    ))
    .bind(to_space)
    .bind(to_cat)
    .bind(from_space)
    .bind(from_cat)
    .execute(&mut *tx)
    .await?;
    if let Some(source) = references::at_address(&mut *tx, "space", "", "", from_space).await? {
        let target = references::ensure(&mut tx, "space", "", "", to_space).await?;
        sqlx::query(sq("UPDATE content_references SET owner_key=$1,category=$2 WHERE owner_key=$3 AND category=$4 AND kind='post' AND state=0"))
            .bind(target.key).bind(to_cat).bind(source.key).bind(from_cat).execute(&mut *tx).await?;
    }
    sqlx::query(sq(
        "UPDATE post_contributors SET space=$1,category=$2 WHERE space=$3 AND category=$4",
    ))
    .bind(to_space)
    .bind(to_cat)
    .bind(from_space)
    .bind(from_cat)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(result.rows_affected())
}

pub async fn upsert_in(conn: &mut Connection, row: &PostRow) -> Result<()> {
    super::managed::guard_legacy_in(conn, &row.space, &row.category, &row.slug).await?;
    upsert_index_in(conn, row).await
}

pub(crate) async fn upsert_index_in(conn: &mut Connection, row: &PostRow) -> Result<()> {
    let tags: Vec<String> = serde_json::from_str(&row.tags).context("Invalid post tags")?;
    #[cfg(feature = "sqlite")]
    let tags = serde_json::to_string(&tags)?;
    let scheduled =
        sakka_content::content::publish_at::hidden_by_publish_at(row.publish_at.as_deref());
    if (row.draft || !row.visibility.is_readable_without_grant() || scheduled)
        && let Some(reference) = references::owned(
            &mut *conn,
            "post",
            &row.space,
            &row.category,
            &row.slug,
            ReferenceState::Active,
        )
        .await?
    {
        crate::content_dependencies::guard_delete(conn, &reference.key).await?;
    }
    // Use ON CONFLICT DO UPDATE (not INSERT OR REPLACE) so that the AFTER UPDATE
    // trigger fires on existing rows, keeping the FTS5 index in sync.
    // INSERT OR REPLACE fires a DELETE + INSERT internally, but SQLite suppresses
    // AFTER DELETE triggers during REPLACE conflict resolution unless
    // recursive_triggers is enabled — causing stale FTS entries.
    //
    // author_id is included in INSERT but intentionally excluded from the
    // ON CONFLICT UPDATE clause — the original author must be preserved on edits.
    //
    // access_lost_at blocks one publication time and scheduled_by names who set
    // it, so a new time clears both. A draft waits for no time and names nobody.
    let (date_sort_seconds, date_sort_nanos) = sakka_content::publication_date::sort_key(&row.date);
    sqlx::query(
        crate::sq("INSERT INTO posts
         (space, category, slug, title, date, summary, draft, sticky,
          visibility, publish_at, content_type, parent_category, parent_slug, tags, file_mtime, author_id, license, cover,
          date_sort_seconds, date_sort_nanos)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20)
         ON CONFLICT(space, category, slug) DO UPDATE SET
           title           = excluded.title,
           date            = excluded.date,
           date_sort_seconds = excluded.date_sort_seconds,
           date_sort_nanos = excluded.date_sort_nanos,
           summary         = excluded.summary,
           draft           = excluded.draft,
           sticky          = excluded.sticky,
           visibility      = excluded.visibility,
           access_lost_at  = CASE WHEN COALESCE(posts.publish_at,'') = COALESCE(excluded.publish_at,'')
                                  THEN posts.access_lost_at ELSE NULL END,
           scheduled_by    = CASE WHEN COALESCE(posts.publish_at,'') = COALESCE(excluded.publish_at,'')
                                       AND NOT excluded.draft
                                  THEN posts.scheduled_by ELSE NULL END,
           publish_at      = excluded.publish_at,
           content_type    = excluded.content_type,
           parent_category = excluded.parent_category,
           parent_slug     = excluded.parent_slug,
           tags            = excluded.tags,
           file_mtime      = excluded.file_mtime,
           license         = excluded.license,
           cover           = excluded.cover"),
    )
    .bind(&row.space)
    .bind(&row.category)
    .bind(&row.slug)
    .bind(&row.title)
    .bind(sakka_content::publication_date::index_value(&row.date))
    .bind(&row.summary)
    .bind(row.draft)
    .bind(row.sticky)
    .bind(row.visibility.as_str())
    .bind(&row.publish_at)
    .bind(&row.content_type)
    .bind(&row.parent_category)
    .bind(&row.parent_slug)
    .bind(tags)
    .bind(row.file_mtime)
    .bind(row.author_id)
    .bind(&row.license)
    .bind(&row.cover)
    .bind(date_sort_seconds)
    .bind(date_sort_nanos as i32)
    .execute(&mut *conn)
    .await?;

    references::ensure_owned(conn, "post", &row.space, &row.category, &row.slug).await?;
    Ok(())
}
