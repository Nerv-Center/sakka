//! Read investigation identity fields through the caller's content transaction.
//! These lookups do not authorize access or read original content bytes.
use crate::{content_references::Connection, media::MediaRow, sq};
use anyhow::Result;

/// Space visibility and type at the captured address.
pub async fn space_state_in(
    conn: &mut Connection,
    space: &str,
) -> Result<Option<(String, String)>> {
    Ok(
        sqlx::query_as(sq("SELECT visibility,space_type FROM spaces WHERE slug=$1"))
            .bind(space)
            .fetch_optional(conn)
            .await?,
    )
}

/// Post visibility, draft state and scheduled publication at an exact address,
/// and whether that time does not publish it because its author, or who set it, lost access before it.
pub async fn post_state_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<Option<(String, bool, Option<String>, bool)>> {
    let sql = format!(
        "SELECT p.visibility,p.draft,p.publish_at,{} FROM posts p WHERE p.space=$1 AND p.category=$2 AND p.slug=$3",
        crate::reach::refused_schedule("p")
    );
    Ok(sqlx::query_as(sq(&sql))
        .bind(space)
        .bind(category)
        .bind(slug)
        .fetch_optional(conn)
        .await?)
}

/// Original metadata from the same serialized snapshot as its grant identity.
pub async fn media_state_in(conn: &mut Connection, filename: &str) -> Result<Option<MediaRow>> {
    Ok(sqlx::query_as(sq("SELECT * FROM media WHERE filename=$1"))
        .bind(filename)
        .fetch_optional(conn)
        .await?)
}

/// Original-file revision; missing revisions cannot admit a delivery.
pub async fn media_version_in(conn: &mut Connection, filename: &str) -> Result<Option<String>> {
    Ok(
        sqlx::query_scalar(sq("SELECT version FROM media_versions WHERE filename=$1"))
            .bind(filename)
            .fetch_optional(conn)
            .await?,
    )
}
