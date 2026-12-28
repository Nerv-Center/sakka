//! Capture content ownership once and filter web audit pages before pagination.
use crate::{Db, Pool, audit::AuditRow, content_references::Connection};
use sqlx::QueryBuilder;

/// Empty means instance-wide; unknown ownership is deliberately restricted.
pub(crate) async fn scope_key(
    conn: &mut Connection,
    action: &str,
    kind: Option<&str>,
    id: Option<&str>,
    detail: Option<&str>,
) -> anyhow::Result<String> {
    let space = match kind {
        Some("user" | "settings" | "lib" | "theme" | "git_remote") => return Ok(String::new()),
        // Aggregate observations contain no content addresses. Other crawler
        // actions and observations naming a resource remain fail-closed.
        Some("crawler") if action == "crawler.observation" && id.is_none() => {
            return Ok(String::new());
        }
        None if action.starts_with("user.") => return Ok(String::new()),
        Some("space") => id.map(str::to_owned),
        Some("post" | "category") => {
            id.and_then(|id| id.split_once('/').map(|(space, _)| space.to_owned()))
        }
        Some("media") => {
            if let Some((space, _)) = id.and_then(|id| id.split_once('/')) {
                Some(space.to_owned())
            } else {
                let owner: Option<(Option<i64>,)> =
                    sqlx::query_as(crate::sq("SELECT uploaded_by FROM media WHERE filename=$1"))
                        .bind(id)
                        .fetch_optional(&mut *conn)
                        .await?;
                return Ok(owner
                    .and_then(|row| row.0)
                    .map_or_else(|| "*".into(), |id| format!("user:{id}")));
            }
        }
        Some("invitation") => {
            let snapshot =
                detail.and_then(|value| serde_json::from_str::<serde_json::Value>(value).ok());
            if let Some(space) = snapshot.as_ref().and_then(|value| value["space"].as_str()) {
                Some(space.to_owned())
            } else {
                let snapshot_scope = snapshot.as_ref().and_then(|value| {
                    value["scope_type"].as_str().map(|kind| {
                        (
                            kind.to_owned(),
                            value["scope_value"].as_str().map(str::to_owned),
                        )
                    })
                });
                let scope: Option<(String, Option<String>)> =
                    match snapshot_scope {
                        Some(scope) => Some(scope),
                        None => sqlx::query_as(crate::sq(
                            "SELECT scope_type,scope_value FROM invitations WHERE token_hash=$1",
                        ))
                        .bind(id)
                        .fetch_optional(&mut *conn)
                        .await?,
                    };
                match scope {
                    Some((kind, _)) if kind == "site" => return Ok(String::new()),
                    Some((kind, Some(value)))
                        if matches!(kind.as_str(), "space" | "category" | "post") =>
                    {
                        value.split('/').next().map(str::to_owned)
                    }
                    _ => None,
                }
            }
        }
        _ => None,
    };
    let Some(space) = space else {
        return Ok("*".into());
    };
    Ok(
        crate::content_references::at_address(conn, "space", "", "", &space)
            .await?
            .map_or_else(|| "*".into(), |reference| reference.key),
    )
}

/// The space, category and slug of the post an event names.
pub(crate) fn post_address<'a>(
    kind: Option<&str>,
    id: Option<&'a str>,
) -> Option<(&'a str, &'a str, &'a str)> {
    if kind != Some("post") {
        return None;
    }
    let mut parts = id?.split('/');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(space), Some(category), Some(slug), None) => Some((space, category, slug)),
        _ => None,
    }
}

/// A selection with the actor's audit visibility applied. Use a fixed SQL
/// projection for `columns`. Additional predicates must start with `AND`.
pub(crate) fn visible_select(columns: &'static str, actor: i64) -> QueryBuilder<Db> {
    let mut query = QueryBuilder::<Db>::new("WITH actor AS (SELECT ");
    query.push_bind(actor).push(" AS id) SELECT ").push(columns);
    query.push(
        " FROM audit_log a CROSS JOIN actor WHERE (
        a.scope_key='' OR a.scope_key=('user:' || CAST(actor.id AS TEXT)) OR EXISTS (
        SELECT 1 FROM content_references r JOIN spaces s ON s.slug=r.slug
        WHERE r.key=a.scope_key AND r.kind='space' AND r.state=0 AND (
        s.visibility IN ('public','unlisted') OR EXISTS (SELECT 1 FROM space_permissions p
        WHERE p.space_slug=s.slug AND p.user_id=actor.id AND p.role IN ('space-admin','admin')))))",
    );
    query.push(format!(
        " AND (a.post_space IS NULL OR EXISTS (SELECT 1 FROM posts p WHERE p.space=a.post_space
        AND p.category=a.post_category AND p.slug=a.post_slug AND {})
        OR (a.user_id=actor.id AND NOT EXISTS (SELECT 1 FROM posts gone
        WHERE gone.space=a.post_space AND gone.category=a.post_category AND gone.slug=a.post_slug)))",
        crate::reach::post("actor.id", "p")
    ));
    query
}

/// A private content event requires current explicit space administration.
/// An event naming a post shows only while the reader may see that post; once
/// the post is gone, only to the user who acted.
pub async fn list(
    pool: &Pool,
    actor: i64,
    user: Option<i64>,
    resource: Option<(&str, &str)>,
    limit: i64,
    offset: i64,
) -> anyhow::Result<Vec<AuditRow>> {
    let mut query = visible_select("a.*", actor);
    if let Some(user) = user {
        query.push(" AND a.user_id=").push_bind(user);
    }
    if let Some((kind, id)) = resource {
        query
            .push(" AND a.resource_type=")
            .push_bind(kind)
            .push(" AND a.resource_id=")
            .push_bind(id);
    }
    query
        .push(" ORDER BY a.created_at DESC,a.id DESC LIMIT ")
        .push_bind(limit)
        .push(" OFFSET ")
        .push_bind(offset);
    Ok(query.build_query_as::<AuditRow>().fetch_all(pool).await?)
}

#[cfg(test)]
mod tests;
