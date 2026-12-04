//! Typed destinations in the existing document publishers use the same
//! captured-publication guards as owned pages and navigation.
use super::Operation;
use crate::{content_dependencies as links, content_references as refs, sq};
use anyhow::{Result, ensure};
use sakka_content::{
    navigation::{Destination, LinkDestination, SpaceSelector},
    sidebar_document::{SidebarDraft, SidebarTarget},
};

fn contextual(destinations: &[LinkDestination]) -> bool {
    destinations.iter().any(|link| {
        matches!(
            &link.target,
            Destination::Portal {
                scope: SpaceSelector::ThisSpace {}
            } | Destination::Page {
                scope: SpaceSelector::ThisSpace {},
                ..
            } | Destination::Category {
                scope: SpaceSelector::ThisSpace {},
                ..
            } | Destination::Post {
                scope: SpaceSelector::ThisSpace {},
                ..
            }
        )
    })
}

// Publication admission holds the queue writer on both backends. Protect the
// sidebar's captured owner until it has been detached from the published page.
async fn guard_page_owner(conn: &mut refs::Connection, id: i64, owner: Option<&str>) -> Result<()> {
    let (slug, published): (String, Option<String>) = sqlx::query_as(sq(
        "SELECT p.slug,d.published_json FROM pages p JOIN page_drafts d ON p.id=d.page_id WHERE p.id=$1",
    )).bind(id).fetch_one(&mut *conn).await?;
    let old = published
        .map(|json| serde_json::from_str::<sakka_content::page_document::PageDraft>(&json))
        .transpose()?;
    if old.as_ref().and_then(|d| d.document.space.as_deref()) == owner {
        return Ok(());
    }
    let snapshots: Vec<String> = sqlx::query_scalar(sq(
        "SELECT s.published_json FROM sidebars s JOIN sidebar_assignments a ON a.sidebar_id=s.id WHERE a.target_kind='page' AND a.target_slug=$1 AND s.published_json IS NOT NULL UNION ALL SELECT o.snapshot_json FROM publication_operations o JOIN sidebar_assignments a ON a.sidebar_id=o.resource_id WHERE o.resource_kind='sidebar' AND o.status IN ('queued','building') AND a.target_kind='page' AND a.target_slug=$2",
    )).bind(&slug).bind(&slug).fetch_all(&mut *conn).await?;
    for json in snapshots {
        let sidebar: SidebarDraft = serde_json::from_str(&json)?;
        let attached = sidebar.targets.iter().any(
            |target| matches!(target, SidebarTarget::Page { slug: target } if target == &slug),
        );
        ensure!(
            !attached || !contextual(&links::document_links(&sidebar.document)?),
            "Detach and publish the shared sidebar before changing this page's space"
        );
    }
    Ok(())
}

async fn guard_pending_page_owner(
    conn: &mut refs::Connection,
    slug: &str,
    owner: &str,
) -> Result<()> {
    let snapshots: Vec<String> = sqlx::query_scalar(sq(
        "SELECT o.snapshot_json FROM publication_operations o JOIN pages p ON p.id=o.resource_id WHERE o.resource_kind='page' AND o.status IN ('queued','building') AND p.slug=$1",
    )).bind(slug).fetch_all(&mut *conn).await?;
    for json in snapshots {
        let page: sakka_content::page_document::PageDraft = serde_json::from_str(&json)?;
        ensure!(
            page.document.space.as_deref().unwrap_or("") == owner,
            "Wait for this page's space change to finish before publishing its sidebar"
        );
    }
    Ok(())
}

pub(super) async fn capture(conn: &mut refs::Connection, op: &Operation) -> Result<()> {
    links::clear(conn, &op.resource_kind, op.resource_id, "pending").await?;
    match op.resource_kind.as_str() {
        "space_portal" => {
            let space: String =
                sqlx::query_scalar(sq("SELECT space_slug FROM space_portals WHERE id=$1"))
                    .bind(op.resource_id)
                    .fetch_one(&mut *conn)
                    .await?;
            let owner = refs::ensure(conn, "space", "", "", &space).await?;
            let draft: sakka_content::space_portal::SpacePortalDraft =
                serde_json::from_str(&op.snapshot_json)?;
            draft.validate(&space)?;
            links::guard_sections(
                conn,
                &owner.key,
                &op.resource_kind,
                op.resource_id,
                &draft.document,
            )
            .await?;
            links::capture_for_owner(
                conn,
                &op.resource_kind,
                op.resource_id,
                &space,
                &links::document_links(&draft.document)?,
                Some((&owner.key, &draft.document)),
            )
            .await?;
        }
        "page" => {
            let draft: sakka_content::page_document::PageDraft =
                serde_json::from_str(&op.snapshot_json)?;
            guard_page_owner(conn, op.resource_id, draft.document.space.as_deref()).await?;
            links::capture_for_owner(
                conn,
                &op.resource_kind,
                op.resource_id,
                draft.document.space.as_deref().unwrap_or(""),
                &links::document_links(&draft.document)?,
                None,
            )
            .await?;
        }
        "sidebar" => {
            let draft: sakka_content::sidebar_document::SidebarDraft =
                serde_json::from_str(&op.snapshot_json)?;
            let destinations = links::document_links(&draft.document)?;
            for target in &draft.targets {
                let owner = match target {
                    sakka_content::sidebar_document::SidebarTarget::Space { slug } => slug.clone(),
                    sakka_content::sidebar_document::SidebarTarget::Page { slug } => {
                        let json: Option<String> = sqlx::query_scalar(sq(
                            "SELECT d.published_json FROM page_drafts d JOIN pages p ON p.id=d.page_id WHERE p.slug=$1 AND p.mode='sections' AND d.published_json IS NOT NULL",
                        ))
                        .bind(slug)
                        .fetch_optional(&mut *conn)
                        .await?;
                        json.filter(|j| !j.is_empty())
                            .map(|j| {
                                serde_json::from_str::<sakka_content::page_document::PageDraft>(&j)
                            })
                            .transpose()?
                            .and_then(|d| d.document.space)
                            .unwrap_or_default()
                    }
                };
                if let SidebarTarget::Page { slug } = target
                    && contextual(&destinations)
                {
                    guard_pending_page_owner(conn, slug, &owner).await?;
                }
                links::capture_for_owner(
                    conn,
                    &op.resource_kind,
                    op.resource_id,
                    &owner,
                    &destinations,
                    None,
                )
                .await?;
            }
        }
        "home_portal" => {
            let draft: sakka_content::home_portal::HomePortalDraft =
                serde_json::from_str(&op.snapshot_json)?;
            links::capture_for_owner(
                conn,
                &op.resource_kind,
                op.resource_id,
                "",
                &links::document_links(&draft.document)?,
                None,
            )
            .await?;
        }
        _ => anyhow::bail!("Unsupported document publisher"),
    }
    Ok(())
}
