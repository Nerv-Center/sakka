//! Which passed publication times stay in force whatever their author may do
//! now.
//!
//! One settings row, [`SETTLED`], records it: the Unix second up to which
//! publication times are settled, then one `space/category/slug` line for each
//! post whose time had passed by then but did not publish it, because its
//! author was refused. Every line ends with a line break. The SQL that reads
//! the row is `reach::settled_through`.
//!
//! No post is changed when its time publishes it, so its date and its place in
//! lists stay as they were, and no file has to be written. The row changes in
//! one transaction. This module reads and writes no files.

use crate::post_documents::PostLocation;
use crate::post_schedules::Tx;
use crate::{Db, Pool, content_references, sq};
use std::collections::BTreeSet;

/// The settings key of the record. It describes this database's posts, so
/// settings exports leave it out.
pub const SETTLED: &str = "post_schedules.settled";

/// What [`settle_due_posts`] took off the site.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SettledPosts {
    /// Managed posts made drafts.
    pub withdrawn: usize,
    /// Posts newly recorded as refused that are not drafts yet.
    pub held: usize,
}

struct Record {
    through: i64,
    held: BTreeSet<String>,
}

impl Record {
    fn parse(value: &str) -> anyhow::Result<Self> {
        let mut lines = value.lines();
        Ok(Self {
            through: lines.next().unwrap_or_default().parse()?,
            held: lines.map(str::to_owned).collect(),
        })
    }

    fn text(&self) -> String {
        let mut text = format!("{}\n", self.through);
        for address in &self.held {
            text.push_str(address);
            text.push('\n');
        }
        text
    }
}

async fn record_in(tx: &mut Tx<'_>) -> anyhow::Result<Option<Record>> {
    let value: Option<String> = sqlx::query_scalar(sq("SELECT value FROM settings WHERE key=$1"))
        .bind(SETTLED)
        .fetch_optional(&mut **tx)
        .await?;
    value.as_deref().map(Record::parse).transpose()
}

/// Every post whose passed publication time does not publish it, and whether
/// the document store manages it.
async fn refused_due<'e>(
    executor: impl sqlx::Executor<'e, Database = Db>,
    now: i64,
) -> anyhow::Result<Vec<(PostLocation, bool)>> {
    let sql = format!(
        "SELECT p.space,p.category,p.slug,{} FROM posts p WHERE p.draft=FALSE AND {} AND {}",
        crate::reach::managed("p"),
        crate::reach::due_by("p.publish_at", now),
        crate::reach::refused_schedule("p"),
    );
    let rows: Vec<(String, String, String, bool)> =
        sqlx::query_as(sq(&sql)).fetch_all(executor).await?;
    Ok(rows
        .into_iter()
        .map(|(space, category, slug, managed)| {
            let location = PostLocation {
                space,
                category,
                slug,
            };
            (location, managed)
        })
        .collect())
}

/// The managed posts [`settle_due_posts`] would make drafts, for the caller to
/// check their files.
pub async fn refused_managed_posts(
    pool: &Pool,
    now: jiff::Timestamp,
) -> anyhow::Result<Vec<PostLocation>> {
    Ok(refused_due(pool, now.as_second())
        .await?
        .into_iter()
        .filter_map(|(location, managed)| managed.then_some(location))
        .collect())
}

async fn write_in(tx: &mut Tx<'_>, record: &Record) -> anyhow::Result<()> {
    sqlx::query(sq(
        "INSERT INTO settings (key,value,updated_at) VALUES ($1,$2,$3) \
         ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at",
    ))
    .bind(SETTLED)
    .bind(record.text())
    .bind(sakka_content::dates::now_seconds())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn address(location: &PostLocation) -> String {
    format!("{}/{}/{}", location.space, location.category, location.slug)
}

/// Write the first record, unless there is one. Until then every passed time
/// of a managed post, and of a file post outside a blog, stays in force, and
/// this keeps it so. Returns whether it wrote the record.
pub async fn settle_first_start(pool: &Pool, now: jiff::Timestamp) -> anyhow::Result<bool> {
    let through = now.as_second();
    let mut tx = content_references::begin_write(pool).await?;
    if record_in(&mut tx).await?.is_some() {
        tx.rollback().await?;
        return Ok(false);
    }
    let refused = refused_due(&mut *tx, through).await?;
    let held = refused.iter().map(|(post, _)| address(post)).collect();
    write_in(&mut tx, &Record { through, held }).await?;
    tx.commit().await?;
    Ok(true)
}

/// Settle every publication time passed by `now`. The time of an author who
/// may publish stays in force from here on. A refused author's managed post
/// becomes a draft when `writable` names it; any other refused post is
/// recorded, and stays off the site until it is a draft or its author may
/// publish again.
pub async fn settle_due_posts(
    pool: &Pool,
    now: jiff::Timestamp,
    writable: &[PostLocation],
) -> anyhow::Result<SettledPosts> {
    let now = now.as_second();
    let mut tx = content_references::begin_write(pool).await?;
    let old = record_in(&mut tx).await?;
    // A clock that was set back takes no settled time back.
    let through = old.as_ref().map_or(now, |old| old.through.max(now));
    let mut settled = SettledPosts::default();
    let mut held = BTreeSet::new();
    let refused = refused_due(&mut *tx, through).await?;
    for (post, managed) in refused {
        if managed && writable.contains(&post) && withdraw(&mut tx, &post, now).await? {
            settled.withdrawn += 1;
        } else {
            held.insert(address(&post));
        }
    }
    settled.held = held
        .iter()
        .filter(|post| old.as_ref().is_none_or(|old| !old.held.contains(*post)))
        .count();
    if old.as_ref().is_none_or(|old| old.held != held) || newly_due_in(&mut tx, through).await? {
        write_in(&mut tx, &Record { through, held }).await?;
    }
    tx.commit().await?;
    Ok(settled)
}

/// Whether a publication time that publishes its post passed since the record.
async fn newly_due_in(tx: &mut Tx<'_>, through: i64) -> anyhow::Result<bool> {
    let sql = format!(
        "SELECT CAST(1 AS BIGINT) FROM posts p WHERE p.draft=FALSE \
         AND p.publish_at IS NOT NULL AND p.publish_at <> '' AND {} AND NOT {} AND NOT {} LIMIT 1",
        crate::reach::due_by("p.publish_at", through),
        crate::reach::settled("p"),
        crate::reach::refused_schedule("p"),
    );
    let row: Option<i64> = sqlx::query_scalar(sq(&sql))
        .fetch_optional(&mut **tx)
        .await?;
    Ok(row.is_some())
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
                "WARNING: scheduled post {} was not made a draft: {}",
                address(post),
                error.cause()
            );
            Ok(false)
        }
    }
}
