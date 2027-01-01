//! Background category deletes are recorded as job rows; at most one unended
//! (`running` or `stopped`) row exists per category. Every write to the table
//! runs under the engine's project write gate, so reads here take no row lock.

use std::collections::HashSet;

use anyhow::Result;

use crate::{Db, Pool, begin_write, sq};

pub mod state {
    pub const RUNNING: &str = "running";
    pub const STOPPED: &str = "stopped";
    pub const FINISHED: &str = "finished";
    pub const KEPT: &str = "kept";
}

pub mod phase {
    pub const POSTS: &str = "posts";
    pub const RECORDS: &str = "records";
}

pub mod reason {
    pub const STOPPED_BY: &str = "stopped_by";
    pub const LOST_ACCESS: &str = "lost_access";
    pub const PUBLISHING: &str = "publishing";
    pub const ADDRESS_IN_USE: &str = "address_in_use";
    pub const CROSS_SPACE: &str = "cross_space";
    pub const UNMATCHED_FILE: &str = "unmatched_file";
    pub const NOT_A_POST: &str = "not_a_post";
    pub const TARGET_MISSING: &str = "target_missing";
    pub const SERVER_ERROR: &str = "server_error";
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Deletion {
    pub id: i64,
    pub space: String,
    pub category: String,
    pub target_space: Option<String>,
    pub target_category: Option<String>,
    pub state: String,
    pub phase: String,
    pub stop_reason: Option<String>,
    pub stop_detail: Option<String>,
    pub acting_user_id: Option<i64>,
    pub acting_name: String,
    pub started_by: Option<i64>,
    pub started_at: i64,
    pub moved_to_general: i64,
    pub moved_to_target: i64,
    pub remaining: i64,
    pub waiting_since: Option<i64>,
    pub updated_at: i64,
    pub ended_at: Option<i64>,
}

pub struct NewDeletion<'a> {
    pub space: &'a str,
    pub category: &'a str,
    pub target: Option<(&'a str, &'a str)>,
    pub user_id: i64,
    pub username: &'a str,
    pub selected: &'a [String],
    pub remaining: i64,
    pub now: i64,
}

pub struct Progress {
    pub to_general: i64,
    pub to_target: i64,
    pub remaining: i64,
    pub phase: &'static str,
    pub now: i64,
}

pub enum BatchStart<'a> {
    Granted(sqlx::Transaction<'a, Db>, Deletion),
    LostAccess(Deletion),
    TargetMissing(Deletion),
    Idle,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Wait {
    Waiting,
    TimedOut,
}

#[derive(Debug)]
pub enum Transition {
    Done(Deletion),
    WrongState(Deletion),
    Missing,
}

#[derive(Debug, Clone, serde::Serialize, schemars::JsonSchema, sqlx::FromRow)]
pub struct CategoryDeletion {
    pub id: i64,
    pub space: String,
    pub category: String,
    pub target_space: Option<String>,
    pub target_category: Option<String>,
    pub state: String,
    pub phase: String,
    pub stop_reason: Option<String>,
    pub stop_detail: Option<String>,
    pub acting_name: String,
    pub started_at: i64,
    pub moved_to_general: i64,
    pub moved_to_target: i64,
    pub remaining: i64,
    pub waiting_since: Option<i64>,
    pub ended_at: Option<i64>,
    pub target_space_name: Option<String>,
    pub target_category_name: Option<String>,
}

pub async fn insert_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    new: &NewDeletion<'_>,
) -> Result<Deletion> {
    let (target_space, target_category) = match new.target {
        Some((space, category)) => (Some(space), Some(category)),
        None => (None, None),
    };
    let row = sqlx::query_as::<_, Deletion>(sq("INSERT INTO category_deletions
            (space, category, target_space, target_category, state, phase,
            acting_user_id, acting_name, started_by, started_at, remaining, updated_at)
         VALUES ($1, $2, $3, $4, 'running', 'posts', $5, $6, $5, $7, $8, $8)
         RETURNING *"))
    .bind(new.space)
    .bind(new.category)
    .bind(target_space)
    .bind(target_category)
    .bind(new.user_id)
    .bind(new.username)
    .bind(new.now)
    .bind(new.remaining)
    .fetch_one(&mut **tx)
    .await?;

    for slug in new.selected {
        sqlx::query(sq(
            "INSERT INTO category_deletion_selected (deletion_id, slug)
             VALUES ($1, $2)",
        ))
        .bind(row.id)
        .bind(slug)
        .execute(&mut **tx)
        .await?;
    }
    Ok(row)
}

pub async fn selected_among_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    id: i64,
    slugs: &[String],
) -> Result<HashSet<String>> {
    if slugs.is_empty() {
        return Ok(HashSet::new());
    }
    let mut query = sqlx::QueryBuilder::<Db>::new(
        "SELECT slug FROM category_deletion_selected WHERE deletion_id = ",
    );
    query.push_bind(id).push(" AND slug IN (");
    for (index, slug) in slugs.iter().enumerate() {
        if index != 0 {
            query.push(", ");
        }
        query.push_bind(slug);
    }
    query.push(")");
    let selected = query
        .build_query_scalar::<String>()
        .fetch_all(&mut **tx)
        .await?;
    Ok(selected.into_iter().collect())
}

const UNENDED_SQL: &str = "SELECT * FROM category_deletions
         WHERE space=$1 AND category=$2 AND state IN ('running', 'stopped')";

pub async fn unended(pool: &Pool, space: &str, category: &str) -> Result<Option<Deletion>> {
    Ok(sqlx::query_as::<_, Deletion>(sq(UNENDED_SQL))
        .bind(space)
        .bind(category)
        .fetch_optional(pool)
        .await?)
}

pub async fn unended_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    space: &str,
    category: &str,
) -> Result<Option<Deletion>> {
    Ok(sqlx::query_as::<_, Deletion>(sq(UNENDED_SQL))
        .bind(space)
        .bind(category)
        .fetch_optional(&mut **tx)
        .await?)
}

const UNENDED_INTO_SQL: &str = "SELECT EXISTS(SELECT 1 FROM category_deletions
         WHERE target_space=$1 AND target_category=$2
           AND state IN ('running', 'stopped'))";

pub async fn unended_into(pool: &Pool, space: &str, category: &str) -> Result<bool> {
    Ok(sqlx::query_scalar::<_, bool>(sq(UNENDED_INTO_SQL))
        .bind(space)
        .bind(category)
        .fetch_one(pool)
        .await?)
}

pub async fn unended_into_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    space: &str,
    category: &str,
) -> Result<bool> {
    Ok(sqlx::query_scalar::<_, bool>(sq(UNENDED_INTO_SQL))
        .bind(space)
        .bind(category)
        .fetch_one(&mut **tx)
        .await?)
}

pub async fn deleting_categories(pool: &Pool, space: &str) -> Result<HashSet<String>> {
    let categories = sqlx::query_scalar::<_, String>(sq("SELECT category FROM category_deletions
         WHERE space=$1 AND state IN ('running', 'stopped')"))
    .bind(space)
    .fetch_all(pool)
    .await?;
    Ok(categories.into_iter().collect())
}

pub async fn runnable(pool: &Pool, now: i64) -> Result<Vec<i64>> {
    Ok(
        sqlx::query_scalar::<_, i64>(sq("SELECT id FROM category_deletions
         WHERE state='running'
           AND (waiting_since IS NULL OR updated_at <= $1 - 10)
         ORDER BY id"))
        .bind(now)
        .fetch_all(pool)
        .await?,
    )
}

pub async fn begin_batch(pool: &Pool, id: i64) -> Result<BatchStart<'_>> {
    let mut tx = crate::content_references::begin_write(pool).await?;
    let Some(row) =
        sqlx::query_as::<_, Deletion>(sq("SELECT * FROM category_deletions WHERE id=$1"))
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
    else {
        tx.rollback().await?;
        return Ok(BatchStart::Idle);
    };
    if row.state != state::RUNNING {
        tx.rollback().await?;
        return Ok(BatchStart::Idle);
    }
    let Some(user_id) = row.acting_user_id else {
        tx.rollback().await?;
        return Ok(BatchStart::LostAccess(row));
    };
    // A disabled account keeps its roles, so those do not tell.
    let enabled = crate::grant_authority::lock_user(&mut tx, user_id).await?
        && !sqlx::query_scalar::<_, bool>(sq("SELECT disabled FROM users WHERE id=$1"))
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await?;
    if !enabled {
        tx.rollback().await?;
        return Ok(BatchStart::LostAccess(row));
    }

    let mut spaces = vec![row.space.clone()];
    if let Some(target_space) = &row.target_space {
        spaces.push(target_space.clone());
    }
    spaces.sort_unstable();
    spaces.dedup();
    for space in spaces {
        let is_source = space == row.space;
        if crate::grant_authority::lock_space(&mut tx, &space)
            .await?
            .is_none()
        {
            tx.rollback().await?;
            return Ok(if is_source {
                BatchStart::Idle
            } else {
                BatchStart::TargetMissing(row)
            });
        }
        let role = sqlx::query_scalar::<_, String>(sq(
            "SELECT role FROM space_permissions WHERE user_id=$1 AND space_slug=$2",
        ))
        .bind(user_id)
        .bind(&space)
        .fetch_optional(&mut *tx)
        .await?;
        if !role
            .as_deref()
            .is_some_and(crate::permissions::is_write_role)
        {
            tx.rollback().await?;
            return Ok(BatchStart::LostAccess(row));
        }
    }
    Ok(BatchStart::Granted(tx, row))
}

pub async fn record_progress_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    id: i64,
    progress: &Progress,
) -> Result<()> {
    sqlx::query(sq("UPDATE category_deletions
            SET moved_to_general=moved_to_general+$1,
                moved_to_target=moved_to_target+$2,
                remaining=$3, phase=$4, updated_at=$5, waiting_since=NULL
          WHERE id=$6"))
    .bind(progress.to_general)
    .bind(progress.to_target)
    .bind(progress.remaining)
    .bind(progress.phase)
    .bind(progress.now)
    .bind(id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// End a delete whose last batch moved `to_general` and `to_target` posts.
pub async fn finish_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    id: i64,
    to_general: i64,
    to_target: i64,
    now: i64,
) -> Result<()> {
    sqlx::query(sq("UPDATE category_deletions
            SET state='finished', remaining=0, ended_at=$1, updated_at=$1,
                waiting_since=NULL,
                moved_to_general=moved_to_general+$3,
                moved_to_target=moved_to_target+$4
          WHERE id=$2"))
    .bind(now)
    .bind(id)
    .bind(to_general)
    .bind(to_target)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn record_stop(
    pool: &Pool,
    id: i64,
    reason: &str,
    detail: Option<&str>,
    now: i64,
) -> Result<()> {
    let mut tx = begin_write(pool).await?;
    sqlx::query(sq("UPDATE category_deletions
            SET state='stopped', stop_reason=$2, stop_detail=$3,
                updated_at=$4, waiting_since=NULL
          WHERE id=$1 AND state='running'"))
    .bind(id)
    .bind(reason)
    .bind(detail)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn record_wait(pool: &Pool, id: i64, now: i64, limit_seconds: i64) -> Result<Wait> {
    let mut tx = begin_write(pool).await?;
    let waiting_since = sqlx::query_as::<_, (i64,)>(sq("UPDATE category_deletions
            SET waiting_since=COALESCE(waiting_since, $2), updated_at=$2
          WHERE id=$1 AND state='running'
          RETURNING waiting_since"))
    .bind(id)
    .bind(now)
    .fetch_optional(&mut **tx)
    .await?
    .map(|(waiting_since,)| waiting_since);

    let result = if let Some(waiting_since) = waiting_since {
        if now - waiting_since >= limit_seconds {
            sqlx::query(sq("UPDATE category_deletions
                    SET state='stopped', stop_reason='publishing', stop_detail=NULL,
                        waiting_since=NULL, updated_at=$2
                  WHERE id=$1 AND state='running'"))
            .bind(id)
            .bind(now)
            .execute(&mut **tx)
            .await?;
            Wait::TimedOut
        } else {
            Wait::Waiting
        }
    } else {
        Wait::Waiting
    };
    tx.commit().await?;
    Ok(result)
}

async fn unended_or_latest(
    tx: &mut sqlx::Transaction<'_, Db>,
    space: &str,
    category: &str,
) -> Result<Option<Deletion>> {
    let row = sqlx::query_as::<_, Deletion>(sq("SELECT * FROM category_deletions
         WHERE space=$1 AND category=$2 AND state IN ('running', 'stopped')
         ORDER BY id DESC LIMIT 1"))
    .bind(space)
    .bind(category)
    .fetch_optional(&mut **tx)
    .await?;
    if row.is_some() {
        return Ok(row);
    }
    Ok(
        sqlx::query_as::<_, Deletion>(sq("SELECT * FROM category_deletions
         WHERE space=$1 AND category=$2 ORDER BY id DESC LIMIT 1"))
        .bind(space)
        .bind(category)
        .fetch_optional(&mut **tx)
        .await?,
    )
}

pub async fn stop_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    space: &str,
    category: &str,
    by_name: &str,
    now: i64,
) -> Result<Transition> {
    let Some(row) = unended_or_latest(tx, space, category).await? else {
        return Ok(Transition::Missing);
    };
    if row.state != state::RUNNING {
        return Ok(Transition::WrongState(row));
    }
    let updated = sqlx::query_as::<_, Deletion>(sq("UPDATE category_deletions
            SET state='stopped', stop_reason='stopped_by', stop_detail=$2,
                waiting_since=NULL, updated_at=$3
          WHERE id=$1
          RETURNING *"))
    .bind(row.id)
    .bind(by_name)
    .bind(now)
    .fetch_one(&mut **tx)
    .await?;
    Ok(Transition::Done(updated))
}

pub async fn resume_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    space: &str,
    category: &str,
    user_id: i64,
    username: &str,
    now: i64,
) -> Result<Transition> {
    let Some(row) = unended_or_latest(tx, space, category).await? else {
        return Ok(Transition::Missing);
    };
    if row.state != state::STOPPED {
        return Ok(Transition::WrongState(row));
    }
    let updated = sqlx::query_as::<_, Deletion>(sq("UPDATE category_deletions
            SET state='running', acting_user_id=$2, acting_name=$3,
                stop_reason=NULL, stop_detail=NULL, waiting_since=NULL,
                updated_at=$4
          WHERE id=$1
          RETURNING *"))
    .bind(row.id)
    .bind(user_id)
    .bind(username)
    .bind(now)
    .fetch_one(&mut **tx)
    .await?;
    Ok(Transition::Done(updated))
}

pub async fn keep_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    space: &str,
    category: &str,
    now: i64,
) -> Result<Transition> {
    let Some(row) = unended_or_latest(tx, space, category).await? else {
        return Ok(Transition::Missing);
    };
    if row.state != state::STOPPED {
        return Ok(Transition::WrongState(row));
    }
    let updated = sqlx::query_as::<_, Deletion>(sq("UPDATE category_deletions
            SET state='kept', ended_at=$2, updated_at=$2
          WHERE id=$1
          RETURNING *"))
    .bind(row.id)
    .bind(now)
    .fetch_one(&mut **tx)
    .await?;
    Ok(Transition::Done(updated))
}

pub async fn list_for_space(
    pool: &Pool,
    space: &str,
    ended_since: i64,
) -> Result<Vec<CategoryDeletion>> {
    let sql = format!(
        "{VIEW_SELECT}
           WHERE d.space=$1
             AND (d.state IN ('running', 'stopped') OR d.ended_at >= $2)
           ORDER BY d.id"
    );
    Ok(sqlx::query_as::<_, CategoryDeletion>(sq(&sql))
        .bind(space)
        .bind(ended_since)
        .fetch_all(pool)
        .await?)
}

const VIEW_SELECT: &str = "SELECT d.id, d.space, d.category, d.target_space, d.target_category,
                d.state, d.phase, d.stop_reason, d.stop_detail, d.acting_name,
                d.started_at, d.moved_to_general, d.moved_to_target, d.remaining,
                d.waiting_since, d.ended_at, s.name AS target_space_name,
                c.name AS target_category_name
           FROM category_deletions d
           LEFT JOIN spaces s ON s.slug=d.target_space
           LEFT JOIN categories c
             ON c.space=d.target_space AND c.slug=d.target_category";

pub async fn view(pool: &Pool, id: i64) -> Result<Option<CategoryDeletion>> {
    let sql = format!("{VIEW_SELECT} WHERE d.id=$1");
    Ok(sqlx::query_as::<_, CategoryDeletion>(sq(&sql))
        .bind(id)
        .fetch_optional(pool)
        .await?)
}

pub async fn delete_ended_before(pool: &Pool, cutoff: i64) -> Result<u64> {
    let mut tx = begin_write(pool).await?;
    let deleted = sqlx::query(sq("DELETE FROM category_deletions
          WHERE state IN ('finished', 'kept') AND ended_at < $1"))
    .bind(cutoff)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(deleted)
}

#[cfg(test)]
mod tests;
