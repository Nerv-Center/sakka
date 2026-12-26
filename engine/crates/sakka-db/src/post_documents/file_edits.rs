//! Turns outside file edits and removals into the recorded post's live copy.
//! It never edits a draft that has unpublished changes and performs no file I/O.
//!
//! A post that was taken off the site stays off it, whatever its file says: an
//! outside edit is recorded as a draft, and only a publication makes the post
//! public again. This holds from the withdrawal on, also when its build fails
//! and when the file is removed and written again.
use crate::post_documents::first_save::unsupported_source_reason;
use crate::post_documents::storage::{
    self, HEAD_COLUMNS, Head, Tx, allocate_revision_in, insert_revision_at, publish_hash,
};
use crate::post_documents::{
    DocumentError, NewVersion, PostLocation, VersionOrigin, slots, source_hash, versions,
};
use crate::publications::posts::{currently_public, publicly_readable, unpublished_form};
use crate::{Pool, begin_write, sq};
use sakka_content::content::{
    published_inputs::PublishedPostInput, source_envelope::SourceEnvelope,
    table_sources::BindingResolution,
};
use std::collections::BTreeSet;

/// Distinguishes disk reconciliation from an explicit API edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileEditSource {
    /// The file watcher read these bytes from disk; they may be this server's own export.
    Watcher,
    /// A person sent these bytes through the API.
    Request,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileEditOutcome {
    NoRecord,
    Unchanged,
    Ignored(String),
    Recorded { version: i64, draft_followed: bool },
    Removed { version: i64 },
}

/// A live post's address, its live copy's source hash and whether its file was removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveFile {
    pub location: PostLocation,
    pub source_hash: String,
    pub file_removed: bool,
}

pub async fn live_files(pool: &Pool) -> Result<Vec<LiveFile>, DocumentError> {
    let rows: Vec<(String, String, String, String, bool)> = sqlx::query_as(
        "SELECT s.space,s.category,s.slug,v.source_hash,h.file_removed FROM post_published_sources s JOIN post_document_heads h ON h.post_id=s.post_id JOIN post_document_versions v ON v.post_id=h.post_id AND v.version=h.live_version WHERE h.deleted_at IS NULL AND h.live_version IS NOT NULL ORDER BY s.space,s.category,s.slug",
    ).fetch_all(pool).await?;
    Ok(rows
        .into_iter()
        .map(
            |(space, category, slug, source_hash, file_removed)| LiveFile {
                location: PostLocation {
                    space,
                    category,
                    slug,
                },
                source_hash,
                file_removed,
            },
        )
        .collect())
}

pub async fn removed_file_ids(pool: &Pool) -> Result<BTreeSet<String>, DocumentError> {
    Ok(sqlx::query_scalar::<_, String>(
        "SELECT post_id FROM post_document_heads WHERE deleted_at IS NULL AND file_removed=TRUE",
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .collect())
}

/// The file of a post that was taken off the site, as far as the site knows it:
/// the current address of the post and its live copy's source hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithdrawnFile {
    pub location: PostLocation,
    pub source_hash: String,
}

impl WithdrawnFile {
    /// Whether the site has the text `raw` of the file: it is the live copy, or
    /// the outside edit that the live copy was recorded from.
    pub fn is_recorded(&self, raw: &str) -> bool {
        source_hash(raw) == self.source_hash || is_drafted_as(raw, &self.source_hash)
    }
}

/// Whether the live copy with the hash `live` is what an outside edit of a
/// withdrawn post, or an unpublish, makes of the text `raw`.
pub(crate) fn is_drafted_as(raw: &str, live: &str) -> bool {
    let Ok(text) = SourceEnvelope::parse(raw.to_owned()) else {
        return false;
    };
    [as_draft(raw.to_owned()), unpublished_form(&text)]
        .iter()
        .flatten()
        .any(|draft| source_hash(draft.raw()) == live)
}

/// The files of posts that were taken off the site and whose live copy no build
/// has replaced. The exports of earlier builds can name another address or an
/// older text. A deleted post is included until its removal is over.
pub async fn withdrawn_files(pool: &Pool) -> Result<Vec<WithdrawnFile>, DocumentError> {
    let rows: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT COALESCE(s.space,h.space),COALESCE(s.category,h.category),COALESCE(s.slug,h.slug),COALESCE(v.source_hash,b.source_hash) FROM post_public_retirements t JOIN post_document_heads h ON h.post_id=t.post_id LEFT JOIN post_published_sources s ON s.post_id=h.post_id LEFT JOIN post_document_versions v ON v.post_id=h.post_id AND v.version=h.live_version LEFT JOIN post_document_revisions b ON b.post_id=h.post_id AND b.revision=h.legacy_baseline_revision WHERE COALESCE(v.source_hash,b.source_hash) IS NOT NULL AND (h.deleted_at IS NULL OR EXISTS(SELECT 1 FROM publication_operations o JOIN post_publication_resources r ON r.id=o.resource_id WHERE o.resource_kind='post' AND r.post_id=h.post_id AND o.status IN ('queued','building')))",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(space, category, slug, source_hash)| WithdrawnFile {
            location: PostLocation {
                space,
                category,
                slug,
            },
            source_hash,
        })
        .collect())
}

async fn find_head(
    tx: &mut Tx<'_>,
    location: &PostLocation,
) -> Result<Option<Head>, DocumentError> {
    let id: Option<String> = sqlx::query_scalar(sq(
        "SELECT h.post_id FROM post_published_sources s JOIN post_document_heads h ON h.post_id=s.post_id WHERE s.space=$1 AND s.category=$2 AND s.slug=$3 AND h.deleted_at IS NULL AND h.live_version IS NOT NULL",
    )).bind(&location.space).bind(&location.category).bind(&location.slug).fetch_optional(&mut **tx).await?;
    match id {
        Some(id) => Ok(Some(
            sqlx::query_as(sq(&format!(
                "SELECT {HEAD_COLUMNS} FROM post_document_heads WHERE post_id=$1"
            )))
            .bind(id)
            .fetch_one(&mut **tx)
            .await?,
        )),
        None => Ok(None),
    }
}

pub async fn record_file_edit(
    pool: &Pool,
    location: &PostLocation,
    raw: &str,
    editor: Option<i64>,
) -> Result<FileEditOutcome, DocumentError> {
    let mut tx = begin_write(pool).await?;
    let outcome = record_file_edit_in(
        &mut tx,
        location,
        raw,
        editor,
        sakka_content::dates::now_seconds(),
        FileEditSource::Watcher,
    )
    .await?;
    tx.commit().await?;
    Ok(outcome)
}

pub async fn record_file_removal(
    pool: &Pool,
    location: &PostLocation,
) -> Result<FileEditOutcome, DocumentError> {
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let outcome =
        record_file_removal_in(&mut tx, location, sakka_content::dates::now_seconds()).await?;
    tx.commit().await?;
    Ok(outcome)
}

pub async fn record_file_edit_in(
    tx: &mut Tx<'_>,
    location: &PostLocation,
    raw: &str,
    editor: Option<i64>,
    now: i64,
    source: FileEditSource,
) -> Result<FileEditOutcome, DocumentError> {
    crate::sidebars::lock_queue(tx).await?;
    let Some(head) = find_head(tx, location).await? else {
        return Ok(FileEditOutcome::NoRecord);
    };
    let post = &head.post_id;
    if source == FileEditSource::Request {
        if publishing_in(tx, post).await? {
            return Err(DocumentError::PublishingInProgress);
        }
        // The build that was to replace the live copy failed.
        if is_withdrawn_in(tx, post).await? {
            return Err(DocumentError::Withdrawn);
        }
    }
    let (live_raw, live_source, live_hash): (String, String, String) = sqlx::query_as(sq(
        "SELECT v.raw_post,v.source_hash,v.publish_hash FROM post_document_versions v JOIN post_document_heads h ON h.post_id=v.post_id AND h.live_version=v.version WHERE h.post_id=$1",
    )).bind(post).fetch_one(&mut **tx).await?;
    let hash = storage::hash(raw.as_bytes());
    if hash == live_source {
        return Ok(FileEditOutcome::Unchanged);
    }
    let pending: Vec<String> = sqlx::query_scalar(sq(
        "SELECT o.snapshot_json FROM publication_operations o JOIN post_publication_resources r ON r.id=o.resource_id WHERE o.resource_kind='post' AND r.post_id=$1 AND o.status IN ('queued','building')",
    )).bind(post).fetch_all(&mut **tx).await?;
    for json in pending {
        let value: serde_json::Value =
            serde_json::from_str(&json).map_err(|e| DocumentError::Storage(e.into()))?;
        if value.get("kind").is_some() {
            continue;
        }
        let input: PublishedPostInput =
            serde_json::from_value(value).map_err(|e| DocumentError::Storage(e.into()))?;
        if hash == storage::hash(input.envelope.raw().as_bytes()) {
            return Ok(FileEditOutcome::Unchanged);
        }
    }
    if source == FileEditSource::Watcher
        && crate::post_exports::contains_source_in(tx, post, raw)
            .await
            .map_err(DocumentError::Storage)?
    {
        return Ok(FileEditOutcome::Unchanged);
    }

    let envelope = match SourceEnvelope::parse(raw.to_owned()) {
        Ok(envelope) => envelope,
        Err(error) => {
            return Ok(FileEditOutcome::Ignored(unsupported_source_reason(
                error,
                raw.len(),
            )));
        }
    };
    let live = SourceEnvelope::parse(live_raw)?;
    let linked = |source: &SourceEnvelope| {
        source
            .draft()
            .table_sources
            .into_iter()
            .filter(|binding| binding.resolution == BindingResolution::Linked)
            .collect::<Vec<_>>()
    };
    if linked(&envelope) != linked(&live) {
        return Ok(FileEditOutcome::Ignored(
            "Linked tables can only be changed in the editor".into(),
        ));
    }
    if let Err(error) =
        PublishedPostInput::new(post.clone(), "1".into(), location.clone(), envelope.clone())
    {
        return Ok(FileEditOutcome::Ignored(error.to_string()));
    }
    let is_withdrawn = is_withdrawn_in(tx, post).await?;
    // The file keeps its own text until a build removes or replaces it.
    if is_withdrawn && is_drafted_as(raw, &live_source) {
        return Ok(FileEditOutcome::Unchanged);
    }
    let envelope = if is_withdrawn {
        as_draft(raw.to_owned())?
    } else {
        envelope
    };
    let was_public = currently_public(tx, post).await?;
    let draft_hash = match &head.draft_publish_hash {
        Some(hash) => hash.clone(),
        None => publish_hash(&storage::envelope_at(tx, post, head.draft_revision).await?)?,
    };
    let draft_followed = draft_hash == live_hash && head.location() == *location;
    let rev = allocate_revision_in(tx, post).await?;
    insert_revision_at(tx, post, location, rev, &envelope, editor.unwrap_or(0), now).await?;
    let input = PublishedPostInput::new(post.clone(), rev.to_string(), location.clone(), envelope)?;
    store_source_in(tx, &input, rev, false).await?;
    let version = versions::record_version_in(
        tx,
        NewVersion {
            post,
            revision: rev,
            raw: input.envelope.raw(),
            origin: VersionOrigin::File,
            draft: input.envelope.metadata().draft,
            note: None,
            by: editor,
            now,
            moves_base: draft_followed,
        },
    )
    .await?;
    if draft_followed {
        slots::add_server_slot_in(tx, post, rev, false, editor, now).await?;
        sqlx::query(sq("UPDATE post_document_heads SET draft_revision=$1,draft_publish_hash=$2 WHERE post_id=$3"))
            .bind(rev).bind(publish_hash(&input.envelope)?).bind(post).execute(&mut **tx).await?;
        storage::capture_draft_in(tx, post, rev, &input.envelope, now).await?;
    }
    index_in(tx, &input).await?;
    if was_public && !publicly_readable(&input.envelope.frontmatter()?) {
        crate::build_revision::mark_privacy_change_in(tx).await?;
    }
    Ok(FileEditOutcome::Recorded {
        version,
        draft_followed,
    })
}

/// Whether the post was taken off the site and no build has replaced its live
/// copy yet.
pub async fn is_withdrawn_in(
    conn: &mut crate::content_references::Connection,
    post: &str,
) -> Result<bool, DocumentError> {
    let rows: i64 = sqlx::query_scalar(sq(
        "SELECT COUNT(*) FROM post_public_retirements WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(conn)
    .await?;
    Ok(rows != 0)
}

/// Whether a publication of the post is queued or being built.
pub async fn publishing_in(
    conn: &mut crate::content_references::Connection,
    post: &str,
) -> Result<bool, DocumentError> {
    let pending: i64 = sqlx::query_scalar(sq(
        "SELECT COUNT(*) FROM publication_operations o JOIN post_publication_resources r ON r.id=o.resource_id WHERE o.resource_kind='post' AND r.post_id=$1 AND o.status IN ('queued','building')",
    )).bind(post).fetch_one(conn).await?;
    Ok(pending != 0)
}

pub(crate) async fn record_file_removal_in(
    tx: &mut Tx<'_>,
    location: &PostLocation,
    now: i64,
) -> Result<FileEditOutcome, DocumentError> {
    let Some(head) = find_head(tx, location).await? else {
        return Ok(FileEditOutcome::NoRecord);
    };
    let post = &head.post_id;
    if head.file_removed {
        return Ok(FileEditOutcome::Unchanged);
    }
    if publishing_in(tx, post).await? {
        return Ok(FileEditOutcome::Unchanged);
    }
    let removed = as_draft(live_text_in(tx, post).await?)?;
    let version = withdraw_in(tx, post, location, removed, true, now).await?;
    Ok(FileEditOutcome::Removed { version })
}

/// Make the live copy of the post at `location` a draft, because its
/// publication time does not publish it. The time stays in the text, so the
/// post keeps the record of its refusal. The working draft stays as it is.
/// Returns `false` and changes nothing while the post has a publication in
/// progress, or while no build has exported its live copy: the next export
/// would take its file for an outside edit.
pub(crate) async fn withdraw_refused_in(
    tx: &mut Tx<'_>,
    location: &PostLocation,
    now: i64,
) -> Result<bool, DocumentError> {
    let Some(head) = find_head(tx, location).await? else {
        return Ok(false);
    };
    let post = &head.post_id;
    if publishing_in(tx, post).await? {
        return Ok(false);
    }
    let raw = live_text_in(tx, post).await?;
    if !crate::post_exports::contains_source_in(tx, post, &raw)
        .await
        .map_err(DocumentError::Storage)?
    {
        return Ok(false);
    }
    withdraw_in(tx, post, location, as_draft(raw)?, false, now).await?;
    Ok(true)
}

/// The live text `raw` with `draft = true`.
fn as_draft(raw: String) -> Result<SourceEnvelope, DocumentError> {
    let live = SourceEnvelope::parse(raw)?;
    let mut draft = live.draft();
    draft.metadata.draft = true;
    Ok(live.apply(&draft)?)
}

async fn live_text_in(tx: &mut Tx<'_>, post: &str) -> Result<String, DocumentError> {
    Ok(sqlx::query_scalar(sq(
        "SELECT v.raw_post FROM post_document_versions v JOIN post_document_heads h ON h.post_id=v.post_id AND h.live_version=v.version WHERE h.post_id=$1",
    )).bind(post).fetch_one(&mut **tx).await?)
}

/// Record the draft `envelope` as the live copy, by no account.
async fn withdraw_in(
    tx: &mut Tx<'_>,
    post: &str,
    location: &PostLocation,
    envelope: SourceEnvelope,
    file_removed: bool,
    now: i64,
) -> Result<i64, DocumentError> {
    let was_public = currently_public(tx, post).await?;
    let rev = allocate_revision_in(tx, post).await?;
    insert_revision_at(tx, post, location, rev, &envelope, 0, now).await?;
    let input =
        PublishedPostInput::new(post.to_owned(), rev.to_string(), location.clone(), envelope)?;
    store_source_in(tx, &input, rev, file_removed).await?;
    let version = versions::record_version_in(
        tx,
        NewVersion {
            post,
            revision: rev,
            raw: input.envelope.raw(),
            origin: VersionOrigin::Unpublish,
            draft: true,
            note: None,
            by: None,
            now,
            moves_base: !file_removed,
        },
    )
    .await?;
    index_in(tx, &input).await?;
    if was_public {
        crate::build_revision::mark_privacy_change_in(tx).await?;
    }
    Ok(version)
}

async fn store_source_in(
    tx: &mut Tx<'_>,
    input: &PublishedPostInput,
    revision: i64,
    removed: bool,
) -> Result<(), DocumentError> {
    let json = serde_json::to_string(input).map_err(|e| DocumentError::Storage(e.into()))?;
    sqlx::query(sq("INSERT INTO post_published_sources(post_id,revision,input_json,operation_id,generation,space,category,slug) VALUES($1,$2,$3,NULL,NULL,$4,$5,$6) ON CONFLICT(post_id) DO UPDATE SET revision=excluded.revision,input_json=excluded.input_json,operation_id=excluded.operation_id,generation=excluded.generation,space=excluded.space,category=excluded.category,slug=excluded.slug"))
        .bind(&input.post_id).bind(revision).bind(json).bind(&input.location.space).bind(&input.location.category).bind(&input.location.slug).execute(&mut **tx).await?;
    sqlx::query(sq(
        "UPDATE post_document_heads SET published_revision=$1,file_removed=$2 WHERE post_id=$3",
    ))
    .bind(revision)
    .bind(removed)
    .bind(&input.post_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Index the live copy `input`. The retirement of a withdrawn post stays: only a
/// finished publication ends it, so that no text in the file does.
async fn index_in(tx: &mut Tx<'_>, input: &PublishedPostInput) -> Result<(), DocumentError> {
    crate::posts::index_published_in(tx, input)
        .await
        .map_err(|e| match e.downcast_ref::<sqlx::Error>() {
            Some(sqlx::Error::Protocol(reason)) => DocumentError::Invalid(reason.clone()),
            _ => DocumentError::Storage(e),
        })
}
