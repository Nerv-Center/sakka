//! Scheduled publication follows explicit saves and ignores automatic typing.
//! Dispatch admits captured revisions without filesystem writes.
use crate::grant_authority::{GrantActor, WriteActor};
use crate::post_documents::{DocumentError, PostLocation, PostSchedule, PostScheduleState};
use crate::{Db, Pool, begin_write, sq};
use sakka_content::content::refused_schedules::RefusedSchedules;
use sakka_content::dates;
use serde::{Deserialize, Serialize};
mod refused;
pub(crate) use refused::block_scheduled_in;
pub use refused::{
    forget_refusal_in, refused_managed_posts, set_scheduled_by_in, withdraw_refused_posts,
};
type Tx<'a> = sqlx::Transaction<'a, Db>;
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScheduleRequest {
    pub expected_revision: String,
    pub expected_schedule_version: Option<String>,
    pub due_at: String,
    pub request_id: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CancelScheduleRequest {
    pub expected_schedule_version: String,
}
fn valid_id(id: &str) -> Result<(), DocumentError> {
    if uuid::Uuid::parse_str(id)
        .ok()
        .is_none_or(|u| u.to_string() != id)
    {
        return Err(DocumentError::Invalid("Invalid schedule ID".into()));
    }
    Ok(())
}
fn version(value: &str) -> Result<i64, DocumentError> {
    let number = value
        .parse::<i64>()
        .map_err(|_| DocumentError::Invalid("Invalid saved revision".into()))?;
    if number <= 0 || number.to_string() != value {
        return Err(DocumentError::Invalid("Invalid saved revision".into()));
    }
    Ok(number)
}
/// Fixed-width UTC strings sort chronologically without discarding fractional seconds.
pub(crate) fn canonical_due_at(value: &str) -> Result<String, DocumentError> {
    if value.len() > 64 {
        return Err(DocumentError::Invalid("Invalid schedule time".into()));
    }
    let time = dates::parse_rfc3339(value)
        .map_err(|_| DocumentError::Invalid("Invalid schedule time".into()))?;
    if !(0..=9999).contains(&time.utc_year()) {
        return Err(DocumentError::Invalid(
            "Schedule time must use a four-digit UTC year".into(),
        ));
    }
    Ok(time.to_utc_nanos())
}
#[derive(sqlx::FromRow)]
struct ScheduleRow {
    post_id: String,
    version: i64,
    saved_revision: i64,
    due_at: String,
    requested_by: i64,
    request_id: String,
    state: String,
    operation_id: Option<String>,
}
impl ScheduleRow {
    fn response(&self) -> Result<PostSchedule, DocumentError> {
        Ok(PostSchedule {
            version: self.version.to_string(),
            saved_revision: self.saved_revision.to_string(),
            due_at: self.due_at.clone(),
            state: PostScheduleState::try_from(self.state.as_str())?,
            operation_id: self.operation_id.clone(),
        })
    }
}
async fn row(tx: &mut Tx<'_>, post: &str) -> Result<Option<ScheduleRow>, DocumentError> {
    #[cfg(feature = "postgres")]
    let sql = "SELECT post_id,version,saved_revision,due_at,requested_by,request_id,state,operation_id FROM post_document_schedules WHERE post_id=$1 FOR UPDATE";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT post_id,version,saved_revision,due_at,requested_by,request_id,state,operation_id FROM post_document_schedules WHERE post_id=$1";
    Ok(sqlx::query_as(sq(sql))
        .bind(post)
        .fetch_optional(&mut **tx)
        .await?)
}
async fn normalize_in(tx: &mut Tx<'_>) -> Result<(), DocumentError> {
    let ready: bool =
        sqlx::query_scalar("SELECT canonical_due_times FROM post_schedule_state WHERE id=1")
            .fetch_one(&mut **tx)
            .await?;
    if ready {
        return Ok(());
    }
    let old: Vec<(String, String, Option<i64>)> =
        sqlx::query_as("SELECT s.post_id,s.due_at,CASE WHEN s.state='waiting' AND NOT EXISTS(SELECT 1 FROM post_schedule_requests r WHERE r.request_id=s.request_id) THEN s.saved_revision ELSE NULL END FROM post_document_schedules s")
            .fetch_all(&mut **tx)
            .await?;
    for (post, due, legacy_revision) in old {
        // The legacy file scheduler skipped drafts. A timestamp alone never
        // authorized publication; explicit request receipts preserve consent.
        if let Some(revision) = legacy_revision {
            let raw: String = sqlx::query_scalar(sq(
                "SELECT raw_post FROM post_document_revisions WHERE post_id=$1 AND revision=$2",
            ))
            .bind(&post)
            .bind(revision)
            .fetch_one(&mut **tx)
            .await?;
            let captured = sakka_content::content::source_envelope::SourceEnvelope::parse(raw)
                .map_err(|error| DocumentError::Storage(error.into()))?;
            if captured.draft().metadata.draft {
                sqlx::query(sq(
                    "UPDATE post_document_schedules SET state='cancelled' WHERE post_id=$1",
                ))
                .bind(&post)
                .execute(&mut **tx)
                .await?;
            }
        }
        let canonical = canonical_due_at(&due).map_err(|e| {
            DocumentError::Storage(anyhow::anyhow!("Stored schedule time is invalid: {e}"))
        })?;
        if due != canonical {
            sqlx::query(sq(
                "UPDATE post_document_schedules SET due_at=$1 WHERE post_id=$2",
            ))
            .bind(canonical)
            .bind(post)
            .execute(&mut **tx)
            .await?;
        }
    }
    sqlx::query("UPDATE post_schedule_state SET canonical_due_times=TRUE WHERE id=1")
        .execute(&mut **tx)
        .await?;
    Ok(())
}
/// Startup data upgrade uses Rust so both databases preserve all nine fractional digits.
pub(crate) async fn normalize_legacy_due_times(pool: &Pool) -> Result<(), DocumentError> {
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    normalize_in(&mut tx).await?;
    tx.commit().await?;
    Ok(())
}
/// [`schedule_post_audited`] without an audit row, for tests: it takes a time
/// that has passed too.
#[cfg(any(test, feature = "test-support"))]
pub async fn schedule_post(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    request: ScheduleRequest,
) -> Result<PostSchedule, DocumentError> {
    schedule_post_audited(pool, actor, post, request, None, || {
        jiff::Timestamp::UNIX_EPOCH
    })
    .await
}

/// Capture a chosen retained revision without admitting publication work, for
/// a time after `now`, which is read once the write lock is held. Commits `audit`, by the checked actor, with a new
/// schedule, on the post's address. A replayed request writes no row, and gets
/// its answer also when its time has passed since.
pub async fn schedule_post_audited(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    request: ScheduleRequest,
    audit: Option<crate::audit::PostEntry<'_>>,
    now: impl FnOnce() -> jiff::Timestamp,
) -> Result<PostSchedule, DocumentError> {
    valid_id(post)?;
    valid_id(&request.request_id)?;
    let saved = version(&request.expected_revision)?;
    let expected = request
        .expected_schedule_version
        .as_deref()
        .map(version)
        .transpose()?;
    let due = canonical_due_at(&request.due_at)?;
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let actor = WriteActor::hold(&mut tx, actor).await?;
    normalize_in(&mut tx).await?;
    crate::publications::posts::authorize(&mut tx, &actor, post).await?;
    let receipt:Option<(String,i64,i64,Option<i64>,String,String)>=sqlx::query_as(sq("SELECT post_id,actor_id,saved_revision,expected_version,due_at,result_json FROM post_schedule_requests WHERE request_id=$1")).bind(&request.request_id).fetch_optional(&mut **tx).await?;
    if let Some((original, owner, revision, old_expected, old_due, json)) = receipt {
        if original != post
            || owner != actor.user_id()
            || revision != saved
            || old_expected != expected
            || old_due != due
        {
            return Err(DocumentError::Conflict);
        }
        let result = serde_json::from_str(&json).map_err(|e| DocumentError::Storage(e.into()))?;
        tx.commit().await?;
        return Ok(result);
    }
    // The next tick would publish the post, which only publishing it may do.
    if due <= dates::utc_nanos(now()) {
        return Err(DocumentError::Invalid(
            "The publish time has passed.".into(),
        ));
    }
    let exists: Option<i64> = sqlx::query_scalar(sq(
        "SELECT revision FROM post_document_revisions WHERE post_id=$1 AND revision=$2",
    ))
    .bind(post)
    .bind(saved)
    .fetch_optional(&mut **tx)
    .await?;
    if exists.is_none() {
        return Err(DocumentError::Missing);
    }
    let (space, category, slug): (String, String, String) = sqlx::query_as(sq(
        "SELECT space,category,slug FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(&mut **tx)
    .await?;
    crate::publications::posts::publishable(&space, &category, &slug)?;
    let current = row(&mut tx, post).await?;
    if current.as_ref().map(|r| r.version) != expected {
        return Err(DocumentError::Conflict);
    }
    if let Some(previous) = &current
        && previous.state == "admitted"
    {
        let status: Option<String> =
            sqlx::query_scalar(sq("SELECT status FROM publication_operations WHERE id=$1"))
                .bind(previous.operation_id.as_deref())
                .fetch_optional(&mut **tx)
                .await?;
        if status
            .as_deref()
            .is_some_and(|s| matches!(s, "queued" | "building"))
        {
            return Err(DocumentError::PublishingInProgress);
        }
    }
    let next = current
        .map(|r| r.version.checked_add(1).ok_or(DocumentError::Limit))
        .transpose()?
        .unwrap_or(1);
    let result = PostSchedule {
        version: next.to_string(),
        saved_revision: saved.to_string(),
        due_at: due.clone(),
        state: PostScheduleState::Waiting,
        operation_id: None,
    };
    sqlx::query(sq("INSERT INTO post_document_schedules(post_id,version,saved_revision,due_at,requested_by,requested_at,request_id,state,operation_id) VALUES($1,$2,$3,$4,$5,$6,$7,'waiting',NULL) ON CONFLICT(post_id) DO UPDATE SET version=excluded.version,saved_revision=excluded.saved_revision,due_at=excluded.due_at,requested_by=excluded.requested_by,requested_at=excluded.requested_at,request_id=excluded.request_id,state='waiting',operation_id=NULL")).bind(post).bind(next).bind(saved).bind(&due).bind(actor.user_id()).bind(dates::now_seconds()).bind(&request.request_id).execute(&mut **tx).await?;
    sqlx::query(sq(
        "UPDATE post_document_heads SET address_follows_title=FALSE WHERE post_id=$1",
    ))
    .bind(post)
    .execute(&mut **tx)
    .await?;
    let json = serde_json::to_string(&result).map_err(|e| DocumentError::Storage(e.into()))?;
    sqlx::query(sq("INSERT INTO post_schedule_requests(request_id,post_id,actor_id,saved_revision,expected_version,due_at,result_json) VALUES($1,$2,$3,$4,$5,$6,$7)")).bind(&request.request_id).bind(post).bind(actor.user_id()).bind(saved).bind(expected).bind(due).bind(json).execute(&mut **tx).await?;
    crate::post_documents::slots::keep_slot_in(&mut tx, post, saved).await?;
    if let Some(entry) = audit {
        entry
            .log_in(&mut tx, actor.account_id(), &space, &category, &slug)
            .await
            .map_err(DocumentError::Storage)?;
    }
    tx.commit().await?;
    Ok(result)
}
/// Cancel only waiting or blocked intent; an admitted operation owns its own lifecycle.
pub async fn cancel_schedule(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
) -> Result<PostSchedule, DocumentError> {
    cancel_schedule_audited(pool, actor, post, expected, None).await
}

/// [`cancel_schedule`] that also commits `audit`, by the checked actor, when
/// it cancels, on the post's address. A repeated cancel writes no row.
pub async fn cancel_schedule_audited(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
    audit: Option<crate::audit::PostEntry<'_>>,
) -> Result<PostSchedule, DocumentError> {
    valid_id(post)?;
    let expected = version(expected)?;
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let actor = WriteActor::hold(&mut tx, actor).await?;
    normalize_in(&mut tx).await?;
    crate::publications::posts::authorize(&mut tx, &actor, post).await?;
    let mut current = row(&mut tx, post).await?.ok_or(DocumentError::Missing)?;
    if current.state == "cancelled" && expected.checked_add(1) == Some(current.version) {
        let result = current.response()?;
        tx.commit().await?;
        return Ok(result);
    }
    if current.version != expected || !matches!(current.state.as_str(), "waiting" | "blocked") {
        return Err(DocumentError::Conflict);
    }
    current.version = expected.checked_add(1).ok_or(DocumentError::Limit)?;
    current.state = "cancelled".into();
    sqlx::query(sq(
        "UPDATE post_document_schedules SET version=$1,state='cancelled' WHERE post_id=$2",
    ))
    .bind(current.version)
    .bind(post)
    .execute(&mut **tx)
    .await?;
    if let Some(entry) = audit {
        let (space, category, slug): (String, String, String) = sqlx::query_as(sq(
            "SELECT space,category,slug FROM post_document_heads WHERE post_id=$1",
        ))
        .bind(post)
        .fetch_one(&mut **tx)
        .await?;
        entry
            .log_in(&mut tx, actor.account_id(), &space, &category, &slug)
            .await
            .map_err(DocumentError::Storage)?;
    }
    let result = current.response()?;
    tx.commit().await?;
    Ok(result)
}
/// [`dispatch_due_posts_except`] for tests, with no file being renamed.
#[cfg(any(test, feature = "test-support"))]
pub async fn dispatch_due_posts(pool: &Pool, now: jiff::Timestamp) -> Result<usize, DocumentError> {
    dispatch_due_posts_except(pool, now, &[]).await
}
/// Admit each due captured revision once. Blocked rows require explicit rescheduling.
/// A post that names a file in `renaming` keeps waiting for a later call.
pub async fn dispatch_due_posts_except(
    pool: &Pool,
    now: jiff::Timestamp,
    renaming: &[String],
) -> Result<usize, DocumentError> {
    let deadline = dates::utc_nanos(now);
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    normalize_in(&mut tx).await?;
    #[cfg(feature = "postgres")]
    let sql = "SELECT post_id,version,saved_revision,due_at,requested_by,request_id,state,operation_id FROM post_document_schedules WHERE state='waiting' AND due_at<=$1 ORDER BY due_at,post_id LIMIT 64 FOR UPDATE";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT post_id,version,saved_revision,due_at,requested_by,request_id,state,operation_id FROM post_document_schedules WHERE state='waiting' AND due_at<=$1 ORDER BY due_at,post_id LIMIT 64";
    let due: Vec<ScheduleRow> = sqlx::query_as(sq(sql))
        .bind(deadline)
        .fetch_all(&mut **tx)
        .await?;
    let mut admitted = 0;
    for schedule in due {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM publication_operations WHERE status IN ('queued','building')",
        )
        .fetch_one(&mut **tx)
        .await?;
        if count >= 64 {
            break;
        }
        // `enqueue_scheduled_in` can write before it refuses; a refusal must leave nothing behind.
        let mut savepoint = sqlx::Connection::begin(&mut **tx).await?;
        let result = crate::publications::posts::enqueue_scheduled_in(
            &mut savepoint,
            schedule.requested_by,
            &schedule.post_id,
            &schedule.saved_revision.to_string(),
            &schedule.request_id,
            renaming,
        )
        .await;
        match &result {
            Ok(_) => savepoint.commit().await?,
            Err(_) => savepoint.rollback().await?,
        }
        match result {
            Ok((operation, inserted)) => {
                sqlx::query(sq("UPDATE post_document_schedules SET state='admitted',operation_id=$1 WHERE post_id=$2 AND version=$3 AND state='waiting'")).bind(operation.id).bind(&schedule.post_id).bind(schedule.version).execute(&mut **tx).await?;
                admitted += usize::from(inserted);
            }
            Err(DocumentError::Missing) => {
                sqlx::query(sq("UPDATE post_document_schedules SET state='cancelled' WHERE post_id=$1 AND version=$2 AND state='waiting'")).bind(&schedule.post_id).bind(schedule.version).execute(&mut **tx).await?;
            }
            Err(
                DocumentError::Conflict
                | DocumentError::PublishingInProgress
                | DocumentError::QueueFull
                | DocumentError::FileBeingRenamed,
            ) => {}
            Err(error) if error.is_database_failure() => return Err(error),
            Err(error) => {
                eprintln!(
                    "WARNING: schedule for managed post {} blocked: {}",
                    schedule.post_id,
                    error.cause()
                );
                sqlx::query(sq("UPDATE post_document_schedules SET state='blocked' WHERE post_id=$1 AND version=$2 AND state='waiting'")).bind(&schedule.post_id).bind(schedule.version).execute(&mut **tx).await?;
            }
        }
    }
    tx.commit().await?;
    Ok(admitted)
}
/// Whether a post is due by `now` that [`dispatch_due_posts`] left waiting while
/// publications wait for a build. The build of these makes room for the post.
pub async fn due_posts_wait_for_a_build(
    pool: &Pool,
    now: jiff::Timestamp,
) -> Result<bool, DocumentError> {
    Ok(sqlx::query_scalar(sq(
        "SELECT EXISTS(SELECT 1 FROM post_document_schedules WHERE state='waiting' AND due_at<=$1) AND EXISTS(SELECT 1 FROM publication_operations WHERE status IN ('queued','building'))",
    ))
    .bind(dates::utc_nanos(now))
    .fetch_one(pool)
    .await?)
}
/// Whether the scheduler publishes the file post at `space`, `category`, `slug`
/// when its time has passed, by removing that time. It does so for a blog post
/// and for a post with no stored author, which comes from a file on disk. A
/// post an account wrote outside a blog keeps its time.
pub async fn scheduler_publishes(
    tx: &mut Tx<'_>,
    space: &str,
    category: &str,
    slug: &str,
) -> anyhow::Result<bool> {
    let keeps_time: bool = sqlx::query_scalar(sq(
        "SELECT EXISTS (SELECT 1 FROM posts p JOIN spaces s ON s.slug=p.space \
         WHERE p.space=$1 AND p.category=$2 AND p.slug=$3 \
         AND p.author_id IS NOT NULL AND s.space_type<>'blog')",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .fetch_one(&mut **tx)
    .await?;
    Ok(!keeps_time)
}
/// Every indexed post whose publication time does not publish it, with that
/// time, by the rule listings read from the database use.
pub async fn refused_schedules<'e>(
    executor: impl sqlx::Executor<'e, Database = Db>,
) -> anyhow::Result<RefusedSchedules> {
    let sql = refused_schedules_sql("TRUE");
    Ok(by_address(
        sqlx::query_as(sq(&sql)).fetch_all(executor).await?,
    ))
}
/// [`refused_schedules`] for the posts of one space.
pub async fn refused_schedules_in_space(
    pool: &Pool,
    space: &str,
) -> anyhow::Result<RefusedSchedules> {
    let sql = refused_schedules_sql("p.space=$1");
    Ok(by_address(
        sqlx::query_as(sq(&sql)).bind(space).fetch_all(pool).await?,
    ))
}
/// [`refused_schedules`] for the post at `location`.
pub async fn refused_schedule_at<'e>(
    executor: impl sqlx::Executor<'e, Database = Db>,
    location: &PostLocation,
) -> anyhow::Result<RefusedSchedules> {
    let sql = refused_schedules_sql("p.space=$1 AND p.category=$2 AND p.slug=$3");
    Ok(by_address(
        sqlx::query_as(sq(&sql))
            .bind(&location.space)
            .bind(&location.category)
            .bind(&location.slug)
            .fetch_all(executor)
            .await?,
    ))
}
fn refused_schedules_sql(posts: &str) -> String {
    format!(
        "SELECT p.space,p.category,p.slug,p.publish_at FROM posts p WHERE {posts} AND {}",
        crate::reach::refused_schedule("p")
    )
}
fn by_address(rows: Vec<(String, String, String, String)>) -> RefusedSchedules {
    rows.into_iter()
        .map(|(space, category, slug, publish_at)| {
            let location = PostLocation {
                space,
                category,
                slug,
            };
            (location, publish_at)
        })
        .collect()
}
/// Mark the indexed file post a draft because its publication time is refused.
/// A draft names no account. The caller writes its file as a draft too.
pub async fn block_file_post(
    tx: &mut Tx<'_>,
    space: &str,
    category: &str,
    slug: &str,
) -> anyhow::Result<()> {
    sqlx::query(sq(
        "UPDATE posts SET draft=TRUE,scheduled_by=NULL WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
/// Metadata-only route inventory for the legacy scheduler's pre-read exclusion.
pub async fn managed_locations<'e>(
    executor: impl sqlx::Executor<'e, Database = Db>,
) -> Result<Vec<PostLocation>, DocumentError> {
    let rows:Vec<(String,String,String)>=sqlx::query_as("SELECT space,category,slug FROM post_document_heads UNION SELECT space,category,slug FROM post_document_revisions UNION SELECT space,category,slug FROM post_route_reservations UNION SELECT space,category,slug FROM post_export_routes").fetch_all(executor).await?;
    Ok(rows
        .into_iter()
        .map(|(space, category, slug)| PostLocation {
            space,
            category,
            slug,
        })
        .collect())
}
#[cfg(test)]
mod explicit_save_tests;
#[cfg(test)]
mod legacy_tests;
#[cfg(test)]
mod passed_time_tests;
#[cfg(test)]
mod refused_tests;
#[cfg(test)]
mod tests;
