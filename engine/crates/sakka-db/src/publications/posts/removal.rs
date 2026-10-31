//! Captured removal takes a post out of public reach on admission and retains its source history.
use super::*;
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
    actor: &DocumentActor,
    post: &str,
    expected: &str,
    request: &str,
) -> Result<Operation, DocumentError> {
    id(post)?;
    id(request)?;
    let expected = revision(expected)?;
    let mut tx = begin_write(pool).await?;
    let now = crate::sidebars::lock_queue(&mut tx).await?;
    crate::post_documents::hold_credential(&mut tx, actor).await?;
    #[cfg(feature = "postgres")]
    let sql = "SELECT space,category,slug,owner_id,draft_revision FROM post_document_heads WHERE post_id=$1 FOR UPDATE";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT space,category,slug,owner_id,draft_revision FROM post_document_heads WHERE post_id=$1";
    let row: Option<(String, String, String, Option<i64>, i64)> = sqlx::query_as(sq(sql))
        .bind(post)
        .fetch_optional(&mut **tx)
        .await?;
    let (space, category, slug, owner, head) = row.ok_or(DocumentError::Missing)?;
    #[cfg(feature = "postgres")]
    let sql = "SELECT u.role,p.role,s.space_type FROM users u JOIN space_permissions p ON p.user_id=u.id JOIN spaces s ON s.slug=p.space_slug WHERE u.id=$1 AND p.space_slug=$2 FOR SHARE OF u,p,s";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT u.role,p.role,s.space_type FROM users u JOIN space_permissions p ON p.user_id=u.id JOIN spaces s ON s.slug=p.space_slug WHERE u.id=$1 AND p.space_slug=$2";
    let auth: Option<(String, String, String)> = sqlx::query_as(sq(sql))
        .bind(actor.user_id)
        .bind(&space)
        .fetch_optional(&mut **tx)
        .await?;
    let Some((global, role, kind)) = auth else {
        return Err(crate::post_documents::no_grant(&mut tx, &space).await?);
    };
    if !crate::permissions::is_write_role(&role)
        || kind != "blog"
        || (owner != Some(actor.user_id) && global != "admin")
    {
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
            || creator != Some(actor.user_id)
            || captured.as_ref() != Some(&input)
        {
            return Err(DocumentError::Conflict);
        }
        tx.commit().await?;
        return Ok(op);
    }
    if head != expected {
        return Err(DocumentError::Conflict);
    }
    let pending:Option<Operation>=sqlx::query_as(sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE resource_kind='post' AND resource_id=$1 AND status IN ('queued','building')")).bind(resource).fetch_optional(&mut **tx).await?;
    if let Some(op) = pending {
        if serde_json::from_str::<PostRemovalInput>(&op.snapshot_json)
            .ok()
            .as_ref()
            != Some(&input)
        {
            return Err(DocumentError::Conflict);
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
        return Err(DocumentError::Conflict);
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
    sqlx::query(sq("INSERT INTO publication_operations(id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) VALUES($1,$2,'post',$3,$4,$5,'queued',$6,$7)")).bind(&op.id).bind(request).bind(resource).bind(expected).bind(&op.snapshot_json).bind(now).bind(now).execute(&mut **tx).await?;
    sqlx::query(sq("INSERT INTO post_publication_claims(operation_id,post_id,requested_by,space,category,slug) VALUES($1,$2,$3,$4,$5,$6)")).bind(&op.id).bind(post).bind(actor.user_id).bind(space).bind(category).bind(slug).execute(&mut **tx).await?;
    sqlx::query(sq(
        "UPDATE post_document_heads SET deleted_at=$1 WHERE post_id=$2 AND draft_revision=$3",
    ))
    .bind(chrono::Utc::now().timestamp())
    .bind(post)
    .bind(expected)
    .execute(&mut **tx)
    .await?;
    sqlx::query(sq("UPDATE post_document_schedules SET state='cancelled' WHERE post_id=$1 AND state IN ('waiting','blocked')")).bind(post).execute(&mut **tx).await?;
    if currently_public(&mut tx, post).await? {
        let routes: Vec<(String, String, String)> = sqlx::query_as(sq(RETAINED_ROUTES))
            .bind(post)
            .bind(post)
            .fetch_all(&mut **tx)
            .await?;
        for route in routes {
            delete_index_row(&mut tx, route).await?;
        }
        withdraw_public_source(&mut tx, post).await?;
    }
    tx.commit().await?;
    Ok(op)
}
async fn delete_index_row(
    tx: &mut Tx<'_>,
    (space, category, slug): (String, String, String),
) -> Result<(), sqlx::Error> {
    sqlx::query(sq(
        "DELETE FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
pub(super) async fn promote_removal(
    tx: &mut Tx<'_>,
    op: &Operation,
    input: &PostRemovalInput,
) -> anyhow::Result<()> {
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
        delete_index_row(tx, (space, category, slug)).await?;
    }
    sqlx::query(sq("INSERT INTO post_public_retirements(post_id,retired_at) VALUES($1,$2) ON CONFLICT(post_id) DO NOTHING")).bind(&input.post_id).bind(chrono::Utc::now().timestamp_millis()).execute(&mut **tx).await?;
    Ok(())
}

/// Read this identity's captured publication status under current authoring access.
/// Tombstoned identities remain queryable so removal results can be reconciled.
pub async fn operation_for_actor(
    pool: &Pool,
    actor: &DocumentActor,
    post: &str,
    operation: &str,
) -> Result<Operation, DocumentError> {
    id(post)?;
    id(operation)?;
    let mut tx = pool.begin().await?;
    #[cfg(feature = "postgres")]
    let sql = "SELECT h.owner_id,u.role,p.role,s.space_type FROM post_document_heads h JOIN spaces s ON s.slug=h.space JOIN space_permissions p ON p.space_slug=h.space AND p.user_id=$1 JOIN users u ON u.id=p.user_id WHERE h.post_id=$2 FOR SHARE OF h,u,p,s";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT h.owner_id,u.role,p.role,s.space_type FROM post_document_heads h JOIN spaces s ON s.slug=h.space JOIN space_permissions p ON p.space_slug=h.space AND p.user_id=$1 JOIN users u ON u.id=p.user_id WHERE h.post_id=$2";
    let access: Option<(Option<i64>, String, String, String)> = sqlx::query_as(sq(sql))
        .bind(actor.user_id)
        .bind(post)
        .fetch_optional(&mut *tx)
        .await?;
    let Some((owner, global, role, kind)) = access else {
        return Err(DocumentError::Denied);
    };
    if !crate::permissions::is_write_role(&role)
        || kind != "blog"
        || (owner != Some(actor.user_id) && global != "admin")
    {
        return Err(DocumentError::Denied);
    }
    let op:Option<Operation>=sqlx::query_as(sq("SELECT o.id,o.resource_kind,o.resource_id,o.revision,o.snapshot_json,o.status,o.generation,o.details FROM publication_operations o JOIN post_publication_resources r ON r.id=o.resource_id AND r.post_id=$1 JOIN post_publication_claims c ON c.operation_id=o.id AND c.post_id=$2 WHERE o.resource_kind='post' AND o.id=$3")).bind(post).bind(post).bind(operation).fetch_optional(&mut *tx).await?;
    tx.commit().await?;
    op.ok_or(DocumentError::Missing)
}
