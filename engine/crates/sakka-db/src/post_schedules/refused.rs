//! Scheduled posts whose author, or the account that set their time, lost
//! access before that time.
//!
//! [`block_scheduled_in`] decides it once, in the transaction that disables or
//! deletes the account or takes its write role, and records it on the posts.
//! Giving access back releases nothing: a post is released when its time is
//! changed or confirmed, it is published, or somebody who may change all of it
//! turns it into a draft. The SQL that reads the record is `reach::refused_schedule`.
//! This module reads and writes no files.

use crate::post_documents::PostLocation;
use crate::post_schedules::Tx;
use crate::{Db, Pool, content_references, reach, sq};

/// Block the scheduled posts that `user` wrote or set the time of, in `space`
/// or everywhere, before the caller takes the user's access. An author can lose
/// access only to a space where the enabled account holds a write role now, so
/// a post that got a new time after an earlier loss keeps it. The same holds
/// for the account that set the time, except when the whole account goes: it
/// may have no role in the space the post was moved to. A post whose time has
/// passed stays public and is not changed, and a draft has no schedule to
/// block. Whether a post trashed before the trash kept that is a draft is
/// decided when it comes back. The caller holds the publication queue, so no
/// scheduler publishes one of them at the same time.
pub(crate) async fn block_scheduled_in(
    tx: &mut Tx<'_>,
    user: i64,
    space: Option<&str>,
) -> Result<(), sqlx::Error> {
    let now = sakka_content::dates::now_seconds();
    let loses = |table: &str, home: &str| {
        format!(
            "((({table}.author_id=$2 OR {table}.scheduled_by=$2) AND {}) \
             OR ({table}.scheduled_by=$2 AND CAST($3 AS TEXT) IS NULL))",
            reach::may_write("$2", home),
        )
    };
    let posts = format!(
        "UPDATE posts SET access_lost_at=$1 WHERE {} \
         AND access_lost_at IS NULL AND draft=FALSE AND NOT {due} AND (CAST($3 AS TEXT) IS NULL OR space=$3)",
        loses("posts", "posts.space"),
        due = reach::due_by("posts.publish_at", now),
    );
    let trashed = format!(
        "UPDATE trashed_post_authors SET access_lost_at=$1 WHERE access_lost_at IS NULL AND draft IS NOT TRUE \
         AND reference_key IN (SELECT post.key FROM content_references post \
         JOIN content_references home ON home.key=post.owner_key WHERE home.kind='space' \
         AND (CAST($3 AS TEXT) IS NULL OR home.slug=$3) \
         AND {})",
        loses("trashed_post_authors", "home.slug"),
    );
    for sql in [posts, trashed] {
        sqlx::query(sq(&sql))
            .bind(now)
            .bind(user)
            .bind(space)
            .execute(&mut **tx)
            .await?;
    }
    let schedules = format!(
        "UPDATE post_document_schedules SET state='blocked' WHERE state='waiting' \
         AND post_id IN (SELECT h.post_id FROM post_document_heads h \
         WHERE (h.owner_id=$1 OR post_document_schedules.requested_by=$1) AND (CAST($2 AS TEXT) IS NULL OR h.space=$2) AND {})",
        reach::may_write("$1", "h.space"),
    );
    sqlx::query(sq(&schedules))
        .bind(user)
        .bind(space)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Record that `user` set or confirmed the time of the post at `location`, which
/// is stored already. Without an account the post keeps no record of it.
pub async fn set_scheduled_by_in(
    tx: &mut Tx<'_>,
    location: &PostLocation,
    user: Option<i64>,
) -> anyhow::Result<()> {
    sqlx::query(sq(
        "UPDATE posts SET scheduled_by=$1 WHERE space=$2 AND category=$3 AND slug=$4",
    ))
    .bind(user)
    .bind(&location.space)
    .bind(&location.category)
    .bind(&location.slug)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Drop the record of the post at `location`. Somebody who may change all of it
/// turns it into a draft, which has no schedule to block, or somebody who may
/// schedule it confirms its time.
pub async fn forget_refusal_in(tx: &mut Tx<'_>, location: &PostLocation) -> anyhow::Result<()> {
    sqlx::query(sq(
        "UPDATE posts SET access_lost_at=NULL WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(&location.space)
    .bind(&location.category)
    .bind(&location.slug)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// The public posts the document store manages whose publication time passed
/// without publishing them, for the caller to check their files.
pub async fn refused_managed_posts<'e>(
    executor: impl sqlx::Executor<'e, Database = Db>,
    now: jiff::Timestamp,
) -> anyhow::Result<Vec<PostLocation>> {
    let sql = format!(
        "SELECT p.space,p.category,p.slug FROM posts p WHERE p.draft=FALSE AND {} AND {} \
         AND EXISTS (SELECT 1 FROM post_route_reservations r \
         WHERE r.space=p.space AND r.category=p.category AND r.slug=p.slug)",
        reach::refused_schedule("p"),
        reach::due_by("p.publish_at", now.as_second()),
    );
    let rows: Vec<(String, String, String)> = sqlx::query_as(sq(&sql)).fetch_all(executor).await?;
    Ok(rows
        .into_iter()
        .map(|(space, category, slug)| PostLocation {
            space,
            category,
            slug,
        })
        .collect())
}

/// Make each of the [`refused_managed_posts`] that `writable` names a draft,
/// and count them. Any other stays off the site through its record.
pub async fn withdraw_refused_posts(
    pool: &Pool,
    now: jiff::Timestamp,
    writable: &[PostLocation],
) -> anyhow::Result<usize> {
    if writable.is_empty() {
        return Ok(0);
    }
    let mut tx = content_references::begin_write(pool).await?;
    let mut withdrawn = 0;
    for post in refused_managed_posts(&mut **tx, now).await? {
        if writable.contains(&post) && withdraw(&mut tx, &post, now.as_second()).await? {
            withdrawn += 1;
        }
    }
    tx.commit().await?;
    Ok(withdrawn)
}

/// Make a managed post a draft. A post that cannot be changed now, such as one
/// with a publication in progress, stays as it was and answers `false`.
async fn withdraw(tx: &mut Tx<'_>, post: &PostLocation, now: i64) -> anyhow::Result<bool> {
    let mut savepoint = sqlx::Connection::begin(&mut **tx).await?;
    match crate::post_documents::withdraw_refused_in(&mut savepoint, post, now).await {
        Ok(withdrawn) => {
            savepoint.commit().await?;
            Ok(withdrawn)
        }
        Err(error) if error.is_database_failure() => Err(error.into()),
        Err(error) => {
            savepoint.rollback().await?;
            eprintln!(
                "WARNING: scheduled post {}/{}/{} was not made a draft: {}",
                post.space,
                post.category,
                post.slug,
                error.cause()
            );
            Ok(false)
        }
    }
}
