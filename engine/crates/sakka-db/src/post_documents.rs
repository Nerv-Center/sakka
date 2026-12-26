//! Immutable private post sources and durable identities, independent of public indexes.
//! Writes check current membership and ownership, and never perform filesystem I/O.
use crate::{Db, Pool, begin_write, sq};
use sakka_content::content::source_envelope::{DocumentDraft, SourceEnvelope};
mod addresses;
mod catalog;
pub use addresses::MAX_ADDRESS_SUFFIX;
mod contracts;
mod draft_actions;
pub use draft_actions::{
    RestoreSource, discard_draft, discard_draft_audited, restore_version_audited,
};
mod file_edits;
mod first_save;
pub use file_edits::{
    FileEditOutcome, FileEditSource, LiveFile, WithdrawnFile, is_withdrawn_in, live_files,
    publishing_in, record_file_edit, record_file_edit_in, record_file_removal, removed_file_ids,
    withdrawn_files,
};
pub(crate) use file_edits::{is_drafted_as, withdraw_refused_in};
pub use first_save::{
    CreateFromFileRequest, create_from_file, create_from_file_audited, source_hash,
    unsupported_source_reason,
};
mod management;
mod media_use;
#[cfg(any(test, feature = "test-support"))]
pub use draft_actions::restore_version;
pub use management::{
    ManagedPostSummary, ManagementPost, count_blocked_posts, list_blocked_posts,
    list_management_posts,
};
pub(crate) use media_use::refuse_during_rename_in;
pub use media_use::{
    DraftMediaRewrite, draft_texts, drafts_using, live_sources_naming_in, names_being_published,
    rewrite_draft_media,
};
mod mutations;
#[cfg(any(test, feature = "test-support"))]
pub use mutations::restore_revision;
mod proofs;
mod queries;
mod retained;
mod schedule_blocked;
mod upgrade;
pub use queries::revision_metadata_newest;
pub use queries::{
    PostDocumentSummary, RevisionSummary, get_revision, list_documents, revision_metadata,
};
pub use queries::{RetainedDocumentSummary, list_retained_documents};
pub use retained::{PurgedPost, purge_retained_document, retained_source_locations};
pub use upgrade::{
    RecordFile, UpgradeReport, is_known_source, live_source_text, record_files,
    release_untouched_record, upgrade_documents,
};
pub(crate) mod slots;
mod source_access;
pub(crate) mod status;
mod storage;
pub(crate) mod versions;
pub use contracts::*;
pub use mutations::{
    create_document, create_document_audited, restore_revision_audited, save_document,
    tombstone_document,
};
pub use schedule_blocked::{blocked_for_administrator, told_when_blocked};
pub use slots::{DraftSlot, MAX_DRAFT_SLOTS, list_slots};
pub use source_access::{SourceSelection, select_source};
pub use status::{LiveInfo, Person, PostState, PostStatus, file_status};
pub use versions::{
    DraftSlotEntry, LiveComparison, NewVersion, PublishedVersion, VersionList, VersionOrigin,
    VersionSource, list_versions, live_comparison, published_source, slot_source,
};

use crate::grant_authority::{GrantActor, WriteActor};
use storage::*;
pub(crate) use storage::{
    HeadScope, allocate_revision_in, allocate_revision_on, insert_revision_at, lock_visible_head,
    publish_form, publish_hash, revision, schedule_version,
};

/// Recheck legacy ownership before inspecting source bytes or source-specific errors.
/// The first save rechecks the same policy again in its write transaction.
pub async fn check_legacy_access(
    pool: &Pool,
    actor: &DocumentReader,
    location: &PostLocation,
) -> Result<(), DocumentError> {
    valid_location(location)?;
    let mut tx = pool.begin().await?;
    authorize(&mut tx, actor.user_id, location, None).await?;
    #[cfg(feature = "postgres")]
    let sql = "SELECT author_id FROM posts WHERE space=$1 AND category=$2 AND slug=$3 FOR SHARE";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT author_id FROM posts WHERE space=$1 AND category=$2 AND slug=$3";
    let row: Option<(Option<i64>,)> = sqlx::query_as(sq(sql))
        .bind(&location.space)
        .bind(&location.category)
        .bind(&location.slug)
        .fetch_optional(&mut *tx)
        .await?;
    authorize(
        &mut tx,
        actor.user_id,
        location,
        Some(row.and_then(|r| r.0)),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
/// Read the current private draft after checking fresh space and owner policy.
pub async fn get_document(
    pool: &Pool,
    actor: &DocumentReader,
    post: &str,
) -> Result<PostDocumentState, DocumentError> {
    valid_id(post)?;
    let mut tx = pool.begin().await?;
    let head = readable_head(&mut tx, actor.user_id, post, HeadScope::Active).await?;
    let state = state_at(&mut tx, &head, head.draft_revision).await?;
    tx.commit().await?;
    Ok(state)
}
/// Read a retained private source after fresh authorization. Active document reads stay active-only.
pub async fn get_retained_document(
    pool: &Pool,
    actor: &DocumentReader,
    post: &str,
) -> Result<PostDocumentState, DocumentError> {
    valid_id(post)?;
    let mut tx = pool.begin().await?;
    let head = readable_head(&mut tx, actor.user_id, post, HeadScope::Retained).await?;
    let result = state_at(&mut tx, &head, head.draft_revision).await?;
    tx.commit().await?;
    Ok(result)
}
/// Find only the active durable identity at this current location.
pub async fn find_by_location(
    pool: &Pool,
    actor: &DocumentReader,
    location: &PostLocation,
) -> Result<Option<PostDocumentState>, DocumentError> {
    valid_stored_location(location)?;
    let mut tx = pool.begin().await?;
    authorize(&mut tx, actor.user_id, location, None).await?;
    let id = find_id(&mut tx, location).await?;
    let head = match id {
        Some(id) => match readable_head(&mut tx, actor.user_id, &id, HeadScope::Active).await {
            Ok(head) => Some(head),
            // A document the caller may not see answers like an empty address.
            Err(DocumentError::Missing) => None,
            Err(error) => return Err(error),
        },
        None => None,
    };
    let result = match head {
        Some(head) => Some(state_at(&mut tx, &head, head.draft_revision).await?),
        None => None,
    };
    tx.commit().await?;
    Ok(result)
}
/// Read the first ten immutable sources; use [`history_page`] to continue.
pub async fn history(
    pool: &Pool,
    actor: &DocumentReader,
    post: &str,
) -> Result<Vec<RevisionRecord>, DocumentError> {
    history_page(pool, actor, post, None, 10).await
}
/// Load at most ten complete-source revisions after an exclusive revision cursor.
/// Bounding each page prevents retained multi-megabyte sources growing one read forever.
pub async fn history_page(
    pool: &Pool,
    actor: &DocumentReader,
    post: &str,
    after: Option<&str>,
    limit: u32,
) -> Result<Vec<RevisionRecord>, DocumentError> {
    valid_id(post)?;
    if !(1..=10).contains(&limit) {
        return Err(DocumentError::Invalid("Invalid history page size".into()));
    }
    let after = after.map(revision).transpose()?.unwrap_or(0);
    let mut tx = pool.begin().await?;
    readable_head(&mut tx, actor.user_id, post, HeadScope::Retained).await?;
    let rows = sqlx::query_as::<_, StoredRevision>(sq(
        "SELECT revision,space,category,slug,raw_post,source_hash,created_by,created_at
         FROM post_document_revisions WHERE post_id=$1 AND revision>$2
         ORDER BY revision LIMIT $3",
    ))
    .bind(post)
    .bind(after)
    .bind(i64::from(limit))
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(rows.into_iter().map(StoredRevision::into_record).collect())
}
#[cfg(test)]
mod tests;

#[cfg(any(test, feature = "test-support"))]
#[allow(
    clippy::unwrap_used,
    reason = "test fixture; a failed setup should fail the test"
)]
pub(crate) async fn insert_baseline_fixture(
    pool: &Pool,
    location: &PostLocation,
    raw: &str,
    owner: Option<i64>,
    created_by: i64,
) -> String {
    let envelope = SourceEnvelope::parse(raw.into()).unwrap();
    proofs::validate_legacy_bindings(&envelope.draft()).unwrap();
    let now = sakka_content::dates::now_seconds();
    let source_hash = source_hash(raw);
    let head = Head {
        post_id: uuid::Uuid::new_v4().to_string(),
        space: location.space.clone(),
        category: location.category.clone(),
        slug: location.slug.clone(),
        owner_id: owner,
        draft_revision: 1,
        revision_counter: 1,
        published_revision: None,
        legacy_baseline_revision: Some(1),
        live_version: None,
        base_version: None,
        address_follows_title: false,
        draft_publish_hash: Some(publish_hash(&envelope).unwrap()),
        file_removed: false,
        deleted_at: None,
    };
    let mut tx = begin_write(pool).await.unwrap();
    crate::sidebars::lock_queue(&mut tx).await.unwrap();
    mutations::insert_head(&mut tx, &head, now, Some(&source_hash))
        .await
        .unwrap();
    sqlx::query(sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES($1,1,$2,$3,$4,$5,$6,$7,$8)"))
        .bind(&head.post_id).bind(&location.space).bind(&location.category).bind(&location.slug)
        .bind(raw).bind(&source_hash).bind(created_by).bind(now).execute(&mut **tx).await.unwrap();
    catalog::capture_in(
        &mut tx,
        &head.post_id,
        1,
        &source_hash,
        envelope.metadata(),
        envelope.content_type(),
        now,
    )
    .await
    .unwrap();
    crate::publications::posts::reserve_route(&mut tx, &head.post_id, location)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    head.post_id
}

mod save_receipts;
pub use save_receipts::{PublicationState, save_document_once, save_document_once_audited};
