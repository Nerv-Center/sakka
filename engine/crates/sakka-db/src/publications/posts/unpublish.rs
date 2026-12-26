//! Capture a withdrawal from live text without replacing the working draft.
//! Admission and promotion own public visibility; this module performs no file I/O.
use crate::grant_authority::{GrantActor, WriteActor};
use crate::post_documents::{
    DocumentError, HeadScope, PostLocation, allocate_revision_in, insert_revision_at,
    lock_visible_head, publishing_in,
};
use crate::publications::Operation;
use crate::publications::posts::{
    Admission, CaptureForm, Tx, admit_in, id, record_live_version_in,
};
use crate::{Pool, begin_write, sq};
use sakka_content::content::{
    published_inputs::PublishedPostInput, source_envelope::SourceEnvelope,
};

/// The live text an unpublish records: the live source with `draft = true`
/// and no `publish_at`.
pub(crate) fn unpublished_form(live: &SourceEnvelope) -> Result<SourceEnvelope, DocumentError> {
    let mut draft = live.draft();
    draft.metadata.draft = true;
    draft.metadata.publish_at = None;
    Ok(live.apply(&draft)?)
}

/// Record the unpublished form of the live version `live` as the post's live
/// version, as a finished unpublish does, and return its number. `None` when the
/// live version is an unpublish already.
pub(crate) async fn record_unpublished_in(
    tx: &mut Tx<'_>,
    post: &str,
    location: &PostLocation,
    live: i64,
    by: i64,
) -> Result<Option<i64>, DocumentError> {
    let (raw, draft): (String, bool) = sqlx::query_as(sq(
        "SELECT raw_post,draft FROM post_document_versions WHERE post_id=$1 AND version=$2",
    ))
    .bind(post)
    .bind(live)
    .fetch_one(&mut **tx)
    .await?;
    if draft {
        return Ok(None);
    }
    let unpublished = unpublished_form(&SourceEnvelope::parse(raw)?)?;
    let revision = allocate_revision_in(tx, post).await?;
    insert_revision_at(
        tx,
        post,
        location,
        revision,
        &unpublished,
        by,
        sakka_content::dates::now_seconds(),
    )
    .await?;
    record_live_version_in(tx, post, revision, &unpublished, Some(by), None)
        .await
        .map(Some)
}

/// [`enqueue_unpublish`] that also commits `audit`, by the checked actor,
/// with a newly admitted withdrawal, on the address being withdrawn. A
/// replayed request writes no row.
pub async fn enqueue_unpublish_audited(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected_live_version: i64,
    request: &str,
    audit: Option<crate::audit::PostEntry<'_>>,
) -> Result<Operation, DocumentError> {
    id(post)?;
    id(request)?;
    let mut tx = begin_write(pool).await?;
    let now = crate::sidebars::lock_queue(&mut tx).await?;
    let actor = WriteActor::hold(&mut tx, actor).await?;
    let previous: Option<(i64, String)> = sqlx::query_as(sq(
        "SELECT revision,snapshot_json FROM publication_operations WHERE request_id=$1",
    ))
    .bind(request)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some((revision, snapshot)) = previous {
        let input: PublishedPostInput =
            serde_json::from_str(&snapshot).map_err(|_| DocumentError::Conflict)?;
        if !input.envelope.metadata().draft || input.post_id != post {
            return Err(DocumentError::Conflict);
        }
        let (operation, _) = admit_in(
            &mut tx,
            &actor,
            now,
            post,
            revision,
            request,
            Admission {
                form: CaptureForm::AsIs,
                expected_live_version: None,
                note: None,
                renaming: &[],
            },
        )
        .await?;
        tx.commit().await?;
        return Ok(operation);
    }
    let (head, grant) = lock_visible_head(&mut tx, &actor, post, HeadScope::Active).await?;
    if !grant.may_write_post(actor.user_id(), head.owner_id) {
        return Err(DocumentError::Denied);
    }
    let version = head.live_version.ok_or(DocumentError::NotPublished)?;
    let (raw, draft): (String, bool) = sqlx::query_as(sq(
        "SELECT raw_post,draft FROM post_document_versions WHERE post_id=$1 AND version=$2",
    ))
    .bind(post)
    .bind(version)
    .fetch_one(&mut **tx)
    .await?;
    if draft {
        return Err(DocumentError::NotPublished);
    }
    if version != expected_live_version {
        return Err(DocumentError::LiveChanged);
    }
    if publishing_in(&mut tx, post).await? {
        return Err(DocumentError::PublishingInProgress);
    }
    let envelope = unpublished_form(&SourceEnvelope::parse(raw)?)?;
    let (space, category, slug): (String, String, String) = sqlx::query_as(sq(
        "SELECT space,category,slug FROM post_published_sources WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(&mut **tx)
    .await?;
    let location = PostLocation {
        space,
        category,
        slug,
    };
    let revision = allocate_revision_in(&mut tx, post).await?;
    insert_revision_at(
        &mut tx,
        post,
        &location,
        revision,
        &envelope,
        actor.user_id(),
        sakka_content::dates::now_seconds(),
    )
    .await?;
    let (operation, admitted) = admit_in(
        &mut tx,
        &actor,
        now,
        post,
        revision,
        request,
        Admission {
            form: CaptureForm::AsIs,
            expected_live_version: Some(expected_live_version),
            note: None,
            renaming: &[],
        },
    )
    .await?;
    if admitted && let Some(entry) = audit {
        entry
            .log_in(
                &mut tx,
                actor.account_id(),
                &location.space,
                &location.category,
                &location.slug,
            )
            .await
            .map_err(DocumentError::Storage)?;
    }
    tx.commit().await?;
    Ok(operation)
}

/// Queue the withdrawal of the post's live text.
pub async fn enqueue_unpublish(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected_live_version: i64,
    request: &str,
) -> Result<Operation, DocumentError> {
    enqueue_unpublish_audited(pool, actor, post, expected_live_version, request, None).await
}
