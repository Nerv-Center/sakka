//! Actions that reset active drafts without changing what is live.
//! Revision restores also retain the deleted-post restoration and build behavior.
use crate::grant_authority::{GrantActor, WriteActor};
use crate::post_documents::addresses::index_draft_in;
use crate::post_documents::mutations::advance;
use crate::post_documents::proofs::validate_bindings;
use crate::post_documents::slots::{add_server_slot_in, follow_schedule_in, waiting_schedule_in};
use crate::post_documents::storage::{
    self, Head, Tx, envelope_at, lock_writable_head, record_publish_hash_in, revision, state_at,
    valid_id,
};
use crate::post_documents::{DocumentError, HeadScope, PostDocumentState, publishing_in};
use crate::{Pool, begin_write, sq};
use sakka_content::content::source_envelope::SourceEnvelope;

/// Replace the draft with the live text.
pub async fn discard_draft(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
) -> Result<PostDocumentState, DocumentError> {
    discard_draft_audited(pool, actor, post, expected, None).await
}

/// [`discard_draft`] that also commits `audit`, by the checked actor, with
/// the discard, on the post's address after it.
pub async fn discard_draft_audited(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
    audit: Option<crate::audit::PostEntry<'_>>,
) -> Result<PostDocumentState, DocumentError> {
    valid_id(post)?;
    let expected = revision(expected)?;
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let now = sakka_content::dates::now_seconds();
    let actor = WriteActor::hold(&mut tx, actor).await?;
    let mut h = lock_writable_head(&mut tx, &actor, post, HeadScope::Active).await?;
    if h.draft_revision != expected {
        return Err(DocumentError::Conflict);
    }
    if publishing_in(&mut tx, post).await? {
        return Err(DocumentError::PublishingInProgress);
    }
    let version = h.live_version.ok_or(DocumentError::NotPublished)?;
    let raw: String = sqlx::query_scalar(sq(
        "SELECT raw_post FROM post_document_versions WHERE post_id=$1 AND version=$2",
    ))
    .bind(post)
    .bind(version)
    .fetch_one(&mut **tx)
    .await?;
    let live = SourceEnvelope::parse(raw)?;
    // The live text is public already, so whatever schedule waits may publish it.
    let schedule = waiting_schedule_in(&mut tx, post).await?;
    replace_draft_in(
        &mut tx,
        &actor,
        &mut h,
        expected,
        &live,
        now,
        true,
        schedule.map(|schedule| schedule.version),
    )
    .await?;
    sqlx::query(sq(
        "UPDATE post_document_heads SET base_version=live_version WHERE post_id=$1",
    ))
    .bind(post)
    .execute(&mut **tx)
    .await?;
    h.base_version = h.live_version;
    if let Some(entry) = audit {
        entry
            .log_in(&mut tx, actor.account_id(), &h.space, &h.category, &h.slug)
            .await
            .map_err(DocumentError::Storage)?;
    }
    let result = state_at(&mut tx, &h, h.draft_revision).await?;
    tx.commit().await?;
    Ok(result)
}

pub enum RestoreSource {
    Revision(String),
    PublishedVersion(i64),
    DraftSlot(i64),
}

/// [`restore_version_audited`] for tests, with no audit row and no file being renamed.
#[cfg(any(test, feature = "test-support"))]
pub async fn restore_version(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
    source: RestoreSource,
) -> Result<(PostDocumentState, Option<crate::publications::Operation>), DocumentError> {
    restore_version_audited(pool, actor, post, expected, source, None, None, &[]).await
}

/// Make the text of `source` the draft again.
/// `schedule_version` is the schedule the writer saw: only that one moves to the restored
/// text, as for an explicit save. Restoring a revision moves none and refuses the field.
/// Commits `audit`, by the checked actor, with the restore, on the post's
/// address after it. `renaming` as for
/// [`restore_revision_audited`](crate::post_documents::restore_revision_audited).
pub async fn restore_version_audited(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
    source: RestoreSource,
    schedule_version: Option<&str>,
    audit: Option<crate::audit::PostEntry<'_>>,
    renaming: &[String],
) -> Result<(PostDocumentState, Option<crate::publications::Operation>), DocumentError> {
    let (number, published) = match source {
        RestoreSource::Revision(id) => {
            if schedule_version.is_some() {
                return Err(DocumentError::Invalid(
                    "expectedScheduleVersion is not allowed with revision".into(),
                ));
            }
            return crate::post_documents::restore_revision_audited(
                pool, actor, post, expected, &id, audit, renaming,
            )
            .await;
        }
        RestoreSource::PublishedVersion(n) => (n, true),
        RestoreSource::DraftSlot(n) => (n, false),
    };
    valid_id(post)?;
    let expected = revision(expected)?;
    let schedule_version = schedule_version
        .map(storage::schedule_version)
        .transpose()?;
    if number < 1 {
        return Err(DocumentError::Invalid(
            if published {
                "Invalid version"
            } else {
                "Invalid draft slot"
            }
            .into(),
        ));
    }
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let actor = WriteActor::hold(&mut tx, actor).await?;
    let mut h = lock_writable_head(&mut tx, &actor, post, HeadScope::Active).await?;
    if h.draft_revision != expected {
        return Err(DocumentError::Conflict);
    }
    let sql = if published {
        "SELECT raw_post FROM post_document_versions WHERE post_id=$1 AND version=$2"
    } else {
        "SELECT r.raw_post FROM post_document_draft_slots s JOIN post_document_revisions r ON r.post_id=s.post_id AND r.revision=s.revision WHERE s.post_id=$1 AND s.slot=$2"
    };
    let raw: String = sqlx::query_scalar(sq(sql))
        .bind(post)
        .bind(number)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(DocumentError::Missing)?;
    let restored = SourceEnvelope::parse(raw)?;
    let text = if published {
        let current = envelope_at(&mut tx, post, expected).await?;
        let mut draft = restored.draft();
        draft.metadata.draft = current.metadata().draft;
        draft.metadata.publish_at = current.metadata().publish_at.clone();
        restored.apply(&draft)?
    } else {
        restored
    };
    replace_draft_in(
        &mut tx,
        &actor,
        &mut h,
        expected,
        &text,
        sakka_content::dates::now_seconds(),
        true,
        schedule_version,
    )
    .await?;
    if let Some(entry) = audit {
        entry
            .log_in(&mut tx, actor.account_id(), &h.space, &h.category, &h.slug)
            .await
            .map_err(DocumentError::Storage)?;
    }
    let state = state_at(&mut tx, &h, h.draft_revision).await?;
    tx.commit().await?;
    Ok((state, None))
}

/// Make `text` the draft. The schedule at version `schedule` moves to it; any other keeps its text.
pub(super) async fn replace_draft_in(
    tx: &mut Tx<'_>,
    actor: &WriteActor,
    h: &mut Head,
    expected: i64,
    text: &SourceEnvelope,
    now: i64,
    kept: bool,
    schedule: Option<i64>,
) -> Result<(), DocumentError> {
    validate_bindings(tx, actor, &h.space, &h.post_id, None, &text.draft()).await?;
    if envelope_at(tx, &h.post_id, expected).await?.raw() != text.raw() {
        advance(tx, h, expected, text, actor).await?;
    } else {
        record_publish_hash_in(tx, h, text).await?;
    }
    add_server_slot_in(
        tx,
        &h.post_id,
        h.draft_revision,
        kept,
        Some(actor.user_id()),
        now,
    )
    .await?;
    if let Some(version) = schedule {
        follow_schedule_in(tx, &h.post_id, version, h.draft_revision).await?;
    }
    index_draft_in(tx, h, text).await?;
    Ok(())
}
