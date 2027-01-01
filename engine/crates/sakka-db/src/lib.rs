//! The content database on the backend the `sqlite` or `postgres` feature
//! selects. Without either feature the crate is empty: sakka builds it that
//! way as a dev-dependency when its `serve` feature is off, and that build
//! opens no database.
#![cfg(any(feature = "sqlite", feature = "postgres"))]

use std::path::Path;

use anyhow::Result;

#[cfg(feature = "sqlite")]
use {
    sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions},
    std::time::Duration,
};

pub mod dialect;
pub mod existing;
pub use dialect::{WriteTransaction, begin_write, q, sq};

pub mod encoding_presets;

/// True when `e` is (or wraps) a database unique-constraint violation. Lets a
/// caller map a write race — e.g. two registrations inserting the same username
/// between a uniqueness check and the INSERT — to a clean 409 instead of a 500.
pub fn is_unique_violation(e: &anyhow::Error) -> bool {
    use sqlx::error::DatabaseError;
    e.chain().any(|src| {
        src.downcast_ref::<sqlx::Error>()
            .and_then(|se| se.as_database_error())
            .is_some_and(|db: &dyn DatabaseError| db.is_unique_violation())
    })
}

/// True when `e` is (or wraps) PostgreSQL's refusal of a text or JSON value that
/// holds a NUL character, which neither type can store. SQLite stores both.
pub fn is_unstorable_text(e: &anyhow::Error) -> bool {
    const CHARACTER_NOT_IN_REPERTOIRE: &str = "22021";
    const UNTRANSLATABLE_CHARACTER: &str = "22P05";
    e.chain().any(|source| {
        source
            .downcast_ref::<sqlx::Error>()
            .and_then(|error| error.as_database_error()?.code())
            .is_some_and(|code| {
                [CHARACTER_NOT_IN_REPERTOIRE, UNTRANSLATABLE_CHARACTER].contains(&&*code)
            })
    })
}

/// A storage failure may expose only a known authoring conflict to a caller.
pub enum StorageFailure<'a> {
    Conflict(&'a str),
    Internal,
}

pub fn classify_storage_failure(error: &anyhow::Error) -> Option<StorageFailure<'_>> {
    error
        .downcast_ref::<sqlx::Error>()
        .map(|storage| match storage {
            sqlx::Error::Database(detail) if detail.is_unique_violation() => {
                StorageFailure::Conflict("This URL is already in use")
            }
            sqlx::Error::Protocol(message)
                if matches!(
                    message.as_str(),
                    "Published or pending links still use this destination"
                        | "Retarget published links before moving this destination to another space"
                ) =>
            {
                StorageFailure::Conflict(message)
            }
            _ => StorageFailure::Internal,
        })
}

pub mod addon_placements;
pub mod admission;
pub mod api_tokens;
pub mod audit;
pub mod auth_quota;
pub mod authorized;
pub mod baitai_api_keys;
pub mod baitai_jobs;
pub mod build_revision;
pub mod categories;
pub mod category_deletions;
pub mod content_authority;
pub mod content_dependencies;
pub mod content_references;
pub mod database_files;
pub mod destinations;
pub mod filesystem_mutations;
pub mod firewall;
pub mod git_remotes;
pub mod grant_authority;
pub mod health;
pub mod home_portal;
pub mod honeypot;
#[cfg(test)]
#[cfg(feature = "sqlite")]
mod in_memory_tests;
pub mod investigations;
pub mod invitations;
pub mod logs;
pub mod mac;
pub mod media;
pub mod media_cap_revocations;
pub mod media_remixes;
pub mod notify;
pub mod oidc;
pub mod operators;
pub mod page_drafts;
pub mod pages;
pub mod passkeys;
pub mod permissions;
pub mod post_access;
pub mod post_contributors;
pub mod post_documents;
pub mod post_exports;
pub mod post_schedules;
pub mod post_share_links;
pub mod post_shares;
#[cfg(test)]
#[cfg(feature = "postgres")]
mod postgres_tests;
pub mod posts;
pub mod publications;
pub mod reach;
#[cfg(test)]
mod restart_tests;
pub mod sessions;
pub mod settings;
pub mod sidebars;
pub mod space_exports;
pub mod space_navigation;
pub mod space_pages;
pub mod space_portals;
pub mod spaces;
pub mod table_sources;
pub mod tag_lists;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
pub mod theme_assignments;
pub mod theme_configs;
pub mod totp;
pub mod user_preferences;
pub mod users;

/// Database connection pool — compile-time selected.
#[cfg(feature = "sqlite")]
pub type Pool = sqlx::SqlitePool;
#[cfg(feature = "postgres")]
pub type Pool = sqlx::PgPool;

/// Database backend marker — compile-time selected.  Used as the
/// `Database` bound on executor-generic helpers so they accept either a
/// `&Pool` or a `&mut Transaction` (lets callers batch writes atomically).
#[cfg(feature = "sqlite")]
pub type Db = sqlx::Sqlite;
#[cfg(feature = "postgres")]
pub type Db = sqlx::Postgres;

/// Transaction on the selected database backend, shared with API write guards.
pub type Transaction<'a> = sqlx::Transaction<'a, Db>;

/// Open a savepoint inside `tx`. Committing it keeps its writes in `tx`;
/// rolling it back or dropping it undoes only those writes.
pub async fn savepoint<'t>(tx: &'t mut Transaction<'_>) -> Result<Transaction<'t>, sqlx::Error> {
    use sqlx::Acquire;
    tx.begin().await
}

/// Database row type — compile-time selected.
#[cfg(feature = "sqlite")]
pub type Row = sqlx::sqlite::SqliteRow;
#[cfg(feature = "postgres")]
pub type Row = sqlx::postgres::PgRow;

/// Initialise the main content database.
pub async fn init(project_dir: &Path) -> Result<Pool> {
    Ok(init_with_upgrade_report(project_dir).await?.0)
}

/// Open the content database as [`init`] does, and return what the post document upgrade skipped.
pub async fn init_with_upgrade_report(
    project_dir: &Path,
) -> Result<(Pool, post_documents::UpgradeReport)> {
    #[cfg(feature = "sqlite")]
    {
        use anyhow::Context;
        let db_path = database_files::create(project_dir, database_files::CONTENT)?;
        let options = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true)
            // Retry for up to 5 s when another writer holds the lock.
            // Without this, concurrent API requests (e.g. during E2E tests with
            // multiple parallel workers) silently fail with SQLITE_BUSY.
            .busy_timeout(Duration::from_secs(5))
            // Enforce foreign key constraints. SQLx 0.8 may enable this by
            // default, but being explicit guarantees correctness regardless of
            // library version.
            .pragma("foreign_keys", "ON");

        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .min_connections(1)
            .connect_with(options)
            .await
            .with_context(|| format!("Failed to open {}", db_path.display()))?;

        sqlx::query("PRAGMA journal_mode=WAL")
            .execute(&pool)
            .await?;

        sqlx::migrate!("./migrations-sqlite").run(&pool).await?;
        let report = upgrade_data(&pool).await?;

        Ok((pool, report))
    }
    #[cfg(feature = "postgres")]
    {
        use sqlx::postgres::PgPoolOptions;
        let _ = project_dir;

        let url = std::env::var("DATABASE_URL")
            .map_err(|_| anyhow::anyhow!("DATABASE_URL must be set for PostgreSQL"))?;

        let max_conn: u32 = std::env::var("DATABASE_MAX_CONNECTIONS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(32);

        let pool = PgPoolOptions::new()
            .max_connections(max_conn)
            .min_connections(2)
            .acquire_timeout(std::time::Duration::from_secs(3))
            .idle_timeout(std::time::Duration::from_secs(600))
            .connect(&url)
            .await?;

        sqlx::migrate!("./migrations-pg").run(&pool).await?;
        let report = upgrade_data(&pool).await?;

        Ok((pool, report))
    }
}

/// Bring stored rows up to date after the schema migrations. Every database
/// open runs these steps, and each one leaves already-upgraded rows alone.
pub(crate) async fn upgrade_data(pool: &Pool) -> Result<post_documents::UpgradeReport> {
    content_references::backfill(pool).await?;
    posts::backfill_date_order(pool).await?;
    posts::backfill_portable_keys(pool).await?;
    let report = post_documents::upgrade_documents(pool).await?;
    post_schedules::normalize_legacy_due_times(pool).await?;
    tag_lists::rating::ensure(pool).await?;
    Ok(report)
}

/// Bytes the content database occupies on disk: the SQLite file plus its
/// write-ahead log and shared-memory index, which hold recent writes until a
/// checkpoint. `None` when a size cannot be read, which includes every
/// PostgreSQL deployment: its files live on the database server.
pub fn disk_bytes(project_dir: &Path) -> Option<u64> {
    #[cfg(feature = "sqlite")]
    {
        let database = project_dir.join(database_files::CONTENT);
        let mut total = std::fs::metadata(&database).ok()?.len();
        for suffix in ["-wal", "-shm"] {
            let mut companion = database.clone().into_os_string();
            companion.push(suffix);
            match std::fs::metadata(&companion) {
                Ok(meta) => total += meta.len(),
                // SQLite deletes both once the last connection closes.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return None,
            }
        }
        Some(total)
    }
    #[cfg(feature = "postgres")]
    {
        let _ = project_dir;
        None
    }
}

/// In-memory pool for unit tests (migrations still applied).
/// Public so external test crates can use it.
#[cfg(feature = "sqlite")]
pub async fn init_in_memory() -> Result<Pool> {
    let pool = open_in_memory().await?;
    sqlx::migrate!("./migrations-sqlite").run(&pool).await?;
    upgrade_data(&pool).await?;

    Ok(pool)
}

/// An empty in-memory database on one connection, opened as
/// [`init_in_memory`] opens it. An in-memory database lives only on the
/// connection that opened it.
#[cfg(feature = "sqlite")]
pub(crate) async fn open_in_memory() -> Result<Pool> {
    let options = SqliteConnectOptions::new().pragma("foreign_keys", "ON");
    Ok(in_memory_pool_options().connect_with(options).await?)
}

/// Options for a pool over an in-memory database. The database lives only
/// on the connection that opened it, so the pool holds that one connection
/// and never closes it on its own: no ping before each acquire (a request
/// dropped during the ping closes the connection), no idle timeout and no
/// lifetime limit. A connection the pool opened in its place would hold a
/// new, empty database.
#[cfg(feature = "sqlite")]
pub fn in_memory_pool_options() -> SqlitePoolOptions {
    SqlitePoolOptions::new()
        .max_connections(1)
        .test_before_acquire(false)
        .idle_timeout(None)
        .max_lifetime(None)
}

/// With memory statistics on, every SQLite allocation in the process takes
/// one lock. Eight test threads creating databases spent more time waiting
/// on it than working; the server's connections share it too.
#[cfg(all(test, feature = "sqlite"))]
mod sqlite_build_tests {
    use sqlx::Connection;

    #[tokio::test]
    async fn sqlite_is_built_without_memory_statistics() {
        let mut connection = sqlx::SqliteConnection::connect("sqlite::memory:")
            .await
            .unwrap();
        let options: Vec<String> =
            sqlx::query_scalar("SELECT compile_options FROM pragma_compile_options")
                .fetch_all(&mut connection)
                .await
                .unwrap();
        assert!(
            options.iter().any(|option| option == "DEFAULT_MEMSTATUS=0"),
            "SQLite was built without LIBSQLITE3_FLAGS from .cargo/config.toml: {options:?}"
        );
    }
}

#[cfg(all(test, feature = "sqlite"))]
mod disk_bytes_tests {
    use super::*;

    #[test]
    fn counts_the_database_with_its_write_ahead_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("sakka.sqlite"), [0u8; 4096]).unwrap();
        assert_eq!(disk_bytes(dir.path()), Some(4096));

        std::fs::write(dir.path().join("sakka.sqlite-wal"), [0u8; 1000]).unwrap();
        std::fs::write(dir.path().join("sakka.sqlite-shm"), [0u8; 32]).unwrap();
        assert_eq!(disk_bytes(dir.path()), Some(5128));
    }

    #[test]
    fn a_missing_database_is_not_measured() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("sakka.sqlite-wal"), [0u8; 1000]).unwrap();
        assert_eq!(disk_bytes(dir.path()), None);
    }
}
