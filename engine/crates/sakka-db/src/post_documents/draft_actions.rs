//! Actions that reset the draft from published text; they never change what is live.
use crate::grant_authority::{GrantActor, WriteActor};
use crate::post_documents::addresses::index_draft_in;
use crate::post_documents::mutations::advance;
use crate::post_documents::proofs::validate_bindings;
use crate::post_documents::slots::{add_server_slot_in, follow_schedule_in};
use crate::post_documents::storage::{
    envelope_at, lock_writable_head, record_publish_hash_in, revision, state_at, valid_id,
};
use crate::post_documents::{DocumentError, HeadScope, PostDocumentState, publishing_in};
use crate::{Pool, begin_write, sq};
use sakka_content::content::source_envelope::SourceEnvelope;

pub async fn discard_draft(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
) -> Result<PostDocumentState, DocumentError> {
    valid_id(post)?;
    let expected = revision(expected)?;
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let now = chrono::Utc::now().timestamp();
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
    validate_bindings(&mut tx, &actor, &h.space, post, None, &live.draft()).await?;
    if envelope_at(&mut tx, post, expected).await?.raw() != live.raw() {
        advance(&mut tx, &mut h, expected, &live, &actor).await?;
    } else {
        record_publish_hash_in(&mut tx, &mut h, &live).await?;
    }
    add_server_slot_in(
        &mut tx,
        post,
        h.draft_revision,
        true,
        Some(actor.user_id()),
        now,
    )
    .await?;
    follow_schedule_in(&mut tx, post, h.draft_revision).await?;
    sqlx::query(sq(
        "UPDATE post_document_heads SET base_version=live_version WHERE post_id=$1",
    ))
    .bind(post)
    .execute(&mut **tx)
    .await?;
    h.base_version = h.live_version;
    index_draft_in(&mut tx, &h, &live).await?;
    let result = state_at(&mut tx, &h, h.draft_revision).await?;
    tx.commit().await?;
    Ok(result)
}
