//! Scope-filtered invitation administration, with counts and pagination using
//! the same predicate. Private invitations require explicit space administration.
use crate::{
    Pool,
    invitations::{InvitationRow, StatusCounts},
    sq,
};

#[cfg(feature = "sqlite")]
const SPACE_KEY: &str = "CASE WHEN instr(invitations.scope_value,'/')=0 THEN invitations.scope_value ELSE substr(invitations.scope_value,1,instr(invitations.scope_value,'/')-1) END";
#[cfg(feature = "postgres")]
const SPACE_KEY: &str = "split_part(invitations.scope_value,'/',1)";

fn visible() -> String {
    format!(
        "(scope_type = 'site' OR EXISTS (
    SELECT 1 FROM spaces s WHERE s.slug = ({SPACE_KEY})
    AND (s.visibility IN ('public','unlisted') OR EXISTS (
        SELECT 1 FROM space_permissions p WHERE p.space_slug=s.slug
        AND p.user_id=$1 AND p.role IN ('space-admin','admin')))))"
    )
}

/// List only invitations the instance admin may administer.
pub async fn list(
    pool: &Pool,
    user: i64,
    limit: i64,
    offset: i64,
) -> anyhow::Result<Vec<InvitationRow>> {
    let visible = visible();
    Ok(sqlx::query_as(sq(&format!("SELECT * FROM invitations WHERE {visible} ORDER BY created_at DESC, token_hash LIMIT $2 OFFSET $3")))
        .bind(user).bind(limit).bind(offset).fetch_all(pool).await?)
}

/// Count the same visible population as the paginated list.
pub async fn counts(pool: &Pool, user: i64) -> anyhow::Result<StatusCounts> {
    // The CTE puts the actor parameter before timestamp parameters for SQLite's
    // positional binding adapter.
    let visible = visible();
    let query = format!("WITH visible AS (SELECT * FROM invitations WHERE {visible}) SELECT
        COALESCE(SUM(CASE WHEN use_count < max_uses AND expires_at > $2 THEN 1 ELSE 0 END),0) AS active,
        COALESCE(SUM(CASE WHEN use_count >= max_uses THEN 1 ELSE 0 END),0) AS used,
        COALESCE(SUM(CASE WHEN expires_at <= $3 AND use_count < max_uses THEN 1 ELSE 0 END),0) AS expired FROM visible");
    let now = sakka_content::dates::now_seconds();
    Ok(sqlx::query_as(sq(&query))
        .bind(user)
        .bind(now)
        .bind(now)
        .fetch_one(pool)
        .await?)
}
