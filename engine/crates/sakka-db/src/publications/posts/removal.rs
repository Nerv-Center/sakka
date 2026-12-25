//! Captured removal takes a post out of public reach on admission and retains its source history.
use super::*;
use crate::content_references::{self, ReferenceState};
use crate::post_documents::is_withdrawn_in;
use crate::publications::{PostAction, SucceededPost};
use serde::{Deserialize, Serialize};
const RETAINED_ROUTES: &str = "SELECT space,category,slug FROM post_route_reservations WHERE post_id=$1 UNION SELECT space,category,slug FROM post_document_heads WHERE post_id=$2";
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostRemovalKind {
    PostRemoval,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostRemovalInput {
    pub kind: PostRemovalKind,
    pub version: u8,
    pub post_id: String,
    pub revision: String,
}
pub async fn removal_input(
    pool: &Pool,
    op: &Operation,
) -> Result<Option<PostRemovalInput>, DocumentError> {
    let json: serde_json::Value =
        serde_json::from_str(&op.snapshot_json).map_err(|e| DocumentError::Storage(e.into()))?;
    if json.get("kind").is_none() {
        return Ok(None);
    }
    let input: PostRemovalInput =
        serde_json::from_value(json).map_err(|e| DocumentError::Storage(e.into()))?;
    id(&input.post_id)?;
    let rev = revision(&input.revision)?;
    if input.version != 1 || op.resource_kind != "post" || op.revision != rev {
        return Err(stored("Invalid post removal capture"));
    }
    let claim:Option<String>=sqlx::query_scalar(sq("SELECT c.post_id FROM post_publication_claims c JOIN post_publication_resources r ON r.post_id=c.post_id WHERE c.operation_id=$1 AND r.id=$2")).bind(&op.id).bind(op.resource_id).fetch_optional(pool).await?;
    if claim.as_deref() != Some(&input.post_id) {
        return Err(stored("Post removal identity mismatch"));
    }
    Ok(Some(input))
}
/// Admit a captured removal and cancel private authoring schedules in the same transaction.
pub async fn enqueue_post_removal(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
    request: &str,
) -> Result<Operation, DocumentError> {
    enqueue_post_removal_audited(pool, actor, post, expected, request, None).await
}

/// [`enqueue_post_removal`] that also commits `audit`, by the checked actor,
/// with a newly queued removal, on the post's address. A replayed request, or
/// one that joins a queued removal, writes no row.
pub async fn enqueue_post_removal_audited(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
    request: &str,
    audit: Option<crate::audit::PostEntry<'_>>,
) -> Result<Operation, DocumentError> {
    id(post)?;
    id(request)?;
    let expected = revision(expected)?;
    let mut tx = begin_write(pool).await?;
    let now = crate::sidebars::lock_queue(&mut tx).await?;
    let actor = WriteActor::hold(&mut tx, actor).await?;
    let (head, grant) = lock_visible_head(&mut tx, &actor, post, HeadScope::Retained).await?;
    if !grant.may_write_post(actor.user_id(), head.owner_id) {
        return Err(DocumentError::Denied);
    }
    sqlx::query(sq("INSERT INTO post_publication_resources(post_id) VALUES($1) ON CONFLICT(post_id) DO NOTHING")).bind(post).execute(&mut **tx).await?;
    let resource: i64 = sqlx::query_scalar(sq(
        "SELECT id FROM post_publication_resources WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(&mut **tx)
    .await?;
    let old:Option<Operation>=sqlx::query_as(sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE request_id=$1")).bind(request).fetch_optional(&mut **tx).await?;
    let input = PostRemovalInput {
        kind: PostRemovalKind::PostRemoval,
        version: 1,
        post_id: post.into(),
        revision: expected.to_string(),
    };
    if let Some(op) = old {
        let creator: Option<i64> = sqlx::query_scalar(sq(
            "SELECT requested_by FROM post_publication_claims WHERE operation_id=$1",
        ))
        .bind(&op.id)
        .fetch_optional(&mut **tx)
        .await?;
        let captured = serde_json::from_str::<PostRemovalInput>(&op.snapshot_json).ok();
        if op.resource_kind != "post"
            || op.resource_id != resource
            || creator != Some(actor.user_id())
            || captured.as_ref() != Some(&input)
        {
            return Err(DocumentError::Conflict);
        }
        tx.commit().await?;
        return Ok(op);
    }
    if head.draft_revision != expected {
        return Err(DocumentError::Conflict);
    }
    let pending:Option<Operation>=sqlx::query_as(sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE resource_kind='post' AND resource_id=$1 AND status IN ('queued','building')")).bind(resource).fetch_optional(&mut **tx).await?;
    if let Some(op) = pending {
        if serde_json::from_str::<PostRemovalInput>(&op.snapshot_json)
            .ok()
            .as_ref()
            != Some(&input)
        {
            return Err(DocumentError::PublishingInProgress);
        }
        tx.commit().await?;
        return Ok(op);
    }
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM publication_operations WHERE status IN ('queued','building')",
    )
    .fetch_one(&mut **tx)
    .await?;
    if count >= 64 {
        return Err(DocumentError::QueueFull);
    }
    let op = Operation {
        id: uuid::Uuid::new_v4().to_string(),
        resource_kind: "post".into(),
        resource_id: resource,
        revision: expected,
        snapshot_json: serde_json::to_string(&input)
            .map_err(|e| DocumentError::Storage(e.into()))?,
        status: "queued".into(),
        generation: None,
        details: None,
    };
    // A restore publishes the live version again. The one of a post that was off
    // the site before still says that it is public. An earlier removal took a
    // deleted post off the site, so that says nothing about it.
    if head.deleted_at.is_none()
        && let Some(live) = head.live_version
        && is_withdrawn_in(&mut tx, post).await?
    {
        let location = PostLocation {
            space: head.space.clone(),
            category: head.category.clone(),
            slug: head.slug.clone(),
        };
        record_unpublished_in(&mut tx, post, &location, live, actor.user_id()).await?;
    }
    // Read before the row goes, which says whether its time is refused.
    let was_public = currently_public(&mut tx, post).await?;
    let published: Option<(String, String, String)> = sqlx::query_as(sq(
        "SELECT space,category,slug FROM post_published_sources WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some((space, category, slug)) = published
        && (space.as_str(), category.as_str(), slug.as_str())
            != (
                head.space.as_str(),
                head.category.as_str(),
                head.slug.as_str(),
            )
    {
        retire_earlier_trash_in(&mut tx, &space, &category, &slug)
            .await
            .map_err(removal_error)?;
        crate::posts::remove_row_in(&mut tx, &space, &category, &slug, ReferenceState::Trashed)
            .await
            .map_err(removal_error)?;
    }
    retire_earlier_trash_in(&mut tx, &head.space, &head.category, &head.slug)
        .await
        .map_err(removal_error)?;
    crate::posts::remove_row_in(
        &mut tx,
        &head.space,
        &head.category,
        &head.slug,
        ReferenceState::Trashed,
    )
    .await
    .map_err(removal_error)?;
    sqlx::query(sq("INSERT INTO publication_operations(id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) VALUES($1,$2,'post',$3,$4,$5,'queued',$6,$7)")).bind(&op.id).bind(request).bind(resource).bind(expected).bind(&op.snapshot_json).bind(now).bind(now).execute(&mut **tx).await?;
    sqlx::query(sq("INSERT INTO post_publication_claims(operation_id,post_id,requested_by,space,category,slug) VALUES($1,$2,$3,$4,$5,$6)")).bind(&op.id).bind(post).bind(actor.user_id()).bind(&head.space).bind(&head.category).bind(&head.slug).execute(&mut **tx).await?;
    sqlx::query(sq(
        "UPDATE post_document_heads SET deleted_at=$1 WHERE post_id=$2 AND draft_revision=$3",
    ))
    .bind(sakka_content::dates::now_seconds())
    .bind(post)
    .bind(expected)
    .execute(&mut **tx)
    .await?;
    sqlx::query(sq("UPDATE post_document_schedules SET state='cancelled' WHERE post_id=$1 AND state IN ('waiting','blocked')")).bind(post).execute(&mut **tx).await?;
    if was_public {
        withdraw_public_source(&mut tx, post).await?;
    }
    if let Some(entry) = audit {
        entry
            .log_in(
                &mut tx,
                actor.account_id(),
                &head.space,
                &head.category,
                &head.slug,
            )
            .await
            .map_err(DocumentError::Storage)?;
    }
    tx.commit().await?;
    Ok(op)
}
async fn retire_earlier_trash_in(
    tx: &mut Tx<'_>,
    space: &str,
    category: &str,
    slug: &str,
) -> anyhow::Result<()> {
    if let Some(reference) = content_references::owned(
        &mut **tx,
        "post",
        space,
        category,
        slug,
        ReferenceState::Trashed,
    )
    .await?
    {
        content_references::set_state(tx, &reference.key, ReferenceState::Deleted).await?;
        crate::posts::forget_trashed_author_in(tx, &reference.key).await?;
    }
    Ok(())
}

fn removal_error(error: anyhow::Error) -> DocumentError {
    match error.downcast_ref::<sqlx::Error>() {
        Some(sqlx::Error::Protocol(_)) => DocumentError::InUse,
        _ => DocumentError::Storage(error),
    }
}
pub(super) async fn promote_removal(
    tx: &mut Tx<'_>,
    op: &Operation,
    input: &PostRemovalInput,
) -> anyhow::Result<SucceededPost> {
    anyhow::ensure!(
        input.version == 1 && input.revision == op.revision.to_string(),
        "Invalid removal capture"
    );
    let claim:Option<String>=sqlx::query_scalar(sq("SELECT c.post_id FROM post_publication_claims c JOIN post_publication_resources r ON r.post_id=c.post_id WHERE c.operation_id=$1 AND r.id=$2")).bind(&op.id).bind(op.resource_id).fetch_optional(&mut **tx).await?;
    anyhow::ensure!(
        claim.as_deref() == Some(input.post_id.as_str()),
        "Removal claim mismatch"
    );
    let generation = op
        .generation
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("Removal generation missing"))?;
    let active: Option<String> =
        sqlx::query_scalar("SELECT active_generation FROM post_export_state WHERE id=1")
            .fetch_one(&mut **tx)
            .await?;
    anyhow::ensure!(
        active.as_deref() == Some(generation),
        "Removal generation is not active"
    );
    let receipt = crate::post_exports::get_in(tx, generation)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Removal export receipt missing"))?;
    anyhow::ensure!(
        receipt.finalized
            && !receipt
                .overlay
                .posts
                .iter()
                .any(|p| p.post_id == input.post_id)
            && !receipt.exported_post_ids.contains(&input.post_id),
        "Removal exports are not finalized"
    );
    let (space, category, slug, note): (String, String, String, Option<String>) = sqlx::query_as(
        sq("SELECT space,category,slug,note FROM post_publication_claims WHERE operation_id=$1"),
    )
    .bind(&op.id)
    .fetch_one(&mut **tx)
    .await?;
    let published: Option<(String, String, String)> = sqlx::query_as(sq(
        "SELECT space,category,slug FROM post_published_sources WHERE post_id=$1",
    ))
    .bind(&input.post_id)
    .fetch_optional(&mut **tx)
    .await?;
    let (space, category, slug) = published.unwrap_or((space, category, slug));
    let raw: Option<String> = sqlx::query_scalar(sq(
        "SELECT raw_post FROM post_document_revisions WHERE post_id=$1 AND revision=$2",
    ))
    .bind(&input.post_id)
    .bind(op.revision)
    .fetch_optional(&mut **tx)
    .await?;
    let title = raw
        .and_then(|raw| SourceEnvelope::parse(raw).ok())
        .map(|envelope| envelope.metadata().title.clone())
        .unwrap_or_default();
    let succeeded = SucceededPost {
        post_id: input.post_id.clone(),
        location: PostLocation {
            space,
            category,
            slug,
        },
        previous_location: None,
        action: PostAction::Remove,
        title,
        note,
    };
    let routes: Vec<(String, String, String)> = sqlx::query_as(sq(RETAINED_ROUTES))
        .bind(&input.post_id)
        .bind(&input.post_id)
        .fetch_all(&mut **tx)
        .await?;
    for (space, category, slug) in routes {
        anyhow::ensure!(
            receipt.overlay.suppressed.contains(&PostLocation {
                space: space.clone(),
                category: category.clone(),
                slug: slug.clone()
            }),
            "Removal receipt does not suppress retained location"
        );
    }
    sqlx::query(sq("INSERT INTO post_public_retirements(post_id,retired_at) VALUES($1,$2) ON CONFLICT(post_id) DO NOTHING")).bind(&input.post_id).bind(sakka_content::dates::now_millis()).execute(&mut **tx).await?;
    Ok(succeeded)
}

/// Read this identity's captured publication status under current authoring access.
/// Tombstoned identities remain queryable so removal results can be reconciled.
/// A caller with no grant gets `Missing` for a missing post or a private space and
/// `Denied` in a readable space.
pub async fn operation_for_actor(
    pool: &Pool,
    actor: &crate::post_documents::DocumentReader,
    post: &str,
    operation: &str,
) -> Result<Operation, DocumentError> {
    id(post)?;
    id(operation)?;
    let mut tx = pool.begin().await?;
    let head: Option<(String, Option<i64>)> = sqlx::query_as(sq(
        "SELECT space,owner_id FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_optional(&mut *tx)
    .await?;
    let (space, owner) = head.ok_or(DocumentError::Missing)?;
    let grant = crate::grant_authority::space_grant(&mut tx, actor.user_id, &space).await?;
    if !grant.may_write_post(actor.user_id, owner) {
        return Err(DocumentError::Denied);
    }
    let op:Option<Operation>=sqlx::query_as(sq("SELECT o.id,o.resource_kind,o.resource_id,o.revision,o.snapshot_json,o.status,o.generation,o.details FROM publication_operations o JOIN post_publication_resources r ON r.id=o.resource_id AND r.post_id=$1 JOIN post_publication_claims c ON c.operation_id=o.id AND c.post_id=$2 WHERE o.resource_kind='post' AND o.id=$3")).bind(post).bind(post).bind(operation).fetch_optional(&mut *tx).await?;
    tx.commit().await?;
    op.ok_or(DocumentError::Missing)
}
