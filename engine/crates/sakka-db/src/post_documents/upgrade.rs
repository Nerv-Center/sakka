//! A one-time pass that brings documents saved under the earlier rules into the slot,
//! version and file model; safe to run on every start.
//! Each head is upgraded in its own transaction and only where data is missing; a head
//! that cannot be read is reported and left as it is.
//! File checks run in the engine; the functions they call here never touch files.
use crate::post_documents::storage::{self, Head, Tx};
use crate::post_documents::{
    DocumentError, NewVersion, PostLocation, VersionOrigin, addresses, catalog, slots, versions,
};
use crate::{Pool, sq};
use sakka_content::content::{
    published_inputs::PublishedPostInput, source_envelope::SourceEnvelope,
};
use std::collections::HashSet;

const CANDIDATES: &str = "SELECT h.post_id,h.space,h.category,h.slug FROM post_document_heads h WHERE h.post_id>$1 AND (NOT EXISTS(SELECT 1 FROM post_document_draft_slots d WHERE d.post_id=h.post_id) OR h.draft_publish_hash IS NULL OR (h.live_version IS NULL AND (h.published_revision IS NOT NULL OR (h.legacy_baseline_revision IS NOT NULL AND h.deleted_at IS NULL))) OR (h.deleted_at IS NULL AND h.published_revision IS NULL AND h.live_version IS NULL AND h.legacy_baseline_revision IS NULL AND NOT EXISTS(SELECT 1 FROM posts p WHERE p.space=h.space AND p.category=h.category AND p.slug=h.slug))) ORDER BY h.post_id LIMIT 256";

const UNTOUCHED: &str = "h.draft_revision=1 AND h.deleted_at IS NULL AND r.space=h.space AND r.category=h.category AND r.slug=h.slug
AND NOT EXISTS(SELECT 1 FROM post_document_revisions x WHERE x.post_id=h.post_id AND x.revision<>1)
AND NOT EXISTS(SELECT 1 FROM post_publication_resources x WHERE x.post_id=h.post_id)
AND NOT EXISTS(SELECT 1 FROM post_document_schedules x WHERE x.post_id=h.post_id)
AND NOT EXISTS(SELECT 1 FROM post_schedule_requests x WHERE x.post_id=h.post_id)
AND NOT EXISTS(SELECT 1 FROM post_document_creation_receipts x WHERE x.post_id=h.post_id)
AND NOT EXISTS(SELECT 1 FROM post_export_routes x WHERE x.post_id=h.post_id)
AND NOT EXISTS(SELECT 1 FROM table_source_candidates x WHERE x.post_id=h.post_id)
AND NOT EXISTS(SELECT 1 FROM table_source_candidates c JOIN authoring_sessions sess ON sess.owner_id=c.owner_id AND sess.space_slug=c.space_slug AND sess.draft_session_id=c.draft_session_id WHERE sess.adopted_post_id=h.post_id)";

/// One active record, read by the startup check of its post file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordFile {
    pub post_id: String,
    pub location: PostLocation,
    /// Revision 1's source hash while the record is still exactly what opening its file made.
    pub untouched_hash: Option<String>,
    /// `None` without a live copy, or after the post's file was removed.
    pub live_hash: Option<String>,
    pub live_is_legacy: bool,
    /// A publication for this post is queued or building.
    pub publishing: bool,
}

pub async fn record_files(pool: &Pool, after: &str) -> Result<Vec<RecordFile>, DocumentError> {
    let sql = format!(
        "SELECT h.post_id,COALESCE(s.space,h.space),COALESCE(s.category,h.category),COALESCE(s.slug,h.slug),
         CASE WHEN r.post_id IS NOT NULL AND {UNTOUCHED} THEN r.source_hash ELSE NULL END,
         CASE WHEN h.file_removed THEN NULL ELSE v.source_hash END,
         COALESCE(v.origin='legacy',FALSE),
         EXISTS(SELECT 1 FROM publication_operations o JOIN post_publication_resources pr ON pr.id=o.resource_id WHERE o.resource_kind='post' AND pr.post_id=h.post_id AND o.status IN ('queued','building'))
         FROM post_document_heads h
         LEFT JOIN post_document_revisions r ON r.post_id=h.post_id AND r.revision=1
         LEFT JOIN post_published_sources s ON s.post_id=h.post_id
         LEFT JOIN post_document_versions v ON v.post_id=h.post_id AND v.version=h.live_version
         WHERE h.deleted_at IS NULL AND h.post_id>$1 ORDER BY h.post_id LIMIT 256"
    );
    let rows: Vec<(
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        bool,
        bool,
    )> = sqlx::query_as(sq(&sql)).bind(after).fetch_all(pool).await?;
    Ok(rows
        .into_iter()
        .map(
            |(
                post_id,
                space,
                category,
                slug,
                untouched_hash,
                live_hash,
                live_is_legacy,
                publishing,
            )| {
                RecordFile {
                    post_id,
                    location: PostLocation {
                        space,
                        category,
                        slug,
                    },
                    untouched_hash,
                    live_hash,
                    live_is_legacy,
                    publishing,
                }
            },
        )
        .collect())
}

pub async fn is_known_source(
    pool: &Pool,
    post: &str,
    source_hash: &str,
) -> Result<bool, DocumentError> {
    let found: Option<i64> = sqlx::query_scalar(sq(
        "SELECT CAST(1 AS BIGINT) FROM post_document_revisions WHERE post_id=$1 AND source_hash=$2 UNION ALL SELECT CAST(1 AS BIGINT) FROM post_document_versions WHERE post_id=$3 AND source_hash=$4 LIMIT 1",
    ))
    .bind(post).bind(source_hash).bind(post).bind(source_hash).fetch_optional(pool).await?;
    Ok(found.is_some())
}

pub async fn live_source_text(pool: &Pool, post: &str) -> Result<Option<String>, DocumentError> {
    let row: Option<(String, String)> = sqlx::query_as(sq(
        "SELECT v.raw_post,v.source_hash FROM post_document_heads h JOIN post_document_versions v ON v.post_id=h.post_id AND v.version=h.live_version WHERE h.post_id=$1 AND h.deleted_at IS NULL AND h.file_removed=FALSE",
    )).bind(post).fetch_optional(pool).await?;
    let Some((raw, source_hash)) = row else {
        return Ok(None);
    };
    if storage::hash(raw.as_bytes()) != source_hash {
        return Err(DocumentError::Storage(anyhow::anyhow!(
            "Stored source hash mismatch"
        )));
    }
    Ok(Some(raw))
}

pub async fn release_untouched_record(
    pool: &Pool,
    post: &str,
    file_hash: &str,
) -> Result<bool, DocumentError> {
    let mut tx = crate::begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    match storage::read_head(&mut **tx, post, true).await {
        Ok(_) => {}
        Err(DocumentError::Missing) => return Ok(false),
        Err(error) => return Err(error),
    }
    let sql = format!(
        "SELECT r.source_hash FROM post_document_heads h JOIN post_document_revisions r ON r.post_id=h.post_id AND r.revision=1 WHERE h.post_id=$1 AND {UNTOUCHED}"
    );
    let hash: Option<String> = sqlx::query_scalar(sq(&sql))
        .bind(post)
        .fetch_optional(&mut **tx)
        .await?;
    if hash.as_deref() != Some(file_hash) {
        return Ok(false);
    }
    crate::post_documents::retained::delete_record_rows_in(&mut tx, post).await?;
    let changed = sqlx::query(sq("DELETE FROM post_document_heads WHERE post_id=$1 AND draft_revision=1 AND deleted_at IS NULL"))
        .bind(post).execute(&mut **tx).await?;
    if changed.rows_affected() != 1 {
        return Err(DocumentError::Conflict);
    }
    tx.commit().await?;
    Ok(true)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct UpgradeReport {
    pub upgraded: u64,
    pub skipped: Vec<(String, String)>,
}

pub async fn upgrade_documents(pool: &Pool) -> anyhow::Result<UpgradeReport> {
    let mut report = UpgradeReport::default();
    let mut excluded = HashSet::new();
    for catalog::SkippedHead {
        post_id,
        location,
        reason,
    } in catalog::backfill(pool).await?
    {
        excluded.insert(post_id);
        report.skipped.push((location, reason));
    }
    let mut after = String::new();
    loop {
        let candidates: Vec<(String, String, String, String)> = sqlx::query_as(sq(CANDIDATES))
            .bind(&after)
            .fetch_all(pool)
            .await?;
        if candidates.is_empty() {
            return Ok(report);
        }
        for (post, space, category, slug) in candidates {
            after = post.clone();
            if excluded.contains(&post) {
                continue;
            }
            match upgrade_head(pool, &post).await {
                Ok(true) => report.upgraded += 1,
                Ok(false) => {}
                Err(error) if error.is_database_failure() => return Err(error.into()),
                Err(error) => report
                    .skipped
                    .push((format!("{space}/{category}/{slug}"), error.cause())),
            }
        }
    }
}

async fn upgrade_head(pool: &Pool, post: &str) -> Result<bool, DocumentError> {
    let mut tx = crate::begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let mut head = match storage::read_head(&mut **tx, post, true).await {
        Ok(head) => head,
        Err(DocumentError::Missing) => return Ok(false),
        Err(error) => return Err(error),
    };
    let mut wrote = seed_live_version(&mut tx, &mut head).await?;
    wrote |= seed_slots(&mut tx, &head).await?;
    let mut envelope = None;
    if head.draft_publish_hash.is_none() {
        let draft = storage::envelope_at(&mut tx, post, head.draft_revision).await?;
        storage::record_publish_hash_in(&mut tx, &mut head, &draft).await?;
        envelope = Some(draft);
        wrote = true;
    }
    if head.deleted_at.is_none()
        && head.published_revision.is_none()
        && head.live_version.is_none()
        && head.legacy_baseline_revision.is_none()
    {
        let row: Option<i64> = sqlx::query_scalar(sq(
            "SELECT CAST(1 AS BIGINT) FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
        ))
        .bind(&head.space)
        .bind(&head.category)
        .bind(&head.slug)
        .fetch_optional(&mut **tx)
        .await?;
        if row.is_none() {
            let draft = match envelope {
                Some(draft) => draft,
                None => storage::envelope_at(&mut tx, post, head.draft_revision).await?,
            };
            addresses::index_draft_in(&mut tx, &head, &draft).await?;
            wrote = true;
        }
    }
    if wrote {
        tx.commit().await?;
    }
    Ok(wrote)
}

async fn seed_live_version(tx: &mut Tx<'_>, head: &mut Head) -> Result<bool, DocumentError> {
    if head.live_version.is_some() {
        return Ok(false);
    }
    let exists: Option<i64> = sqlx::query_scalar(sq(
        "SELECT CAST(1 AS BIGINT) FROM post_document_versions WHERE post_id=$1 LIMIT 1",
    ))
    .bind(&head.post_id)
    .fetch_optional(&mut **tx)
    .await?;
    if exists.is_some() {
        return Err(DocumentError::Storage(anyhow::anyhow!(
            "Post has versions but no live version"
        )));
    }
    if let Some(revision) = head.published_revision {
        let source: Option<(i64, String, Option<String>)> = sqlx::query_as(sq(
            "SELECT revision,input_json,operation_id FROM post_published_sources WHERE post_id=$1",
        ))
        .bind(&head.post_id)
        .fetch_optional(&mut **tx)
        .await?;
        let (source_revision, json, operation) = source.ok_or_else(|| {
            DocumentError::Storage(anyhow::anyhow!("Published source is missing"))
        })?;
        if source_revision != revision {
            return Err(DocumentError::Storage(anyhow::anyhow!(
                "Published source does not match the published revision"
            )));
        }
        let input = crate::publications::posts::decode(&json)?;
        let (claim, updated_at) = if let Some(operation) = operation {
            let claim: Option<(i64, Option<String>)> = sqlx::query_as(sq(
                "SELECT requested_by,note FROM post_publication_claims WHERE operation_id=$1",
            ))
            .bind(&operation)
            .fetch_optional(&mut **tx)
            .await?;
            let updated_at: Option<i64> = sqlx::query_scalar(sq(
                "SELECT updated_at FROM publication_operations WHERE id=$1 AND status='succeeded'",
            ))
            .bind(&operation)
            .fetch_optional(&mut **tx)
            .await?;
            (claim, updated_at)
        } else {
            (None, None)
        };
        let created_at: i64 = sqlx::query_scalar(sq(
            "SELECT created_at FROM post_document_revisions WHERE post_id=$1 AND revision=$2",
        ))
        .bind(&head.post_id)
        .bind(revision)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(DocumentError::Missing)?;
        let (by, note) = match claim {
            Some((by, note)) => (Some(by), note),
            None => (None, None),
        };
        let draft = input.envelope.metadata().draft;
        let version = versions::record_version_in(
            tx,
            NewVersion {
                post: &head.post_id,
                revision,
                raw: input.envelope.raw(),
                origin: if draft {
                    VersionOrigin::Unpublish
                } else {
                    VersionOrigin::Editor
                },
                draft,
                note: note.as_deref(),
                by,
                now: updated_at.map(|now| now / 1000).unwrap_or(created_at),
                moves_base: true,
            },
        )
        .await?;
        head.live_version = Some(version);
        head.base_version = Some(version);
        return Ok(true);
    }
    if let Some(base) = head
        .legacy_baseline_revision
        .filter(|_| head.deleted_at.is_none())
    {
        let exists: Option<i64> = sqlx::query_scalar(sq(
            "SELECT CAST(1 AS BIGINT) FROM post_published_sources WHERE post_id=$1",
        ))
        .bind(&head.post_id)
        .fetch_optional(&mut **tx)
        .await?;
        if exists.is_some() {
            return Err(DocumentError::Storage(anyhow::anyhow!(
                "Published source already exists"
            )));
        }
        let source: Option<(String, String, String, String, String, i64)> = sqlx::query_as(sq("SELECT raw_post,source_hash,space,category,slug,created_at FROM post_document_revisions WHERE post_id=$1 AND revision=$2"))
            .bind(&head.post_id).bind(base).fetch_optional(&mut **tx).await?;
        let (raw, source_hash, space, category, slug, created_at) =
            source.ok_or(DocumentError::Missing)?;
        let baseline_hash: Option<String> = sqlx::query_scalar(sq(
            "SELECT legacy_baseline_hash FROM post_document_heads WHERE post_id=$1",
        ))
        .bind(&head.post_id)
        .fetch_one(&mut **tx)
        .await?;
        if storage::hash(raw.as_bytes()) != source_hash
            || baseline_hash.as_deref() != Some(source_hash.as_str())
        {
            return Err(DocumentError::Storage(anyhow::anyhow!(
                "Stored source hash mismatch"
            )));
        }
        let envelope = SourceEnvelope::parse(raw.clone())?;
        let location = PostLocation {
            space,
            category,
            slug,
        };
        let input = PublishedPostInput::new(
            head.post_id.clone(),
            base.to_string(),
            location.clone(),
            envelope.clone(),
        )?;
        let json =
            serde_json::to_string(&input).map_err(|error| DocumentError::Storage(error.into()))?;
        sqlx::query(sq("INSERT INTO post_published_sources(post_id,revision,input_json,operation_id,generation,space,category,slug) VALUES($1,$2,$3,NULL,NULL,$4,$5,$6)"))
            .bind(&head.post_id).bind(base).bind(json).bind(&location.space).bind(&location.category).bind(&location.slug).execute(&mut **tx).await?;
        sqlx::query(sq("UPDATE post_document_heads SET published_revision=$1,legacy_baseline_revision=NULL,legacy_baseline_hash=NULL WHERE post_id=$2"))
            .bind(base).bind(&head.post_id).execute(&mut **tx).await?;
        crate::publications::posts::reserve_route(tx, &head.post_id, &location).await?;
        let version = versions::record_version_in(
            tx,
            NewVersion {
                post: &head.post_id,
                revision: base,
                raw: &raw,
                origin: VersionOrigin::Legacy,
                draft: envelope.metadata().draft,
                note: None,
                by: None,
                now: created_at,
                moves_base: true,
            },
        )
        .await?;
        let row: Option<i64> = sqlx::query_scalar(sq(
            "SELECT CAST(1 AS BIGINT) FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
        ))
        .bind(&location.space)
        .bind(&location.category)
        .bind(&location.slug)
        .fetch_optional(&mut **tx)
        .await?;
        if row.is_none() {
            crate::posts::index_published_in(tx, &input)
                .await
                .map_err(DocumentError::Storage)?;
        }
        head.published_revision = Some(base);
        head.legacy_baseline_revision = None;
        head.live_version = Some(version);
        head.base_version = Some(version);
        return Ok(true);
    }
    Ok(false)
}

async fn seed_slots(tx: &mut Tx<'_>, head: &Head) -> Result<bool, DocumentError> {
    let count: i64 = sqlx::query_scalar(sq(
        "SELECT COUNT(*) FROM post_document_draft_slots WHERE post_id=$1",
    ))
    .bind(&head.post_id)
    .fetch_one(&mut **tx)
    .await?;
    if count != 0 {
        return Ok(false);
    }
    let waiting: Option<i64> = sqlx::query_scalar(sq(
        "SELECT saved_revision FROM post_document_schedules WHERE post_id=$1 AND state='waiting'",
    ))
    .bind(&head.post_id)
    .fetch_optional(&mut **tx)
    .await?;
    let mut picks = vec![head.draft_revision];
    if let Some(waiting) = waiting.filter(|revision| *revision != head.draft_revision) {
        picks.push(waiting);
    }
    let rest: Vec<i64> = sqlx::query_scalar(sq("SELECT revision FROM post_document_revisions WHERE post_id=$1 AND revision<>$2 AND revision<>$3 ORDER BY revision DESC LIMIT $4"))
        .bind(&head.post_id).bind(head.draft_revision).bind(waiting.unwrap_or(head.draft_revision))
        .bind(slots::MAX_DRAFT_SLOTS - picks.len() as i64).fetch_all(&mut **tx).await?;
    let mut revisions: Vec<i64> = picks
        .into_iter()
        .filter(|revision| *revision != head.draft_revision)
        .chain(rest)
        .collect();
    revisions.sort_unstable();
    revisions.push(head.draft_revision);
    for revision in revisions {
        let (created_at, created_by): (i64, i64) = sqlx::query_as(sq("SELECT created_at,created_by FROM post_document_revisions WHERE post_id=$1 AND revision=$2"))
            .bind(&head.post_id).bind(revision).fetch_optional(&mut **tx).await?.ok_or(DocumentError::Missing)?;
        slots::insert_in(
            tx,
            &head.post_id,
            revision,
            None,
            Some(revision) == waiting,
            Some(created_by).filter(|id| *id != 0),
            created_at,
        )
        .await?;
    }
    Ok(true)
}
