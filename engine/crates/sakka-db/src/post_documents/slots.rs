//! At most five draft slots per post; automatic saves rewrite only their own
//! session's working slot. Retention never touches published versions.
use crate::post_documents::storage::{HeadScope, Tx, readable_head, schedule_version, valid_id};
use crate::post_documents::{DocumentError, DocumentReader, SaveKind, SaveMode};
use crate::{Pool, sq};

pub const MAX_DRAFT_SLOTS: i64 = 5;
pub(super) const DELETE_EXPIRED_CREATION_RECEIPTS: &str = "DELETE FROM post_document_creation_receipts WHERE post_id=$1 AND revision IN (SELECT revision FROM post_document_revisions WHERE post_id=$1 AND created_at<$2)";
pub(super) const DELETE_EXPIRED_SCHEDULE_REQUESTS: &str = "DELETE FROM post_schedule_requests WHERE post_id=$1 AND NOT EXISTS(SELECT 1 FROM post_document_schedules s WHERE s.post_id=$1 AND s.request_id=post_schedule_requests.request_id) AND saved_revision IN (SELECT revision FROM post_document_revisions WHERE post_id=$1 AND created_at<$2)";

#[derive(
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
    sqlx::FromRow,
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DraftSlot {
    pub slot: i64,
    pub revision: i64,
    pub kept: bool,
    pub saved_at: i64,
    pub saved_by: Option<i64>,
}

impl SaveMode {
    pub(crate) fn validate(&self) -> Result<(), DocumentError> {
        if self.kind == SaveKind::Automatic && self.edit_session.is_none() {
            return Err(DocumentError::Invalid(
                "Automatic saves require an edit session".into(),
            ));
        }
        if let Some(session) = &self.edit_session
            && (session.is_empty()
                || session.len() > 64
                || !session
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')))
        {
            return Err(DocumentError::Invalid("Invalid edit session".into()));
        }
        self.known_schedule().map(drop)
    }

    fn known_schedule(&self) -> Result<Option<i64>, DocumentError> {
        self.schedule_version
            .as_deref()
            .map(schedule_version)
            .transpose()
    }
}

pub async fn list_slots(
    pool: &Pool,
    reader: &DocumentReader,
    post: &str,
) -> Result<Vec<DraftSlot>, DocumentError> {
    valid_id(post)?;
    let mut tx = pool.begin().await?;
    readable_head(&mut tx, reader.user_id, post, HeadScope::Retained).await?;
    let slots = sqlx::query_as(sq("SELECT slot,revision,kept,saved_at,saved_by FROM post_document_draft_slots WHERE post_id=$1 ORDER BY slot"))
        .bind(post).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    Ok(slots)
}

pub(super) async fn insert_in(
    tx: &mut Tx<'_>,
    post: &str,
    revision: i64,
    session: Option<&str>,
    kept: bool,
    actor: Option<i64>,
    now: i64,
) -> Result<i64, DocumentError> {
    let newest: Option<i64> = sqlx::query_scalar(sq(
        "SELECT MAX(slot) FROM post_document_draft_slots WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(&mut **tx)
    .await?;
    let slot = newest
        .unwrap_or(0)
        .checked_add(1)
        .ok_or(DocumentError::Limit)?;
    sqlx::query(sq("INSERT INTO post_document_draft_slots(post_id,slot,revision,edit_session,kept,saved_at,saved_by) VALUES($1,$2,$3,$4,$5,$6,$7)"))
        .bind(post).bind(slot).bind(revision).bind(session).bind(kept).bind(now).bind(actor).execute(&mut **tx).await?;
    Ok(slot)
}

async fn keep_in(tx: &mut Tx<'_>, post: &str, slot: i64) -> Result<(), DocumentError> {
    sqlx::query(sq(
        "UPDATE post_document_draft_slots SET kept=(slot=$1) WHERE post_id=$2",
    ))
    .bind(slot)
    .bind(post)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn trim_in(tx: &mut Tx<'_>, post: &str) -> Result<(), DocumentError> {
    loop {
        let count: i64 = sqlx::query_scalar(sq(
            "SELECT COUNT(*) FROM post_document_draft_slots WHERE post_id=$1",
        ))
        .bind(post)
        .fetch_one(&mut **tx)
        .await?;
        if count <= MAX_DRAFT_SLOTS {
            return Ok(());
        }
        let oldest: Option<i64> = sqlx::query_scalar(sq("SELECT MIN(slot) FROM post_document_draft_slots WHERE post_id=$1 AND kept=FALSE AND slot<(SELECT MAX(slot) FROM post_document_draft_slots WHERE post_id=$1)"))
            .bind(post).fetch_one(&mut **tx).await?;
        let oldest = oldest.ok_or_else(|| {
            DocumentError::Storage(anyhow::anyhow!("No draft slot can be evicted"))
        })?;
        sqlx::query(sq(
            "DELETE FROM post_document_draft_slots WHERE post_id=$1 AND slot=$2",
        ))
        .bind(post)
        .bind(oldest)
        .execute(&mut **tx)
        .await?;
    }
}

pub(crate) async fn record_slot_in(
    tx: &mut Tx<'_>,
    post: &str,
    revision: i64,
    mode: &SaveMode,
    actor: i64,
    now: i64,
) -> Result<i64, DocumentError> {
    mode.validate()?;
    let newest: Option<(i64, Option<String>, bool)> = sqlx::query_as(sq("SELECT slot,edit_session,kept FROM post_document_draft_slots WHERE post_id=$1 ORDER BY slot DESC LIMIT 1"))
        .bind(post).fetch_optional(&mut **tx).await?;
    let kept = mode.kind == SaveKind::Explicit;
    let slot = if let Some((slot, _, false)) = newest
        .filter(|(_, session, _)| mode.edit_session.is_some() && session == &mode.edit_session)
    {
        sqlx::query(sq("UPDATE post_document_draft_slots SET revision=$1,kept=$2,saved_at=$3,saved_by=$4 WHERE post_id=$5 AND slot=$6"))
            .bind(revision).bind(kept).bind(now).bind(actor).bind(post).bind(slot).execute(&mut **tx).await?;
        slot
    } else {
        insert_in(
            tx,
            post,
            revision,
            mode.edit_session.as_deref(),
            kept,
            Some(actor),
            now,
        )
        .await?
    };
    if kept {
        keep_in(tx, post, slot).await?;
        if let Some(version) = mode.known_schedule()? {
            follow_schedule_in(tx, post, version, revision).await?;
        }
    }
    trim_in(tx, post).await?;
    prune_in(tx, post, now).await?;
    Ok(slot)
}

/// The schedule of a post that waits for its time.
#[derive(Clone, Copy, sqlx::FromRow)]
pub(super) struct WaitingSchedule {
    pub version: i64,
    pub saved_revision: i64,
}

pub(super) async fn waiting_schedule_in(
    tx: &mut Tx<'_>,
    post: &str,
) -> Result<Option<WaitingSchedule>, DocumentError> {
    Ok(sqlx::query_as(sq(
        "SELECT version,saved_revision FROM post_document_schedules WHERE post_id=$1 AND state='waiting'",
    ))
    .bind(post)
    .fetch_optional(&mut **tx)
    .await?)
}

/// Move the waiting schedule to `revision` when it is still the one at `version`.
/// A schedule set or changed since then keeps the text it was set for.
pub(super) async fn follow_schedule_in(
    tx: &mut Tx<'_>,
    post: &str,
    version: i64,
    revision: i64,
) -> Result<(), DocumentError> {
    #[cfg(feature = "postgres")]
    let schedule_sql = "UPDATE post_document_schedules SET saved_revision=$1 WHERE post_id=$2 AND version=$3 AND state='waiting' AND post_id IN (SELECT post_id FROM post_document_schedules WHERE post_id=$2 AND version=$3 AND state='waiting' FOR UPDATE SKIP LOCKED)";
    #[cfg(feature = "sqlite")]
    let schedule_sql = "UPDATE post_document_schedules SET saved_revision=$1 WHERE post_id=$2 AND version=$3 AND state='waiting'";
    sqlx::query(sq(schedule_sql))
        .bind(revision)
        .bind(post)
        .bind(version)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(crate) async fn add_server_slot_in(
    tx: &mut Tx<'_>,
    post: &str,
    revision: i64,
    kept: bool,
    actor: Option<i64>,
    now: i64,
) -> Result<i64, DocumentError> {
    let slot = insert_in(tx, post, revision, None, kept, actor, now).await?;
    if kept {
        keep_in(tx, post, slot).await?;
    }
    trim_in(tx, post).await?;
    prune_in(tx, post, now).await?;
    Ok(slot)
}

pub(crate) async fn keep_slot_in(
    tx: &mut Tx<'_>,
    post: &str,
    revision: i64,
) -> Result<(), DocumentError> {
    let slot: Option<i64> = sqlx::query_scalar(sq("SELECT slot FROM post_document_draft_slots WHERE post_id=$1 AND revision=$2 ORDER BY slot DESC LIMIT 1"))
        .bind(post).bind(revision).fetch_optional(&mut **tx).await?;
    if let Some(slot) = slot {
        keep_in(tx, post, slot).await?;
    } else {
        let actor: i64 = sqlx::query_scalar(sq(
            "SELECT created_by FROM post_document_revisions WHERE post_id=$1 AND revision=$2",
        ))
        .bind(post)
        .bind(revision)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(DocumentError::Missing)?;
        add_server_slot_in(
            tx,
            post,
            revision,
            true,
            Some(actor),
            sakka_content::dates::now_seconds(),
        )
        .await?;
    }
    Ok(())
}

pub(crate) async fn prune_in(tx: &mut Tx<'_>, post: &str, now: i64) -> Result<(), DocumentError> {
    let cutoff = now.saturating_sub(86_400);
    sqlx::query(sq(
        "DELETE FROM post_document_save_receipts WHERE post_id=$1 AND created_at<$2",
    ))
    .bind(post)
    .bind(cutoff)
    .execute(&mut **tx)
    .await?;
    sqlx::query(sq(DELETE_EXPIRED_CREATION_RECEIPTS))
        .bind(post)
        .bind(cutoff)
        .execute(&mut **tx)
        .await?;
    sqlx::query(sq(DELETE_EXPIRED_SCHEDULE_REQUESTS))
        .bind(post)
        .bind(cutoff)
        .execute(&mut **tx)
        .await?;
    // Each session waits for its last answer before saving again, so save receipts do not pin old automatic text and cascade away with its revision.
    let unreferenced = "SELECT r.revision FROM post_document_revisions r WHERE r.post_id=$1
        AND NOT EXISTS(SELECT 1 FROM post_document_draft_slots s WHERE s.post_id=r.post_id AND s.revision=r.revision)
        AND NOT EXISTS(SELECT 1 FROM post_document_heads h WHERE h.post_id=r.post_id AND (h.draft_revision=r.revision OR h.published_revision=r.revision OR h.legacy_baseline_revision=r.revision))
        AND NOT EXISTS(SELECT 1 FROM post_document_versions v WHERE v.post_id=r.post_id AND v.revision=r.revision)
        AND NOT EXISTS(SELECT 1 FROM post_published_sources p WHERE p.post_id=r.post_id AND p.revision=r.revision)
        AND NOT EXISTS(SELECT 1 FROM post_document_schedules s WHERE s.post_id=r.post_id AND s.saved_revision=r.revision)
        AND NOT EXISTS(SELECT 1 FROM post_schedule_requests s WHERE s.post_id=r.post_id AND s.saved_revision=r.revision)
        AND NOT EXISTS(SELECT 1 FROM post_document_creation_receipts c WHERE c.post_id=r.post_id AND c.revision=r.revision)
        AND NOT EXISTS(SELECT 1 FROM publication_operations o JOIN post_publication_resources p ON p.id=o.resource_id WHERE o.resource_kind='post' AND p.post_id=r.post_id AND o.revision=r.revision AND o.status IN ('queued','building'))";
    let revisions: Vec<i64> = sqlx::query_scalar(sq(unreferenced))
        .bind(post)
        .fetch_all(&mut **tx)
        .await?;
    if revisions.is_empty() {
        return Ok(());
    }
    for revision in revisions {
        sqlx::query(sq(
            "DELETE FROM post_document_binding_proofs WHERE post_id=$1 AND revision=$2",
        ))
        .bind(post)
        .bind(revision)
        .execute(&mut **tx)
        .await?;
        sqlx::query(sq(
            "DELETE FROM post_document_revisions WHERE post_id=$1 AND revision=$2",
        ))
        .bind(post)
        .bind(revision)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}
