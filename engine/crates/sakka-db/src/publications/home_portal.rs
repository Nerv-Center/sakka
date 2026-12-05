//! Home Portal publications capture a saved revision in the same bounded
//! durable queue as pages and space Portals. A request id cannot alias
//! another resource or revision.

use super::*;
use sakka_content::home_portal::HomePortalSnapshot;

pub(super) fn input(op: &Operation) -> Result<HomePortalSnapshot> {
    Ok(HomePortalSnapshot {
        draft: serde_json::from_str(&op.snapshot_json)?,
        revision: op.revision,
    })
}

pub async fn latest_home_portal(pool: &Pool) -> Result<Option<Operation>> {
    Ok(sqlx::query_as(crate::sq(
        "SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE resource_kind='home_portal' AND resource_id=1 ORDER BY created_at DESC,id DESC LIMIT 1",
    ))
    .fetch_optional(pool)
    .await?)
}

pub(crate) async fn enqueue_home_portal_in(
    tx: &mut crate::Transaction<'_>,
    expected: i64,
    request_id: &str,
) -> Result<Option<Operation>> {
    let now = crate::sidebars::lock_queue(tx).await?;
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query(crate::sq(
        "INSERT INTO publication_operations (id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) SELECT $1,$2,'home_portal',id,revision,draft_json,'queued',$3,$4 FROM home_portal WHERE id=1 AND revision=$5 AND (SELECT COUNT(*) FROM publication_operations WHERE status IN ('queued','building')) < 64 ON CONFLICT DO NOTHING",
    ))
    .bind(&id)
    .bind(request_id)
    .bind(now)
    .bind(now)
    .bind(expected)
    .execute(&mut **tx)
    .await?;
    let request: Option<(String, i64, i64)> = sqlx::query_as(crate::sq(
        "SELECT resource_kind,resource_id,revision FROM publication_operations WHERE request_id=$1",
    ))
    .bind(request_id)
    .fetch_optional(&mut **tx)
    .await?;
    if request.is_some_and(|(kind, resource, revision)| {
        kind != "home_portal" || resource != 1 || revision != expected
    }) {
        return Ok(None);
    }
    let result: Option<Operation> = sqlx::query_as(crate::sq(
        "SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE resource_kind='home_portal' AND resource_id=1 AND revision=$1 AND (request_id=$2 OR status IN ('queued','building')) ORDER BY created_at DESC,id DESC LIMIT 1",
    ))
    .bind(expected)
    .bind(request_id)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(op) = result.as_ref().filter(|op| op.id == id) {
        dependencies::capture(tx, op).await?;
    }
    Ok(result)
}
