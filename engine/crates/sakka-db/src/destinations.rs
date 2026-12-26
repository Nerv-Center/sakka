//! Bounded destination discovery with owner-aware visibility and keyset paging.
use crate::{Pool, sq};

#[derive(Debug, sqlx::FromRow)]
pub struct DestinationRow {
    pub key: String,
    pub kind: String,
    pub owner_key: String,
    pub owner_slug: String,
    pub space_type: String,
    pub title: String,
    pub category: String,
    pub slug: String,
    pub published: i64,
    pub publish_at: Option<String>,
}

pub struct Search<'a> {
    pub selected_owner: &'a str,
    pub kind: &'a str,
    pub query: &'a str,
    pub cursor: &'a str,
    pub key: &'a str,
    pub limit: i64,
}

/// Read only the published section document after the caller authorizes its owner.
pub async fn published_document(
    pool: &Pool,
    owner: &str,
    kind: &str,
    key: &str,
) -> anyhow::Result<Option<sakka_content::page_document::PageDocument>> {
    let json: Option<String> = match kind {
        "space" => sqlx::query_scalar(sq("SELECT published_json FROM space_portals WHERE space_slug=$1 AND published_json IS NOT NULL"))
            .bind(owner).fetch_optional(pool).await?,
        "page" => sqlx::query_scalar(sq("SELECT published_json FROM space_pages WHERE space_slug=$1 AND page_key=$2 AND published_json IS NOT NULL"))
            .bind(owner).bind(key).fetch_optional(pool).await?,
        _ => anyhow::bail!("This destination has no sections"),
    };
    json.map(|json| {
        if kind == "space" {
            Ok(
                serde_json::from_str::<sakka_content::space_portal::SpacePortalDraft>(&json)?
                    .document,
            )
        } else {
            Ok(serde_json::from_str::<sakka_content::space_page::SpacePageDraft>(&json)?.document)
        }
    })
    .transpose()
}
pub async fn search(
    pool: &Pool,
    current_owner: &str,
    viewer: i64,
    filter: Search<'_>,
) -> Result<Vec<DestinationRow>, sqlx::Error> {
    let Search {
        selected_owner,
        kind,
        query,
        cursor,
        key,
        limit,
    } = filter;
    let pattern = format!(
        "%{}%",
        query
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let sql = format!("WITH input AS (SELECT $1 AS current_owner,$2 AS selected_owner,$3 AS kind,$4 AS pattern,$5 AS cursor,$6 AS key,$8 AS viewer), choices AS (
        SELECT r.key,r.kind,o.key AS owner_key,o.slug AS owner_slug,s.space_type,r.category,
        CASE WHEN r.kind='page' THEN COALESCE(sp.published_slug,sp.draft_slug) ELSE r.slug END AS slug,
        CASE r.kind WHEN 'space' THEN s.name WHEN 'category' THEN c.name WHEN 'post' THEN p.title
          ELSE CASE WHEN o.key=input.current_owner THEN sp.draft_title ELSE sp.published_title END END AS title,
        CAST(CASE WHEN r.kind='page' THEN CASE WHEN sp.published_revision IS NULL THEN 0 ELSE 1 END
          WHEN r.kind='post' THEN CASE WHEN p.draft=FALSE AND p.visibility IN ('public','unlisted') AND NOT {refused} THEN 1 ELSE 0 END ELSE 1 END AS BIGINT) AS published,
        p.publish_at
        FROM content_references r
        JOIN content_references o ON o.key=CASE WHEN r.kind='space' THEN r.key ELSE r.owner_key END AND o.state=0
        JOIN spaces s ON s.slug=o.slug CROSS JOIN input
        LEFT JOIN space_pages sp ON r.kind='page' AND sp.page_key=r.key AND sp.space_slug=s.slug
        LEFT JOIN categories c ON r.kind='category' AND c.space=s.slug AND c.slug=r.slug
        LEFT JOIN posts p ON r.kind='post' AND p.space=s.slug AND p.category=r.category AND p.slug=r.slug
        WHERE r.state=0 AND (input.key='' OR r.key=input.key) AND r.key>input.cursor AND (input.kind='' OR r.kind=input.kind)
        AND (o.key=input.selected_owner OR input.selected_owner='')
        AND (s.visibility='public' OR o.key=input.current_owner)
        AND (r.kind='space' OR (r.kind='category' AND c.slug IS NOT NULL)
          OR (r.kind='page' AND sp.id IS NOT NULL AND (sp.published_revision IS NOT NULL OR o.key=input.current_owner))
          OR (r.kind='post' AND p.slug IS NOT NULL AND {post} AND (p.visibility='public' OR o.key=input.current_owner)
            AND (o.key=input.current_owner OR {released})))
        ) SELECT choices.* FROM choices,input WHERE choices.title LIKE input.pattern ESCAPE '\\' ORDER BY choices.key LIMIT $7",
        post = crate::reach::post("input.viewer", "p"),
        refused = crate::reach::refused_schedule("p"),
        released = crate::reach::released("p"));
    sqlx::query_as(sq(&sql))
        .bind(current_owner)
        .bind(selected_owner)
        .bind(kind)
        .bind(pattern)
        .bind(cursor)
        .bind(key)
        .bind(limit.clamp(1, 101))
        .bind(viewer)
        .fetch_all(pool)
        .await
}

#[cfg(test)]
mod tests;
