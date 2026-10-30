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

/// A private content event requires current explicit space administration.
pub async fn list(
    pool: &Pool,
    actor: i64,
    user: Option<i64>,
    resource: Option<(&str, &str)>,
    limit: i64,
    offset: i64,
) -> anyhow::Result<Vec<AuditRow>> {
    let mut query = QueryBuilder::<Db>::new("WITH actor AS (SELECT ");
    query.push_bind(actor).push(" AS id) SELECT a.*,u.username FROM audit_log a CROSS JOIN actor LEFT JOIN users u ON u.id=a.user_id WHERE (
        a.scope_key='' OR a.scope_key=('user:' || CAST(actor.id AS TEXT)) OR EXISTS (
        SELECT 1 FROM content_references r JOIN spaces s ON s.slug=r.slug
        WHERE r.key=a.scope_key AND r.kind='space' AND r.state=0 AND (
        s.visibility IN ('public','unlisted') OR EXISTS (SELECT 1 FROM space_permissions p
        WHERE p.space_slug=s.slug AND p.user_id=actor.id AND p.role IN ('space-admin','admin')))))");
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
