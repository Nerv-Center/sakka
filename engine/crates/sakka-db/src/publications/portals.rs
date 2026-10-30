//! Portal publications capture saved revisions in the same bounded durable
//! queue as pages and sidebars. Requests cannot alias another owner or revision.

use super::*;
use sakka_content::space_portal::PortalSnapshot;

pub(super) async fn input(pool: &Pool, op: &Operation) -> Result<PortalSnapshot> {
    let space: String = sqlx::query_scalar(crate::sq(
        "SELECT space_slug FROM space_portals WHERE id=$1",
    ))
    .bind(op.resource_id)
    .fetch_one(pool)
    .await?;
    Ok(PortalSnapshot {
        space,
        draft: serde_json::from_str(&op.snapshot_json)?,
        revision: op.revision,
    })
}

pub async fn latest_portal(pool: &Pool, space: &str) -> Result<Option<Operation>> {
    Ok(sqlx::query_as(crate::sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE resource_kind='space_portal' AND resource_id=(SELECT id FROM space_portals WHERE space_slug=$1) ORDER BY created_at DESC,id DESC LIMIT 1"))
        .bind(space).fetch_optional(pool).await?)
}

pub async fn enqueue_portal(
    pool: &Pool,
    space: &str,
    expected: i64,
    request_id: &str,
) -> Result<Option<Operation>> {
    let mut tx = pool.begin().await?;
    let operation = enqueue_portal_in(&mut tx, space, expected, request_id).await?;
    if operation.is_some() {
        tx.commit().await?;
    }
    Ok(operation)
}

/// Capture a Portal publication in the caller's authority transaction.
pub(crate) async fn enqueue_portal_in(
    tx: &mut crate::Transaction<'_>,
    space: &str,
    expected: i64,
    request_id: &str,
) -> Result<Option<Operation>> {
    let now = crate::sidebars::lock_queue(tx).await?;
    // Lock ownership before capture so deletion cannot race acceptance.
    sqlx::query(crate::sq("UPDATE spaces SET name=name WHERE slug=$1"))
        .bind(space)
        .execute(&mut **tx)
        .await?;
    let resource: Option<i64> = sqlx::query_scalar(crate::sq(
        "SELECT id FROM space_portals WHERE space_slug=$1",
    ))
    .bind(space)
    .fetch_optional(&mut **tx)
    .await?;
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query(crate::sq("INSERT INTO publication_operations (id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) SELECT $1,$2,'space_portal',id,revision,draft_json,'queued',$3,$4 FROM space_portals WHERE space_slug=$5 AND revision=$6 AND EXISTS (SELECT 1 FROM spaces WHERE slug=$7 AND space_type='blog') AND (SELECT COUNT(*) FROM publication_operations WHERE status IN ('queued','building')) < 64 ON CONFLICT DO NOTHING"))
        .bind(&id).bind(request_id).bind(now).bind(now).bind(space).bind(expected).bind(space).execute(&mut **tx).await?;
    let request: Option<(String, i64, i64)> = sqlx::query_as(crate::sq(
        "SELECT resource_kind,resource_id,revision FROM publication_operations WHERE request_id=$1",
    ))
    .bind(request_id)
    .fetch_optional(&mut **tx)
    .await?;
    if request.is_some_and(|(kind, id, revision)| {
        kind != "space_portal" || Some(id) != resource || revision != expected
    }) {
        return Ok(None);
    }
    let result:Option<Operation> = sqlx::query_as(crate::sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE resource_kind='space_portal' AND resource_id=$1 AND revision=$2 AND (request_id=$3 OR status IN ('queued','building')) ORDER BY created_at DESC,id DESC LIMIT 1"))
        .bind(resource).bind(expected).bind(request_id).fetch_optional(&mut **tx).await?;
    if let Some(op) = result.as_ref().filter(|op| op.id == id) {
        dependencies::capture(tx, op).await?;
    }
    Ok(result)
}
