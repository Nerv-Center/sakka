//! The hub's database: a sqlite job queue + api-key store, independent of Sakka.
//! sqlite-first (the hub is a single service), so there is no dialect feature
//! gating — `q()` only ever targets sqlite.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

pub mod jobs;
pub mod keys;

/// The hub's connection pool (sqlite).
pub type Pool = sqlx::SqlitePool;

/// Rewrite canonical `$N` placeholders to sqlite positional `?`. Lets the queue
/// SQL read the same as the in-tree version it was adapted from.
pub fn q(sql: &str) -> String {
    let bytes = sql.as_bytes();
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
            out.push('?');
            i += 1; // skip '$'
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1; // skip digits
            }
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    out
}

/// Like [`q`], but wraps the SQL in sqlx's `AssertSqlSafe` marker so it
/// satisfies the `SqlSafeStr` bound `sqlx::query*` gained in 0.9. `q` only
/// rewrites `$N` placeholders (values are always `.bind()`-ed), so the produced
/// string is a trusted, parameterized query.
#[inline]
pub fn sq(sql: &str) -> sqlx::AssertSqlSafe<String> {
    sqlx::AssertSqlSafe(q(sql))
}

/// The current time in Unix seconds, rounded down.
pub(crate) fn now_seconds() -> i64 {
    unix_seconds(SystemTime::now())
}

/// Unix seconds of `time`, rounded down, so a clock set before 1970 gives a
/// negative count.
fn unix_seconds(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_secs()).unwrap_or(i64::MAX),
        Err(error) => {
            let before = error.duration();
            let whole = i64::try_from(before.as_secs()).unwrap_or(i64::MAX);
            -whole - i64::from(before.subsec_nanos() > 0)
        }
    }
}

/// Open (creating if needed) the hub DB at `db_path` and run migrations.
pub async fn init(db_path: &Path) -> Result<Pool> {
    let options = SqliteConnectOptions::new()
        .filename(db_path)
        .create_if_missing(true)
        .busy_timeout(Duration::from_secs(5))
        .pragma("foreign_keys", "ON");
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .min_connections(1)
        .connect_with(options)
        .await?;
    sqlx::query("PRAGMA journal_mode=WAL")
        .execute(&pool)
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}

/// In-memory hub DB with migrations applied (for tests). `max_connections(1)`
/// keeps every query on the one connection so they share the same `:memory:` db.
pub async fn init_in_memory() -> Result<Pool> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await?;
    sqlx::query("PRAGMA foreign_keys=ON").execute(&pool).await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn now_seconds_matches_system_time() {
        let system = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        assert!((now_seconds() - system).abs() <= 2);
    }

    #[test]
    fn seconds_before_1970_round_down() {
        use std::time::{Duration, UNIX_EPOCH};
        assert_eq!(unix_seconds(UNIX_EPOCH), 0);
        assert_eq!(unix_seconds(UNIX_EPOCH + Duration::from_millis(1500)), 1);
        assert_eq!(unix_seconds(UNIX_EPOCH - Duration::from_millis(500)), -1);
        assert_eq!(unix_seconds(UNIX_EPOCH - Duration::from_secs(2)), -2);
    }

    #[test]
    fn q_rewrites_numbered_placeholders() {
        assert_eq!(q("VALUES ($1, $2, $10)"), "VALUES (?, ?, ?)");
        assert_eq!(q("SELECT COUNT(*) FROM t"), "SELECT COUNT(*) FROM t");
    }

    #[tokio::test]
    async fn init_in_memory_applies_migrations() {
        let pool = init_in_memory().await.unwrap();
        // Both tables exist after migration.
        let jobs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM baitai_jobs")
            .fetch_one(&pool)
            .await
            .unwrap();
        let keys: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM baitai_api_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(jobs, 0);
        assert_eq!(keys, 0);
    }
}
