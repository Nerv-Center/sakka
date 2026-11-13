//! Capture a withdrawal from live text without replacing the working draft.
//! Admission and promotion own public visibility; this module performs no file I/O.
use crate::grant_authority::{GrantActor, WriteActor};
use crate::post_documents::{
    DocumentError, HeadScope, PostLocation, allocate_revision_in, insert_revision_at, lock_head,
};
use crate::publications::Operation;
use crate::publications::posts::{Admission, CaptureForm, admit_in, id};
use crate::{Pool, begin_write, sq};
use sakka_content::content::source_envelope::SourceEnvelope;

pub async fn enqueue_unpublish(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected_live_version: i64,
    request: &str,
) -> Result<Operation, DocumentError> {
    id(post)?;
    id(request)?;
    let mut tx = begin_write(pool).await?;
    let now = crate::sidebars::lock_queue(&mut tx).await?;
    let actor = WriteActor::hold(&mut tx, actor).await?;
    let previous: Option<i64> = sqlx::query_scalar(sq(
        "SELECT revision FROM publication_operations WHERE request_id=$1",
    ))
    .bind(request)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(revision) = previous {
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
            },
        )
        .await?;
        tx.commit().await?;
        return Ok(operation);
    }
    let (head, grant) = lock_head(&mut tx, &actor, post, HeadScope::Active).await?;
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
    let live = SourceEnvelope::parse(raw)?;
    let mut draft = live.draft();
    draft.metadata.draft = true;
    draft.metadata.publish_at = None;
    let envelope = live.apply(&draft)?;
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
        chrono::Utc::now().timestamp(),
    )
    .await?;
    let (operation, _) = admit_in(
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
        },
    )
    .await?;
    tx.commit().await?;
    Ok(operation)
}
