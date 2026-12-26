//! Published and accepted typed links protect their destinations under the
//! shared database writer. Draft-only references do not block deletion.
use crate::{
    content_references::{self as references, Connection},
    sq,
};
use anyhow::{Result, ensure};
use sakka_content::{
    navigation::{Destination, LinkDestination, SpaceSelector},
    page_document::{PageDocument, PageSectionProps},
};

#[cfg(test)]
mod tests;

pub fn document_links(document: &PageDocument) -> Result<Vec<LinkDestination>> {
    let mut links = Vec::new();
    let mut push = |target: &Option<Destination>, section: &Option<String>| {
        if let Some(target) = target {
            links.push(LinkDestination {
                target: target.clone(),
                section_id: section.clone(),
            });
        }
    };
    for section in document.all_sections()? {
        match &section.props {
            PageSectionProps::Hero {
                cta_target,
                cta_section_id,
                buttons,
                ..
            } => {
                push(cta_target, cta_section_id);
                for b in buttons {
                    push(&b.target, &b.section_id);
                }
            }
            PageSectionProps::Buttons { items, .. } => {
                for b in items {
                    push(&b.target, &b.section_id);
                }
            }
            PageSectionProps::Gallery { images, .. } => {
                for b in images {
                    push(&b.target, &b.section_id);
                }
            }
            PageSectionProps::Carousel { slides, .. } => {
                for b in slides {
                    push(&b.target, &b.section_id);
                }
            }
            _ => {}
        }
    }
    for section in document.all_sections()? {
        links.extend(section.links.values().cloned());
    }
    Ok(links)
}

pub(crate) async fn capture(
    conn: &mut Connection,
    kind: &str,
    id: i64,
    owner: &str,
    links: &[LinkDestination],
    self_page: Option<(&str, &PageDocument)>,
) -> Result<()> {
    clear(conn, kind, id, "pending").await?;
    capture_for_owner(conn, kind, id, owner, links, self_page).await
}

pub(crate) async fn capture_for_owner(
    conn: &mut Connection,
    kind: &str,
    id: i64,
    owner: &str,
    links: &[LinkDestination],
    self_page: Option<(&str, &PageDocument)>,
) -> Result<()> {
    let source = if owner.is_empty() {
        None
    } else {
        references::at_address(&mut *conn, "space", "", "", owner).await?
    };
    for link in links {
        link.validate()?;
        let (scope, key, target_kind) = match &link.target {
            Destination::Url { .. } => continue,
            Destination::Portal { scope } => (scope, None, "space"),
            Destination::Page { scope, key } => (scope, Some(key.as_str()), "page"),
            Destination::Category { scope, key } => (scope, Some(key.as_str()), "category"),
            Destination::Post { scope, key } => (scope, Some(key.as_str()), "post"),
        };
        let owner_key = match scope {
            SpaceSelector::ThisSpace {} => source
                .as_ref()
                .map(|s| s.key.as_str())
                .ok_or_else(|| anyhow::anyhow!("This link requires an owning space"))?,
            SpaceSelector::Space { key } => key.as_str(),
        };
        let owner = references::find(&mut *conn, owner_key)
            .await?
            .ok_or_else(|| anyhow::anyhow!("Destination space is unavailable"))?;
        ensure!(
            owner.kind == "space" && owner.state == 0,
            "Destination space is unavailable"
        );
        let visibility: Option<String> =
            sqlx::query_scalar(sq("SELECT visibility FROM spaces WHERE slug=$1"))
                .bind(&owner.slug)
                .fetch_optional(&mut *conn)
                .await?;
        ensure!(
            visibility.as_deref().is_some_and(|v| {
                sakka_content::content::space_visibility::SpaceVisibility::from_stored(v)
                    .is_readable_without_role()
            }),
            "Destination space is private or unavailable"
        );
        let key = key.unwrap_or(owner_key);
        let target = references::find(&mut *conn, key)
            .await?
            .ok_or_else(|| anyhow::anyhow!("Destination is unavailable"))?;
        ensure!(
            target.kind == target_kind
                && target.state == 0
                && (target_kind == "space" || target.owner_key == owner_key),
            "Destination does not belong to the selected space"
        );
        let document = match target_kind {
            "page" | "space" if self_page.is_some_and(|(own, _)| own == key) => {
                self_page.map(|(_, doc)| doc.clone())
            }
            "page" => {
                let json:Option<String>=sqlx::query_scalar(sq("SELECT published_json FROM space_pages WHERE page_key=$1 AND space_slug=$2 AND published_json IS NOT NULL"))
                    .bind(key).bind(&owner.slug).fetch_optional(&mut *conn).await?;
                let draft: sakka_content::space_page::SpacePageDraft = serde_json::from_str(
                    &json.ok_or_else(|| anyhow::anyhow!("Destination page is not published"))?,
                )?;
                Some(draft.document)
            }
            "space" => {
                let json:Option<String>=sqlx::query_scalar(sq("SELECT published_json FROM space_portals WHERE space_slug=$1 AND published_json IS NOT NULL")).bind(&owner.slug).fetch_optional(&mut *conn).await?;
                json.map(|j| {
                    serde_json::from_str::<sakka_content::space_portal::SpacePortalDraft>(&j)
                        .map(|d| d.document)
                })
                .transpose()?
            }
            "post" => {
                let sql = format!(
                    "SELECT p.draft,p.visibility,p.publish_at,{} FROM posts p WHERE p.space=$1 AND p.category=$2 AND p.slug=$3",
                    crate::reach::refused_schedule("p")
                );
                let row: Option<(bool, String, Option<String>, bool)> = sqlx::query_as(sq(&sql))
                    .bind(&owner.slug)
                    .bind(&target.category)
                    .bind(&target.slug)
                    .fetch_optional(&mut *conn)
                    .await?;
                let (draft, visibility, publish_at, refused) =
                    row.ok_or_else(|| anyhow::anyhow!("Destination article is unavailable"))?;
                ensure!(
                    !draft
                        && !refused
                        && sakka_content::content::post_visibility::PostVisibility::from_stored(
                            &visibility
                        )
                        .is_readable_without_grant(),
                    "Destination article is not public"
                );
                if let Some(date) = publish_at.filter(|s| !s.is_empty()) {
                    ensure!(
                        !sakka_content::dates::parse_rfc3339(&date)?
                            .is_after(sakka_content::dates::now()),
                        "Destination article is scheduled"
                    );
                }
                None
            }
            _ => None,
        };
        if let Some(section) = &link.section_id {
            ensure!(
                document
                    .as_ref()
                    .map(|d| d.all_sections())
                    .transpose()?
                    .is_some_and(|sections| sections.iter().any(|s| &s.id == section)),
                "Destination section is unavailable"
            );
        }
        sqlx::query(sq("INSERT INTO content_dependencies(source_kind,source_id,source_owner,phase,target_key,owner_key,section_id) VALUES($1,$2,$3,'pending',$4,$5,$6) ON CONFLICT DO NOTHING"))
            .bind(kind).bind(id).bind(source.as_ref().map(|s|s.key.as_str()).unwrap_or("")).bind(key).bind(owner_key).bind(link.section_id.as_deref().unwrap_or("")).execute(&mut *conn).await?;
    }
    Ok(())
}

pub(crate) async fn clear(
    conn: &mut Connection,
    kind: &str,
    id: i64,
    phase: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(sq(
        "DELETE FROM content_dependencies WHERE source_kind=$1 AND source_id=$2 AND phase=$3",
    ))
    .bind(kind)
    .bind(id)
    .bind(phase)
    .execute(conn)
    .await?;
    Ok(())
}
pub(crate) async fn promote(conn: &mut Connection, kind: &str, id: i64) -> Result<(), sqlx::Error> {
    clear(conn, kind, id, "published").await?;
    sqlx::query(sq("UPDATE content_dependencies SET phase='published' WHERE source_kind=$1 AND source_id=$2 AND phase='pending'"))
        .bind(kind).bind(id).execute(conn).await?;
    Ok(())
}
pub(crate) async fn guard_delete(conn: &mut Connection, key: &str) -> Result<(), sqlx::Error> {
    let count: i64 = sqlx::query_scalar(sq(
        "SELECT COUNT(*) FROM content_dependencies WHERE target_key=$1 OR owner_key=$2",
    ))
    .bind(key)
    .bind(key)
    .fetch_one(conn)
    .await?;
    if count > 0 {
        return Err(sqlx::Error::Protocol(
            "Published or pending links still use this destination".into(),
        ));
    }
    Ok(())
}
pub(crate) async fn guard_move(
    conn: &mut Connection,
    key: &str,
    owner: &str,
) -> Result<(), sqlx::Error> {
    let count: i64 = sqlx::query_scalar(sq(
        "SELECT COUNT(*) FROM content_dependencies WHERE target_key=$1 AND owner_key<>$2",
    ))
    .bind(key)
    .bind(owner)
    .fetch_one(conn)
    .await?;
    if count > 0 {
        return Err(sqlx::Error::Protocol(
            "Retarget published links before moving this destination to another space".into(),
        ));
    }
    Ok(())
}
pub(crate) async fn guard_sections(
    conn: &mut Connection,
    key: &str,
    kind: &str,
    id: i64,
    document: &PageDocument,
) -> Result<()> {
    let sections:Vec<String>=sqlx::query_scalar(sq("SELECT DISTINCT section_id FROM content_dependencies WHERE target_key=$1 AND section_id<>'' AND NOT(source_kind=$2 AND source_id=$3)"))
        .bind(key).bind(kind).bind(id).fetch_all(conn).await?;
    let available = document.all_sections()?;
    ensure!(
        sections
            .iter()
            .all(|id| available.iter().any(|s| &s.id == id)),
        "Published or pending links still use a removed section"
    );
    Ok(())
}
