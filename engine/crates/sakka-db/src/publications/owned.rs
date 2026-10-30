//! Captured owned-page and menu revisions share the durable publication queue.
use super::*;
use crate::{content_dependencies as dependencies, content_references};
use sakka_content::{
    navigation::{ContentKey, LinkDestination, NavigationDraft, NavigationSnapshot},
    space_page::{SpacePageDraft, SpacePageSnapshot},
};

pub async fn enqueue_space_page(
    pool: &Pool,
    space: &str,
    key: &str,
    expected: i64,
    request: &str,
) -> Result<Option<Operation>> {
    enqueue(pool, "space_page", space, Some(key), expected, request).await
}

/// Capture a supporting-Page publication in the caller's authority transaction.
pub(crate) async fn enqueue_space_page_in(
    tx: &mut crate::Transaction<'_>,
    space: &str,
    key: &str,
    expected: i64,
    request: &str,
) -> Result<Option<Operation>> {
    enqueue_in(tx, "space_page", space, Some(key), expected, request).await
}
pub async fn enqueue_space_navigation(
    pool: &Pool,
    space: &str,
    expected: i64,
    request: &str,
) -> Result<Option<Operation>> {
    enqueue(pool, "space_navigation", space, None, expected, request).await
}
/// Capture a navigation revision inside the caller's authority transaction.
pub(crate) async fn enqueue_space_navigation_in(
    tx: &mut crate::Transaction<'_>,
    space: &str,
    expected: i64,
    request: &str,
) -> Result<Option<Operation>> {
    enqueue_in(tx, "space_navigation", space, None, expected, request).await
}
pub async fn latest_space_page(pool: &Pool, space: &str, key: &str) -> Result<Option<Operation>> {
    Ok(sqlx::query_as(crate::sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE resource_kind='space_page' AND resource_id=(SELECT id FROM space_pages WHERE space_slug=$1 AND page_key=$2) ORDER BY created_at DESC,id DESC LIMIT 1"))
        .bind(space).bind(key).fetch_optional(pool).await?)
}
pub async fn latest_space_navigation(pool: &Pool, space: &str) -> Result<Option<Operation>> {
    Ok(sqlx::query_as(crate::sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE resource_kind='space_navigation' AND resource_id=(SELECT id FROM space_navigation WHERE space_slug=$1) ORDER BY created_at DESC,id DESC LIMIT 1"))
        .bind(space).fetch_optional(pool).await?)
}

async fn enqueue(
    pool: &Pool,
    kind: &str,
    space: &str,
    key: Option<&str>,
    expected: i64,
    request: &str,
) -> Result<Option<Operation>> {
    let mut tx = pool.begin().await?;
    let operation = enqueue_in(&mut tx, kind, space, key, expected, request).await?;
    if operation.is_some() {
        tx.commit().await?;
    }
    Ok(operation)
}

async fn enqueue_in(
    tx: &mut crate::Transaction<'_>,
    kind: &str,
    space: &str,
    key: Option<&str>,
    expected: i64,
    request: &str,
) -> Result<Option<Operation>> {
    let now = crate::sidebars::lock_queue(tx).await?;
    crate::space_pages::require_blog(&mut **tx, space).await?;
    let resource: Option<(i64, i64, String)> = if kind == "space_page" {
        sqlx::query_as(crate::sq(
            "SELECT id,revision,draft_json FROM space_pages WHERE space_slug=$1 AND page_key=$2",
        ))
        .bind(space)
        .bind(key)
        .fetch_optional(&mut **tx)
        .await?
    } else {
        sqlx::query_as(crate::sq(
            "SELECT id,revision,draft_json FROM space_navigation WHERE space_slug=$1",
        ))
        .bind(space)
        .fetch_optional(&mut **tx)
        .await?
    };
    let Some((id, revision, json)) = resource else {
        return Ok(None);
    };
    let existing:Option<Operation>=sqlx::query_as(crate::sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE request_id=$1"))
        .bind(request).fetch_optional(&mut **tx).await?;
    if let Some(op) = existing {
        return Ok(
            (op.resource_kind == kind && op.resource_id == id && op.revision == expected)
                .then_some(op),
        );
    }
    let pending:Option<Operation>=sqlx::query_as(crate::sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE resource_kind=$1 AND resource_id=$2 AND status IN ('queued','building')"))
        .bind(kind).bind(id).fetch_optional(&mut **tx).await?;
    if let Some(op) = pending {
        return Ok((op.revision == expected).then_some(op));
    }
    if revision != expected {
        return Ok(None);
    }
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM publication_operations WHERE status IN ('queued','building')",
    )
    .fetch_one(&mut **tx)
    .await?;
    if count >= 64 {
        return Ok(None);
    }
    if kind == "space_page" {
        let draft: SpacePageDraft = serde_json::from_str(&json)?;
        draft.validate(space)?;
        dependencies::guard_sections(tx, key.expect("page key"), kind, id, &draft.document).await?;
        dependencies::capture(
            tx,
            kind,
            id,
            space,
            &dependencies::document_links(&draft.document)?,
            Some((key.unwrap(), &draft.document)),
        )
        .await?;
    } else {
        let draft: NavigationDraft = serde_json::from_str(&json)?;
        draft.validate()?;
        let links: Vec<_> = draft
            .menus
            .values()
            .flatten()
            .map(|item| LinkDestination {
                target: item.target.clone(),
                section_id: item.section_id.clone(),
            })
            .collect();
        dependencies::capture(tx, kind, id, space, &links, None).await?;
    }
    let op = Operation {
        id: uuid::Uuid::new_v4().to_string(),
        resource_kind: kind.into(),
        resource_id: id,
        revision,
        snapshot_json: json,
        status: "queued".into(),
        generation: None,
        details: None,
    };
    sqlx::query(crate::sq("INSERT INTO publication_operations(id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,'queued',$7,$8)"))
        .bind(&op.id).bind(request).bind(kind).bind(id).bind(revision).bind(&op.snapshot_json).bind(now).bind(now).execute(&mut **tx).await?;
    Ok(Some(op))
}

pub(super) async fn input(pool: &Pool, op: &Operation) -> Result<Input> {
    if op.resource_kind == "space_page" {
        let (key, space): (String, String) = sqlx::query_as(crate::sq(
            "SELECT page_key,space_slug FROM space_pages WHERE id=$1",
        ))
        .bind(op.resource_id)
        .fetch_one(pool)
        .await?;
        Ok(Input::SpacePage(SpacePageSnapshot {
            key: ContentKey::try_from(key)?,
            space,
            draft: serde_json::from_str(&op.snapshot_json)?,
            revision: op.revision,
        }))
    } else {
        let space: String = sqlx::query_scalar(crate::sq(
            "SELECT space_slug FROM space_navigation WHERE id=$1",
        ))
        .bind(op.resource_id)
        .fetch_one(pool)
        .await?;
        Ok(Input::SpaceNavigation(NavigationSnapshot {
            space,
            draft: serde_json::from_str(&op.snapshot_json)?,
            revision: op.revision,
        }))
    }
}

pub(super) async fn promote(
    conn: &mut content_references::Connection,
    op: &Operation,
) -> Result<()> {
    if op.resource_kind == "space_page" {
        let draft: SpacePageDraft = serde_json::from_str(&op.snapshot_json)?;
        sqlx::query(crate::sq(
            "UPDATE space_pages SET published_slug=$1,published_title=$2 WHERE id=$3",
        ))
        .bind(&draft.slug)
        .bind(&draft.title)
        .bind(op.resource_id)
        .execute(&mut *conn)
        .await?;
        crate::space_pages::reserve(conn, op.resource_id).await?;
        let (key, space): (String, String) = sqlx::query_as(crate::sq(
            "SELECT page_key,space_slug FROM space_pages WHERE id=$1",
        ))
        .bind(op.resource_id)
        .fetch_one(&mut *conn)
        .await?;
        let owner = content_references::at_address(&mut *conn, "space", "", "", &space)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;
        content_references::rekey(conn, &key, &owner.key, "", &draft.slug).await?;
    }
    dependencies::promote(conn, &op.resource_kind, op.resource_id).await?;
    Ok(())
}
