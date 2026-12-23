//! Whether the schedule of a post is blocked, and for which time. The Posts
//! list, its filter, its count and the editor all read it from here.
//!
//! A post is blocked while its publication time does not publish it
//! (`reach::refused_schedule`), or while its editor schedule is `blocked` and
//! readers have no version of it. A new schedule replaces both.

use crate::post_documents::PostLocation;
use crate::{Pool, sq};

/// What [`managed_time`] reads beside the document head `h`: its live version
/// `v`, the index row `lp` of its live copy and its open schedule `sch`.
pub(super) const LIVE_JOINS: &str =
    "LEFT JOIN post_document_versions v ON v.post_id=h.post_id AND v.version=h.live_version
 LEFT JOIN posts lp ON h.live_version IS NOT NULL AND lp.space=h.space AND lp.category=h.category AND lp.slug=h.slug
 LEFT JOIN post_document_schedules sch ON sch.post_id=h.post_id AND sch.state IN ('waiting','blocked')";

/// The blocked time of the document head `h`, or NULL. Needs [`LIVE_JOINS`].
pub(super) fn managed_time() -> String {
    format!(
        "CASE WHEN sch.state='waiting' THEN NULL WHEN {} THEN lp.publish_at \
         WHEN sch.state='blocked' AND COALESCE(v.draft,TRUE)=TRUE THEN sch.due_at ELSE NULL END",
        crate::reach::refused_schedule("lp")
    )
}

/// The blocked time of the file post in the `posts` row `p`, or NULL when it is
/// not blocked or the user `q.user_id` is not [`told`].
pub(super) fn file_time() -> String {
    format!(
        "CASE WHEN {} AND {} THEN p.publish_at ELSE NULL END",
        told(),
        crate::reach::refused_schedule("p")
    )
}

/// The user `q.user_id` finds the blocked file post in the `posts` row `p` in
/// their list as an administrator, whether or not they may read it.
pub(super) fn listed_for_administrator() -> String {
    format!(
        "({} AND {ADMINISTRATOR})",
        crate::reach::refused_schedule("p")
    )
}

/// The user `q.user_id` is told when the file post in the `posts` row `p` is
/// blocked. Somebody who only has the draft shared is not.
fn told() -> String {
    format!("(p.author_id=q.user_id OR {ADMINISTRATOR})")
}

/// The user `q.user_id` is a site administrator who may write in the space of
/// the `posts` row `p`.
const ADMINISTRATOR: &str = "EXISTS(SELECT 1 FROM users administrator \
     JOIN space_permissions permission ON permission.user_id=administrator.id \
     WHERE administrator.id=q.user_id AND administrator.role='admin' \
     AND permission.space_slug=p.space AND permission.role IN ('author','editor','space-admin'))";

/// Whether `user` is told when the file post at `location` is blocked: its
/// author, and a site administrator who may write in its space.
pub async fn told_when_blocked(
    pool: &Pool,
    user: i64,
    location: &PostLocation,
) -> anyhow::Result<bool> {
    let sql = format!(
        "SELECT COUNT(*) FROM (SELECT CAST($1 AS BIGINT) AS user_id) q CROSS JOIN posts p \
         WHERE p.space=$2 AND p.category=$3 AND p.slug=$4 AND {}",
        told()
    );
    let told: i64 = sqlx::query_scalar(sq(&sql))
        .bind(user)
        .bind(&location.space)
        .bind(&location.category)
        .bind(&location.slug)
        .fetch_one(pool)
        .await?;
    Ok(told > 0)
}
