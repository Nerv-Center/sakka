//! Whether the schedule of a post is blocked, and for which time. The Posts
//! list, its filter, its count and the editor all read it from here.
//!
//! A post is blocked while its publication time does not publish it
//! (`reach::refused_schedule`), or while its editor schedule is `blocked` and
//! readers have no version of it. A new schedule replaces both.

use crate::post_documents::PostLocation;
use crate::{Db, Pool, sq};

/// What [`managed_time`] and [`LIVE_DRAFT`] read beside the document head `h`:
/// its live version `v`, the index row `lp` of its live copy, its open schedule
/// `sch`, and `gone` while the post is taken off the site and no build has
/// replaced its live version.
pub(super) const LIVE_JOINS: &str =
    "LEFT JOIN post_document_versions v ON v.post_id=h.post_id AND v.version=h.live_version
 LEFT JOIN posts lp ON h.live_version IS NOT NULL AND lp.space=h.space AND lp.category=h.category AND lp.slug=h.slug
 LEFT JOIN post_document_schedules sch ON sch.post_id=h.post_id AND sch.state IN ('waiting','blocked')
 LEFT JOIN post_public_retirements gone ON gone.post_id=h.post_id";

/// Whether the live copy of the document head `h` is a draft. NULL for a post
/// without a live version, unless it was taken off the site. The live version
/// of a post that was taken off the site still says that it is public; its
/// index row already says what the build makes of it, and a post without that
/// row is a draft. Needs [`LIVE_JOINS`].
pub(super) const LIVE_DRAFT: &str =
    "CASE WHEN gone.post_id IS NULL THEN v.draft ELSE COALESCE(lp.draft,TRUE) END";

/// The blocked time of the document head `h`, or NULL. Needs [`LIVE_JOINS`].
pub(super) fn managed_time() -> String {
    format!(
        "CASE WHEN sch.state='waiting' THEN NULL WHEN {} THEN lp.publish_at \
         WHEN sch.state='blocked' AND COALESCE({LIVE_DRAFT},TRUE)=TRUE THEN sch.due_at ELSE NULL END",
        crate::reach::refused_schedule("lp")
    )
}

/// The blocked time of the file post in the `posts` row `p`, or NULL when it is
/// not blocked or the user `q.user_id` is not [`told`].
pub(super) fn file_time() -> String {
    format!(
        "CASE WHEN {} AND {} THEN p.publish_at ELSE NULL END",
        crate::reach::refused_schedule("p"),
        told()
    )
}

/// The user `q.user_id` finds the post in the `posts` row `p` in their list and
/// may open it, because they are an administrator and it is blocked. A private
/// post stays with its author and those it is shared with, as it would once
/// published. A post with a document record has its own rules.
pub(super) fn open_to_administrator() -> String {
    format!(
        "({} AND p.visibility IN ('public','unlisted') AND {ADMINISTRATOR} \
         AND NOT EXISTS(SELECT 1 FROM post_document_heads record \
         WHERE record.space=p.space AND record.category=p.category AND record.slug=p.slug) \
         AND NOT EXISTS(SELECT 1 FROM post_route_reservations record \
         WHERE record.space=p.space AND record.category=p.category AND record.slug=p.slug))",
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
pub async fn told_when_blocked<'e>(
    executor: impl sqlx::Executor<'e, Database = Db>,
    user: i64,
    location: &PostLocation,
) -> anyhow::Result<bool> {
    holds(executor, user, location, &told()).await
}

/// Whether `user` may open the blocked post at `location` as an administrator.
/// Their list shows exactly these posts of other authors.
pub async fn blocked_for_administrator(
    pool: &Pool,
    user: i64,
    location: &PostLocation,
) -> anyhow::Result<bool> {
    holds(pool, user, location, &open_to_administrator()).await
}

/// Whether `condition` is true of the user `q.user_id` and the `posts` row `p`
/// at `location`.
async fn holds<'e>(
    executor: impl sqlx::Executor<'e, Database = Db>,
    user: i64,
    location: &PostLocation,
    condition: &str,
) -> anyhow::Result<bool> {
    let sql = format!(
        "SELECT COUNT(*) FROM (SELECT CAST($1 AS BIGINT) AS user_id) q CROSS JOIN posts p \
         WHERE p.space=$2 AND p.category=$3 AND p.slug=$4 AND {condition}"
    );
    let found: i64 = sqlx::query_scalar(sq(&sql))
        .bind(user)
        .bind(&location.space)
        .bind(&location.category)
        .bind(&location.slug)
        .fetch_one(executor)
        .await?;
    Ok(found > 0)
}
