//! One-time restoration of public authoring exports into a new database.
//! Existing authoring records and conflicting identities are never overwritten.
use crate::{Pool, content_dependencies as links, content_references as refs, sq};
use anyhow::{Result, ensure};
use sakka_content::{
    content::space_visibility::SpaceVisibility,
    navigation::{
        ContentKey, LinkDestination,
        identity::{self, ContentKind, OwnedSnapshots, ReferenceAddress},
        private_links::{self, PrivateSpaceLink},
        private_spaces::PrivateSpaces,
    },
};

pub async fn needed(pool: &Pool) -> Result<bool> {
    let done: Option<i64> = sqlx::query_scalar("SELECT id FROM owned_export_restore WHERE id=1")
        .fetch_optional(pool)
        .await?;
    Ok(done.is_none())
}

/// What [`restore`] brought back.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Restored {
    /// Pages, navigation documents and Portals restored.
    pub documents: usize,
    /// Addresses of left-out content (see
    /// [`sakka_content::navigation::identity::left_out`]) that the
    /// restored documents link to, sorted and without repeats. The links
    /// are restored as they were; the build drops them from the site.
    pub links_to_left_out: Vec<String>,
    /// Links into private spaces that the files held. They are not
    /// restored: such a link cannot be recorded as a dependency, and the
    /// files of a site built now do not hold any.
    pub links_to_private_spaces: Vec<PrivateSpaceLink>,
}

/// Restore once after filesystem content ingestion, before serving requests.
/// Only trusted local exports are accepted; this is not a remote import API.
pub async fn restore(pool: &Pool, mut snapshots: OwnedSnapshots) -> Result<Restored> {
    let mut tx = refs::begin_write(pool).await?;
    let done: Option<i64> = sqlx::query_scalar("SELECT id FROM owned_export_restore WHERE id=1")
        .fetch_optional(&mut **tx)
        .await?;
    if done.is_some() {
        return Ok(Restored::default());
    }
    let count = snapshots.pages.len() + snapshots.navigation.len() + snapshots.portals.len();
    ensure!(
        count <= 10000
            && snapshots.references.len() <= 10000
            && serde_json::to_vec(&snapshots)?.len() <= 64 * 1024 * 1024,
        "Owned exports exceed restore limits"
    );
    let mut links_to_left_out = std::collections::BTreeSet::new();
    let private = private_spaces(&mut tx, &snapshots.references).await?;
    let links_to_private_spaces = private_links::take_from_snapshots(&mut snapshots, &private)?;
    if count > 0 {
        let existing:i64=sqlx::query_scalar("SELECT (SELECT COUNT(*) FROM space_pages)+(SELECT COUNT(*) FROM space_navigation)+(SELECT COUNT(*) FROM space_portals)+(SELECT COUNT(*) FROM page_drafts)+(SELECT COUNT(*) FROM sidebars)").fetch_one(&mut **tx).await?;
        ensure!(
            existing == 0,
            "Restore requires an empty page, navigation and Portal database"
        );
        let mut keys = std::collections::HashSet::new();
        let mut addresses = std::collections::HashSet::new();
        for reference in &snapshots.references {
            reference.validate_exported()?;
            ensure!(
                keys.insert(&reference.key)
                    && addresses.insert((
                        reference.kind,
                        &reference.owner_key,
                        &reference.category,
                        &reference.slug
                    )),
                "Conflicting exported identities"
            );
        }
        // Owner keys must be installed before their category/article/page keys.
        for kind in [
            ContentKind::Space,
            ContentKind::Category,
            ContentKind::Post,
            ContentKind::Page,
        ] {
            for reference in snapshots.references.iter().filter(|r| r.kind == kind) {
                restore_reference(&mut tx, reference).await?;
            }
        }
        let mut sources = vec![];
        for page in &snapshots.pages {
            page.draft.validate(&page.space)?;
            ensure!(page.revision > 0, "Invalid exported revision");
            crate::space_pages::require_blog(&mut tx, &page.space).await?;
            let owner = refs::at_address(&mut **tx, "space", "", "", &page.space)
                .await?
                .ok_or_else(|| anyhow::anyhow!("Export owner is missing"))?;
            let reference = refs::find(&mut **tx, page.key.as_str())
                .await?
                .ok_or_else(|| anyhow::anyhow!("Export page identity is missing"))?;
            ensure!(
                reference.kind == "page"
                    && reference.owner_key == owner.key
                    && reference.slug == page.draft.slug,
                "Export page does not match its owner"
            );
            let collision: Option<String> = sqlx::query_scalar(sq(
                "SELECT slug FROM categories WHERE space=$1 AND LOWER(slug)=LOWER($2) LIMIT 1",
            ))
            .bind(&page.space)
            .bind(&page.draft.slug)
            .fetch_optional(&mut **tx)
            .await?;
            ensure!(
                collision.is_none(),
                "Exported page conflicts with a category"
            );
            let json = serde_json::to_string(&page.draft)?;
            let id:i64=sqlx::query_scalar(sq("INSERT INTO space_pages(page_key,space_slug,draft_slug,draft_title,draft_json,revision,published_slug,published_title,published_json,published_revision) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) RETURNING id"))
                .bind(page.key.as_str()).bind(&page.space).bind(&page.draft.slug).bind(&page.draft.title).bind(&json).bind(page.revision).bind(&page.draft.slug).bind(&page.draft.title).bind(&json).bind(page.revision).fetch_one(&mut **tx).await?;
            crate::space_pages::reserve(&mut tx, id).await?;
            sources.push((
                "space_page",
                id,
                page.space.as_str(),
                links::document_links(&page.draft.document)?,
            ));
        }
        for portal in &snapshots.portals {
            portal.draft.validate(&portal.space)?;
            ensure!(portal.revision > 0, "Invalid exported revision");
            crate::space_pages::require_blog(&mut tx, &portal.space).await?;
            let json = serde_json::to_string(&portal.draft)?;
            let id:i64=sqlx::query_scalar(sq("INSERT INTO space_portals(space_slug,draft_json,revision,published_json,published_revision) VALUES($1,$2,$3,$4,$5) RETURNING id"))
                .bind(&portal.space).bind(&json).bind(portal.revision).bind(&json).bind(portal.revision).fetch_one(&mut **tx).await?;
            sources.push((
                "space_portal",
                id,
                portal.space.as_str(),
                links::document_links(&portal.draft.document)?,
            ));
        }
        for navigation in &snapshots.navigation {
            navigation.draft.validate()?;
            ensure!(navigation.revision > 0, "Invalid exported revision");
            crate::space_pages::require_blog(&mut tx, &navigation.space).await?;
            let json = serde_json::to_string(&navigation.draft)?;
            let id:i64=sqlx::query_scalar(sq("INSERT INTO space_navigation(space_slug,draft_json,revision,published_json,published_revision) VALUES($1,$2,$3,$4,$5) RETURNING id"))
                .bind(&navigation.space).bind(&json).bind(navigation.revision).bind(&json).bind(navigation.revision).fetch_one(&mut **tx).await?;
            let destinations = navigation
                .draft
                .menus
                .values()
                .flatten()
                .map(|item| LinkDestination {
                    target: item.target.clone(),
                    section_id: item.section_id.clone(),
                })
                .collect();
            sources.push((
                "space_navigation",
                id,
                navigation.space.as_str(),
                destinations,
            ));
        }
        let left_out = identity::left_out(&snapshots.references);
        let space_keys: std::collections::HashMap<&str, &ContentKey> = snapshots
            .references
            .iter()
            .filter(|r| r.kind == ContentKind::Space)
            .map(|r| (r.slug.as_str(), &r.key))
            .collect();
        // Every imported target now exists, including mutually linked pages.
        for (kind, id, space, mut destinations) in sources {
            let current = space_keys.get(space).copied();
            // The documents of a private space keep their links into it, but
            // a link into a private space cannot be recorded as a dependency.
            // Deleting the target of such a link is therefore not refused.
            destinations.retain(|link| !private.is_reached_by(&link.target, current));
            links_to_left_out.extend(
                destinations
                    .iter()
                    .filter_map(|link| identity::left_out_target(&left_out, &link.target, current))
                    .map(str::to_owned),
            );
            links::capture(&mut tx, kind, id, space, &destinations, None).await?;
            links::promote(&mut tx, kind, id).await?;
        }
    }
    sqlx::query("INSERT INTO owned_export_restore(id) VALUES(1)")
        .execute(&mut **tx)
        .await?;
    tx.commit().await?;
    Ok(Restored {
        documents: count,
        links_to_left_out: links_to_left_out.into_iter().collect(),
        links_to_private_spaces,
    })
}

/// The stored spaces that need a role. A space that is not stored is an error
/// later, so it is not here.
async fn private_spaces(
    conn: &mut refs::Connection,
    references: &[ReferenceAddress],
) -> Result<PrivateSpaces> {
    let spaces: Vec<(String, String)> = sqlx::query_as("SELECT slug,visibility FROM spaces")
        .fetch_all(conn)
        .await?;
    let private = spaces
        .into_iter()
        .filter(|(_, visibility)| {
            !SpaceVisibility::from_stored(visibility).is_readable_without_role()
        })
        .map(|(slug, _)| slug);
    Ok(PrivateSpaces::new(private, references))
}

async fn restore_reference(
    conn: &mut refs::Connection,
    reference: &ReferenceAddress,
) -> Result<()> {
    let kind = match reference.kind {
        ContentKind::Space => "space",
        ContentKind::Category => "category",
        ContentKind::Post => "post",
        ContentKind::Page => "page",
    };
    let owner = reference
        .owner_key
        .as_ref()
        .map(|k| k.as_str())
        .unwrap_or("");
    if let Some(existing) = refs::find(&mut *conn, reference.key.as_str()).await? {
        ensure!(
            existing.state == 0
                && existing.kind == kind
                && existing.owner_key == owner
                && existing.category == reference.category
                && existing.slug == reference.slug,
            "Export identity belongs to different content"
        );
        return Ok(());
    }
    if kind == "space" {
        let exists: Option<String> =
            sqlx::query_scalar(sq("SELECT slug FROM spaces WHERE slug=$1"))
                .bind(&reference.slug)
                .fetch_optional(&mut *conn)
                .await?;
        ensure!(exists.is_some(), "Export owner is missing");
    } else {
        let owner = refs::find(&mut *conn, owner)
            .await?
            .ok_or_else(|| anyhow::anyhow!("Export owner identity is missing"))?;
        ensure!(
            owner.kind == "space" && owner.state == 0,
            "Invalid export owner identity"
        );
    }
    if let Some(existing) = refs::at_address(
        &mut *conn,
        kind,
        owner,
        &reference.category,
        &reference.slug,
    )
    .await?
    {
        links::guard_delete(&mut *conn, &existing.key).await?;
        sqlx::query(sq("UPDATE content_references SET key=$1 WHERE key=$2"))
            .bind(reference.key.as_str())
            .bind(&existing.key)
            .execute(&mut *conn)
            .await?;
        if kind == "space" {
            sqlx::query(sq(
                "UPDATE content_references SET owner_key=$1 WHERE owner_key=$2",
            ))
            .bind(reference.key.as_str())
            .bind(existing.key)
            .execute(conn)
            .await?;
        }
    } else {
        ensure!(
            kind == "page",
            "Exported content is missing from the content index"
        );
        sqlx::query(sq("INSERT INTO content_references(key,kind,owner_key,category,slug) VALUES($1,$2,$3,$4,$5)"))
            .bind(reference.key.as_str()).bind(kind).bind(owner).bind(&reference.category).bind(&reference.slug).execute(conn).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
