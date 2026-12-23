//! Scheduled posts whose author lost access before their time.
//!
//! [`block_scheduled_in`] decides it once, in the transaction that disables or
//! deletes the account or takes its write role, and records it on the posts.
//! Giving access back releases nothing: a post is released when its time is
//! changed or it is published. The SQL that reads the record is
//! `reach::refused_schedule`. This module reads and writes no files.

use crate::post_documents::PostLocation;
use crate::post_schedules::Tx;
use crate::{Db, Pool, content_references, sq};

/// Block every scheduled post of `user`, in `space` or everywhere. A post whose
/// time has passed stays public. The caller holds the publication queue, so no
/// scheduler publishes one of them at the same time, and calls this before it
/// deletes the account.
pub(crate) async fn block_scheduled_in(
    tx: &mut Tx<'_>,
    user: i64,
    space: Option<&str>,
) -> Result<(), sqlx::Error> {
    let now = sakka_content::dates::now_seconds();
    for sql in [
        "UPDATE posts SET access_lost_at=$1 WHERE author_id=$2 AND access_lost_at IS NULL \
         AND publish_at IS NOT NULL AND publish_at<>'' \
         AND (CAST($3 AS TEXT) IS NULL OR space=$3)",
        "UPDATE trashed_post_authors SET access_lost_at=$1 WHERE author_id=$2 AND access_lost_at IS NULL \
         AND (CAST($3 AS TEXT) IS NULL OR reference_key IN (SELECT post.key FROM content_references post \
         JOIN content_references home ON home.key=post.owner_key WHERE home.kind='space' AND home.slug=$3))",
    ] {
        sqlx::query(sq(sql))
            .bind(now)
            .bind(user)
            .bind(space)
            .execute(&mut **tx)
            .await?;
    }
    sqlx::query(sq(
        "UPDATE post_document_schedules SET state='blocked' WHERE requested_by=$1 AND state='waiting' \
         AND (CAST($2 AS TEXT) IS NULL OR post_id IN (SELECT post_id FROM post_document_heads WHERE space=$2))",
    ))
    .bind(user)
    .bind(space)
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
        crate::reach::refused_schedule("p"),
        crate::reach::due_by("p.publish_at", now.as_second()),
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

/// Make each of the [`refused_managed_posts`] that `writable` names a draft
/// without a publication time, and count them. Any other stays off the site
/// through its record.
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
    for post in refused_managed_posts(&mut *tx, now).await? {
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
