//! Durable publication requests. Acceptance captures a saved snapshot; only a
//! caller holding the output writer may start, reconcile or finalize it.

use crate::{Db, Pool};
use anyhow::{Result, ensure};
use sakka_content::content::published_inputs::PostLocation;
use sakka_content::publication_operation::{PublicationOperation, PublicationStatus};
mod dependencies;
mod home_portal;
mod owned;
mod portals;
pub mod posts;
pub(crate) use home_portal::enqueue_home_portal_in;
pub use home_portal::latest_home_portal;
pub(crate) use owned::{enqueue_space_navigation_in, enqueue_space_page_in};
pub use owned::{latest_space_navigation, latest_space_page};
pub(crate) use portals::enqueue_portal_in;
pub use portals::latest_portal;

/// The source-file action completed by a post publication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PostAction {
    /// Make the captured revision live.
    Publish,
    /// Replace the live copy with a draft-marked revision.
    Unpublish,
    /// Remove the live source file.
    Remove,
}

/// Captured identity and message details for a completed post publication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SucceededPost {
    /// Stable identity independent of the source address.
    pub post_id: String,
    /// Address of the source file affected by the publication.
    pub location: PostLocation,
    /// The published address this publication replaced, when it differs.
    pub previous_location: Option<PostLocation>,
    /// Change made to the live source.
    pub action: PostAction,
    /// Title captured by the published or removed revision.
    pub title: String,
    /// Optional publication note captured at admission.
    pub note: Option<String>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Operation {
    pub id: String,
    pub resource_kind: String,
    pub resource_id: i64,
    pub revision: i64,
    pub snapshot_json: String,
    pub status: String,
    pub generation: Option<String>,
    pub details: Option<String>,
}

impl Operation {
    pub fn response(&self) -> Result<PublicationOperation> {
        let status: PublicationStatus =
            serde_json::from_value(serde_json::Value::String(self.status.clone()))?;
        Ok(PublicationOperation {
            id: self.id.clone(),
            revision: self.revision,
            status,
            details: self.details.clone(),
        })
    }
}

pub async fn get(pool: &Pool, id: &str) -> Result<Option<Operation>> {
    Ok(sqlx::query_as(crate::sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE id=$1"))
        .bind(id).fetch_optional(pool).await?)
}

pub async fn page_input(pool: &Pool, op: &Operation) -> Result<crate::page_drafts::PublishedPage> {
    ensure!(
        op.resource_kind == "page",
        "Unsupported publication resource"
    );
    let slug: String = sqlx::query_scalar(crate::sq(
        "SELECT slug FROM pages WHERE id=$1 AND mode='sections'",
    ))
    .bind(op.resource_id)
    .fetch_one(pool)
    .await?;
    Ok(crate::page_drafts::PublishedPage {
        slug,
        draft: serde_json::from_str(&op.snapshot_json)?,
        revision: op.revision,
    })
}

pub enum Input {
    PostRemoval(posts::PostRemovalInput),
    Post(sakka_content::content::published_inputs::PublishedPostInput),
    Page(crate::page_drafts::PublishedPage),
    Sidebar(sakka_content::sidebar_document::SidebarSnapshot),
    SpacePortal(sakka_content::space_portal::PortalSnapshot),
    SpacePage(sakka_content::space_page::SpacePageSnapshot),
    SpaceNavigation(sakka_content::navigation::NavigationSnapshot),
    HomePortal(sakka_content::home_portal::HomePortalSnapshot),
}

pub async fn input(pool: &Pool, op: &Operation) -> Result<Input> {
    if op.resource_kind == "post"
        && let Some(removal) = posts::removal_input(pool, op).await?
    {
        return Ok(Input::PostRemoval(removal));
    }
    if op.resource_kind == "post" {
        return Ok(Input::Post(posts::input(pool, op).await?));
    }
    if matches!(op.resource_kind.as_str(), "space_page" | "space_navigation") {
        return owned::input(pool, op).await;
    }
    if op.resource_kind == "space_portal" {
        return Ok(Input::SpacePortal(portals::input(pool, op).await?));
    }
    if op.resource_kind == "home_portal" {
        return Ok(Input::HomePortal(home_portal::input(op)?));
    }
    if op.resource_kind == "page" {
        return Ok(Input::Page(page_input(pool, op).await?));
    }
    ensure!(
        op.resource_kind == "sidebar",
        "Unsupported publication resource"
    );
    let slug: String = sqlx::query_scalar(crate::sq("SELECT slug FROM sidebars WHERE id=$1"))
        .bind(op.resource_id)
        .fetch_one(pool)
        .await?;
    Ok(Input::Sidebar(
        sakka_content::sidebar_document::SidebarSnapshot {
            slug,
            draft: serde_json::from_str(&op.snapshot_json)?,
        },
    ))
}

pub async fn latest_sidebar(pool: &Pool, slug: &str) -> Result<Option<Operation>> {
    Ok(sqlx::query_as(crate::sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE resource_kind='sidebar' AND resource_id=(SELECT id FROM sidebars WHERE slug=$1) ORDER BY created_at DESC,id DESC LIMIT 1"))
        .bind(slug).fetch_optional(pool).await?)
}

/// Capture one sidebar publication inside a caller-owned write transaction.
pub(crate) async fn enqueue_sidebar_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    slug: &str,
    expected: i64,
    request_id: &str,
) -> Result<Option<Operation>> {
    let id = uuid::Uuid::new_v4().to_string();
    let now = crate::sidebars::lock_queue(tx).await?;
    sqlx::query(crate::sq("INSERT INTO publication_operations (id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) SELECT $1,$2,'sidebar',id,revision,draft_json,'queued',$3,$4 FROM sidebars WHERE slug=$5 AND revision=$6 AND (SELECT COUNT(*) FROM publication_operations WHERE status IN ('queued','building')) < 64 ON CONFLICT DO NOTHING"))
        .bind(&id).bind(request_id).bind(now).bind(now).bind(slug).bind(expected).execute(&mut **tx).await?;
    let request: Option<(String, i64, i64)> = sqlx::query_as(crate::sq(
        "SELECT resource_kind,resource_id,revision FROM publication_operations WHERE request_id=$1",
    ))
    .bind(request_id)
    .fetch_optional(&mut **tx)
    .await?;
    let resource: Option<i64> =
        sqlx::query_scalar(crate::sq("SELECT id FROM sidebars WHERE slug=$1"))
            .bind(slug)
            .fetch_optional(&mut **tx)
            .await?;
    if request.is_some_and(|(kind, resource_id, revision)| {
        kind != "sidebar" || Some(resource_id) != resource || revision != expected
    }) {
        return Ok(None);
    }
    let result:Option<Operation>=sqlx::query_as(crate::sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE resource_kind='sidebar' AND resource_id=$1 AND revision=$2 AND (request_id=$3 OR status IN ('queued','building')) ORDER BY created_at DESC,id DESC LIMIT 1"))
        .bind(resource).bind(expected).bind(request_id).fetch_optional(&mut **tx).await?;
    if let Some(op) = result.as_ref().filter(|op| op.id == id) {
        dependencies::capture(tx, op).await?;
    }
    Ok(result)
}

pub async fn latest_page(pool: &Pool, slug: &str) -> Result<Option<Operation>> {
    Ok(sqlx::query_as(crate::sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE resource_kind='page' AND resource_id=(SELECT id FROM pages WHERE slug=$1) ORDER BY created_at DESC,id DESC LIMIT 1"))
        .bind(slug).fetch_optional(pool).await?)
}

/// Capture one page publication within the caller's write transaction. One INSERT
/// captures the requested revision and enforces cross-process exclusion. A retry
/// may recover an earlier operation after the draft changes.
pub(crate) async fn enqueue_page_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    slug: &str,
    expected: i64,
    request_id: &str,
) -> Result<Option<Operation>> {
    let now = sakka_content::dates::now_millis();
    let id = uuid::Uuid::new_v4().to_string();
    // Serialize queue admission across processes, including its global bound,
    // and give submissions a stable order even within one clock millisecond.
    let now: i64 = sqlx::query_scalar(crate::sq("UPDATE publication_queue_state SET last_created_at=CASE WHEN last_created_at >= $1 THEN last_created_at+1 ELSE $2 END WHERE id=1 RETURNING last_created_at"))
        .bind(now).bind(now).fetch_one(&mut **tx).await?;
    // Serialize request capture with deletion of this resource on both DBs.
    sqlx::query(crate::sq(
        "UPDATE pages SET id=id WHERE slug=$1 AND mode='sections'",
    ))
    .bind(slug)
    .execute(&mut **tx)
    .await?;
    sqlx::query(crate::sq("INSERT INTO publication_operations (id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) SELECT $1,$2,'page',p.id,d.revision,d.draft_json,'queued',$3,$4 FROM page_drafts d JOIN pages p ON p.id=d.page_id WHERE p.slug=$5 AND p.mode='sections' AND d.revision=$6 AND (SELECT COUNT(*) FROM publication_operations WHERE status IN ('queued','building')) < 64 ON CONFLICT DO NOTHING"))
        .bind(&id).bind(request_id).bind(now).bind(now).bind(slug).bind(expected).execute(&mut **tx).await?;
    // A request ID bound to something else must never alias this resource.
    let request: Option<(String, i64, i64)> = sqlx::query_as(crate::sq(
        "SELECT resource_kind,resource_id,revision FROM publication_operations WHERE request_id=$1",
    ))
    .bind(request_id)
    .fetch_optional(&mut **tx)
    .await?;
    let resource: Option<i64> = sqlx::query_scalar(crate::sq(
        "SELECT id FROM pages WHERE slug=$1 AND mode='sections'",
    ))
    .bind(slug)
    .fetch_optional(&mut **tx)
    .await?;
    if request.is_some_and(|(kind, resource_id, revision)| {
        kind != "page" || Some(resource_id) != resource || revision != expected
    }) {
        return Ok(None);
    }
    let result:Option<Operation> = sqlx::query_as(crate::sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE resource_kind='page' AND resource_id=$1 AND revision=$2 AND (request_id=$3 OR status IN ('queued','building')) ORDER BY created_at DESC,id DESC LIMIT 1"))
        .bind(resource).bind(expected).bind(request_id).fetch_optional(&mut **tx).await?;
    if let Some(op) = result.as_ref().filter(|op| op.id == id) {
        dependencies::capture(tx, op).await?;
    }
    Ok(result)
}

pub async fn building(pool: &Pool) -> Result<Vec<Operation>> {
    Ok(sqlx::query_as(crate::sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE status='building' ORDER BY created_at,id"))
        .fetch_all(pool).await?)
}

pub async fn next_queued_id(pool: &Pool) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(crate::sq("SELECT id FROM publication_operations WHERE status='queued' ORDER BY created_at,id LIMIT 1"))
        .fetch_optional(pool).await?)
}

/// Whether any publication is not over, also one that a build left unfinished.
pub async fn any_pending(pool: &Pool) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM publication_operations WHERE status IN ('queued','building'))",
    )
    .fetch_one(pool)
    .await?)
}

pub async fn start(pool: &Pool, id: &str, generation: &str) -> Result<()> {
    let mut tx = crate::begin_write(pool).await?;
    let changed = sqlx::query(crate::sq("UPDATE publication_operations SET status='building',generation=$1,updated_at=$2 WHERE id=$3 AND status='queued'"))
        .bind(generation).bind(sakka_content::dates::now_millis()).bind(id).execute(&mut **tx).await?;
    ensure!(changed.rows_affected() == 1, "Publication was not queued");
    tx.commit().await?;
    Ok(())
}

pub async fn requeue(pool: &Pool, id: &str) -> Result<()> {
    let mut tx = crate::content_references::begin_write(pool).await?;
    ensure!(
        !activated_in(&mut tx, id).await?,
        "Activated post publication must be reconciled"
    );
    sqlx::query(crate::sq("UPDATE publication_operations SET status='queued',generation=NULL,updated_at=$1 WHERE id=$2 AND status='building'"))
        .bind(sakka_content::dates::now_millis()).bind(id).execute(&mut **tx).await?;
    tx.commit().await?;
    Ok(())
}

async fn activated_in(tx: &mut sqlx::Transaction<'_, Db>, id: &str) -> Result<bool> {
    let activated: i64 = sqlx::query_scalar(crate::sq("SELECT COUNT(*) FROM publication_operations o JOIN post_export_generations g ON g.generation=o.generation JOIN post_export_state s ON s.active_generation=g.generation WHERE o.id=$1 AND o.resource_kind='post' AND o.status='building' AND g.finalized=TRUE"))
        .bind(id).fetch_one(&mut **tx).await?;
    Ok(activated != 0)
}

/// Lock the space `op` publishes in until `tx` ends, as weakly as the foreign
/// key checks of its rows do. A change of the space's policies and a change of
/// who may read one of its drafts lock the space first, then the build state or
/// the post. Publishing changes those before its foreign keys are checked, so
/// it asks for the space here, while it holds nothing the others need.
#[cfg(feature = "postgres")]
async fn lock_space_of(tx: &mut sqlx::Transaction<'_, Db>, op: &Operation) -> Result<()> {
    let space = match op.resource_kind.as_str() {
        "post" => {
            "SELECT h.space FROM post_document_heads h
               JOIN post_publication_resources r ON r.post_id=h.post_id WHERE r.id=$1"
        }
        "space_page" => "SELECT space_slug FROM space_pages WHERE id=$1",
        "space_navigation" => "SELECT space_slug FROM space_navigation WHERE id=$1",
        "space_portal" => "SELECT space_slug FROM space_portals WHERE id=$1",
        _ => return Ok(()),
    };
    let sql = format!("SELECT slug FROM spaces WHERE slug IN ({space}) FOR KEY SHARE");
    sqlx::query(crate::sq(&sql))
        .bind(op.resource_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Finalize the immutable request, never today's draft. The output generation
/// must already be active and the caller must still own its writer lock.
pub async fn succeed(pool: &Pool, id: &str) -> Result<Option<SucceededPost>> {
    let mut tx = crate::content_references::begin_write(pool).await?;
    let op: Operation = sqlx::query_as(crate::sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE id=$1"))
        .bind(id).fetch_one(&mut **tx).await?;
    if op.resource_kind == "post" && op.status == "succeeded" {
        tx.commit().await?;
        return Ok(None);
    }
    ensure!(op.status == "building", "Publication was not building");
    #[cfg(feature = "postgres")]
    lock_space_of(&mut tx, &op).await?;
    if op.resource_kind == "post" {
        let succeeded = posts::promote(&mut tx, &op).await?;
        sqlx::query(crate::sq("UPDATE publication_operations SET status='succeeded',updated_at=$1,details=NULL WHERE id=$2 AND status='building'"))
            .bind(sakka_content::dates::now_millis()).bind(id).execute(&mut **tx).await?;
        posts::reconcile_routes(&mut tx).await?;
        prune(&mut tx).await?;
        tx.commit().await?;
        return Ok(Some(succeeded));
    }
    let sql = match op.resource_kind.as_str() {
        "page" => "UPDATE page_drafts SET published_json=$1,published_revision=$2 WHERE page_id=$3",
        "sidebar" => "UPDATE sidebars SET published_json=$1,published_revision=$2 WHERE id=$3",
        "space_portal" => {
            "UPDATE space_portals SET published_json=$1,published_revision=$2 WHERE id=$3"
        }
        "space_page" => {
            "UPDATE space_pages SET published_json=$1,published_revision=$2 WHERE id=$3"
        }
        "space_navigation" => {
            "UPDATE space_navigation SET published_json=$1,published_revision=$2 WHERE id=$3"
        }
        "home_portal" => {
            "UPDATE home_portal SET published_json=$1,published_revision=$2 WHERE id=$3"
        }
        _ => anyhow::bail!("Unsupported publication resource"),
    };
    let changed = sqlx::query(crate::sq(sql))
        .bind(&op.snapshot_json)
        .bind(op.revision)
        .bind(op.resource_id)
        .execute(&mut **tx)
        .await?;
    ensure!(
        changed.rows_affected() == 1,
        "Published page no longer exists"
    );
    sqlx::query(crate::sq("UPDATE publication_operations SET status='succeeded',updated_at=$1,details=NULL WHERE id=$2 AND status='building'"))
        .bind(sakka_content::dates::now_millis()).bind(id).execute(&mut **tx).await?;
    if op.resource_kind == "sidebar" {
        crate::sidebars::reserve(&mut tx, op.resource_id).await?;
    }
    if matches!(op.resource_kind.as_str(), "space_page" | "space_navigation") {
        owned::promote(&mut tx, &op).await?;
    } else {
        crate::content_dependencies::promote(&mut tx, &op.resource_kind, op.resource_id).await?;
    }
    prune(&mut tx).await?;
    tx.commit().await?;
    Ok(None)
}

/// Only fixed, non-sensitive diagnostic messages belong in public status.
pub async fn terminal(pool: &Pool, id: &str, status: &str, details: &str) -> Result<()> {
    ensure!(
        matches!(status, "failed" | "interrupted"),
        "Invalid terminal status"
    );
    let mut tx = crate::content_references::begin_write(pool).await?;
    ensure!(
        !activated_in(&mut tx, id).await?,
        "Activated post publication must be reconciled"
    );
    sqlx::query(crate::sq("UPDATE publication_operations SET status=$1,details=$2,updated_at=$3 WHERE id=$4 AND status IN ('queued','building')"))
        .bind(status).bind(details).bind(sakka_content::dates::now_millis()).bind(id).execute(&mut **tx).await?;
    let sidebar: Option<i64> = sqlx::query_scalar(crate::sq(
        "SELECT resource_id FROM publication_operations WHERE id=$1 AND resource_kind='sidebar'",
    ))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(sidebar) = sidebar {
        crate::sidebars::reserve(&mut tx, sidebar).await?;
    }
    if let Some((kind,resource))=sqlx::query_as::<_,(String,i64)>(crate::sq("SELECT resource_kind,resource_id FROM publication_operations WHERE id=$1 AND status IN ('failed','interrupted')")).bind(id).fetch_optional(&mut **tx).await? {
        crate::content_dependencies::clear(&mut tx,&kind,resource,"pending").await?;
        if kind=="space_page" {crate::space_pages::reserve(&mut tx,resource).await?;}
    }
    posts::reconcile_routes(&mut tx).await?;
    prune(&mut tx).await?;
    tx.commit().await?;
    Ok(())
}

async fn prune(tx: &mut sqlx::Transaction<'_, Db>) -> Result<()> {
    // Active snapshots survive pruning. Retain 100 completed operations across
    // resources, including deleted resources, rather than growing per page.
    sqlx::query(crate::sq("DELETE FROM publication_operations WHERE id IN (SELECT id FROM publication_operations WHERE status NOT IN ('queued','building') ORDER BY updated_at DESC,id DESC LIMIT 2147483647 OFFSET 100)"))
        .execute(&mut **tx).await?;
    Ok(())
}

#[cfg(test)]
#[cfg(feature = "postgres")]
mod lock_order_tests;
#[cfg(test)]
mod tests;
