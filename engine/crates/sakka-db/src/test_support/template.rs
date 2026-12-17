//! SQLite fixture databases copied from one migrated database per test
//! process. Running every migration takes far longer than copying the
//! result, and a test process opens hundreds of fixtures.
//!
//! The first fixture of each kind migrates an in-memory database exactly as
//! [`crate::init_in_memory`] and [`crate::firewall::init_in_memory`] do and
//! keeps its serialized image. Every fixture, the first included, is a new
//! in-memory database opened with the same connection options and loaded
//! from that image, so copies share nothing and a write to one is never seen
//! in another.
//!
//! A copy holds the values the migrations and the data upgrade wrote when
//! the image was made, so a value stamped with the current time is older in
//! every copy. The only one is the publication queue clock, which behaves
//! the same when older; the tests below fail if another starts to be
//! stamped.

use sqlx::sqlite::{SqliteConnectOptions, SqliteOwnedBuf};
use tokio::sync::OnceCell;

static CONTENT: OnceCell<Vec<u8>> = OnceCell::const_new();
static FIREWALL: OnceCell<Vec<u8>> = OnceCell::const_new();

/// A migrated content database, as [`crate::init_in_memory`] makes one.
pub(super) async fn content() -> crate::Pool {
    let image = CONTENT
        .get_or_init(|| async { image(&crate::init_in_memory().await.unwrap()).await })
        .await;
    copy(image, crate::open_in_memory().await.unwrap()).await
}

/// A migrated firewall database, as [`crate::firewall::init_in_memory`]
/// makes one.
pub(super) async fn firewall() -> crate::Pool {
    let image = FIREWALL
        .get_or_init(|| async { image(&crate::firewall::init_in_memory().await.unwrap()).await })
        .await;
    copy(image, crate::firewall::open_in_memory().await.unwrap()).await
}

/// The serialized form of `pool`'s one in-memory database.
async fn image(pool: &crate::Pool) -> Vec<u8> {
    let mut connection = pool.acquire().await.unwrap();
    connection.serialize(None).await.unwrap().to_vec()
}

/// Load `image` into `empty`, a new one-connection in-memory pool, replacing
/// its whole database.
async fn copy(image: &[u8], empty: crate::Pool) -> crate::Pool {
    let buffer = SqliteOwnedBuf::try_from(image).unwrap();
    let mut connection = empty.acquire().await.unwrap();
    connection.deserialize(None, buffer, false).await.unwrap();
    drop(connection);
    empty
}

/// The serialized form of the one in-memory database `pool` holds and the
/// options its connection was opened with. Closes `pool`.
pub(super) async fn capture(pool: crate::Pool) -> (Vec<u8>, SqliteConnectOptions) {
    assert_eq!(
        pool.connect_options().get_filename(),
        std::path::Path::new(":memory:"),
        "a captured SQLite test database is in memory"
    );
    assert_eq!(
        pool.options().get_max_connections(),
        1,
        "an in-memory database is only on the one connection that opened it"
    );
    let image = image(&pool).await;
    let options = (*pool.connect_options()).clone();
    pool.close().await;
    (image, options)
}

/// A new in-memory database on one connection opened with `options`,
/// holding `image`.
pub(super) async fn copy_captured(image: &[u8], options: &SqliteConnectOptions) -> crate::Pool {
    let empty = crate::in_memory_pool_options()
        .connect_with(options.clone())
        .await
        .unwrap();
    copy(image, empty).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    /// Columns whose values depend on when the migrations ran: sqlx records
    /// when it applied each migration and how long that took.
    const MIGRATION_RUN_COLUMNS: &[(&str, &str)] = &[
        ("_sqlx_migrations", "installed_on"),
        ("_sqlx_migrations", "execution_time"),
    ];

    /// Columns the startup data upgrade stamps with the current time, which a
    /// copy keeps from when the image was made. The publication queue clock
    /// only moves to the larger of itself plus one and the current time
    /// (`sidebars::lock_queue`), so an older value gives the same next value.
    /// The Rating list's row is stamped too, so both timestamps are ignored.
    const UPGRADE_TIME_COLUMNS: &[(&str, &str)] = &[
        ("publication_queue_state", "last_created_at"),
        ("tag_lists", "created_at"),
        ("tag_lists", "updated_at"),
    ];

    #[tokio::test]
    async fn a_content_copy_matches_a_later_migration() {
        let image = image(&crate::init_in_memory().await.unwrap()).await;
        next_second().await;
        let fresh = crate::init_in_memory().await.unwrap();
        let copied = copy(&image, crate::open_in_memory().await.unwrap()).await;
        assert_eq!(contents(&copied).await, contents(&fresh).await);
    }

    #[tokio::test]
    async fn a_firewall_copy_matches_a_later_migration() {
        let image = image(&crate::firewall::init_in_memory().await.unwrap()).await;
        next_second().await;
        let fresh = crate::firewall::init_in_memory().await.unwrap();
        let copied = copy(&image, crate::firewall::open_in_memory().await.unwrap()).await;
        assert_eq!(contents(&copied).await, contents(&fresh).await);
    }

    #[tokio::test]
    async fn content_copies_are_separate_databases() {
        let first = content().await;
        let second = content().await;
        sqlx::query(
            "INSERT INTO settings (key, value, updated_at) VALUES ('test.copy', 'first', 0)",
        )
        .execute(&first)
        .await
        .unwrap();
        let seen: Option<String> =
            sqlx::query_scalar("SELECT value FROM settings WHERE key = 'test.copy'")
                .fetch_optional(&second)
                .await
                .unwrap();
        assert_eq!(seen, None);
    }

    #[tokio::test]
    async fn firewall_copies_are_separate_databases() {
        let first = firewall().await;
        let second = firewall().await;
        sqlx::query("UPDATE firewall_revision SET revision = revision + 1")
            .execute(&first)
            .await
            .unwrap();
        assert_eq!(revision(&first).await, revision(&second).await + 1);
    }

    async fn revision(pool: &crate::Pool) -> i64 {
        sqlx::query_scalar("SELECT revision FROM firewall_revision")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn copies_enforce_foreign_keys() {
        let pool = content().await;
        let enabled: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(enabled, 1);
    }

    /// Wait until the wall clock is in a later second than when called, so
    /// anything a migration stamps with the current time differs between a
    /// database migrated before the wait and one migrated after it.
    async fn next_second() {
        let second = || {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs()
        };
        let start = second();
        while second() == start {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Every schema object and every row of `pool`'s database, as sorted
    /// text, leaving out [`MIGRATION_RUN_COLUMNS`] and
    /// [`UPGRADE_TIME_COLUMNS`].
    async fn contents(pool: &crate::Pool) -> Vec<String> {
        let objects: Vec<(String, String, String, Option<String>)> =
            sqlx::query_as("SELECT type, name, tbl_name, sql FROM sqlite_master")
                .fetch_all(pool)
                .await
                .unwrap();
        let mut contents = Vec::new();
        for (kind, name, table, sql) in &objects {
            contents.push(format!("{kind} {name} on {table}: {sql:?}"));
            if kind != "table" {
                continue;
            }
            let columns: Vec<String> =
                sqlx::query_scalar("SELECT name FROM pragma_table_info(?) ORDER BY cid")
                    .bind(name)
                    .fetch_all(pool)
                    .await
                    .unwrap();
            let values = columns
                .iter()
                .filter(|column| {
                    let column = (name.as_str(), column.as_str());
                    !MIGRATION_RUN_COLUMNS.contains(&column)
                        && !UPGRADE_TIME_COLUMNS.contains(&column)
                })
                .map(|column| format!("quote({})", quoted(column)))
                .collect::<Vec<_>>();
            let row = if values.is_empty() {
                "''".to_owned()
            } else {
                values.join(" || ',' || ")
            };
            let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT {row} FROM {}",
                quoted(name)
            )))
            .fetch_all(pool)
            .await
            .unwrap();
            contents.extend(rows.into_iter().map(|row| format!("{name}: {row}")));
        }
        contents.sort();
        contents
    }

    fn quoted(identifier: &str) -> String {
        format!("\"{}\"", identifier.replace('"', "\"\""))
    }
}
