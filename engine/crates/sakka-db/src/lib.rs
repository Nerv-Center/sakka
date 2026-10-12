use std::path::Path;

use anyhow::Result;

#[cfg(feature = "sqlite")]
use {std::time::Duration, sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions}};

pub mod dialect;
pub use dialect::{q, sq};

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

pub mod api_tokens;
pub mod audit;
pub mod categories;
pub mod baitai_api_keys;
pub mod baitai_jobs;
pub mod addon_placements;
pub mod theme_assignments;
pub mod theme_configs;
pub mod git_remotes;
pub mod firewall;
pub mod honeypot;
pub mod invitations;
pub mod mac;
pub mod media;
pub mod media_remixes;
pub mod notify;
pub mod oidc;
pub mod pages;
pub mod page_drafts;
pub mod passkeys;
pub mod permissions;
pub mod post_access;
pub mod post_contributors;
pub mod post_shares;
pub mod posts;
pub mod sessions;
pub mod settings;
pub mod spaces;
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

/// Database row type — compile-time selected.
#[cfg(feature = "sqlite")]
pub type Row = sqlx::sqlite::SqliteRow;
#[cfg(feature = "postgres")]
pub type Row = sqlx::postgres::PgRow;

/// Initialise the main content database.
pub async fn init(project_dir: &Path) -> Result<Pool> {
    #[cfg(feature = "sqlite")]
    {
        let db_path = project_dir.join("sakka.sqlite");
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
            .await?;

        sqlx::query("PRAGMA journal_mode=WAL")
            .execute(&pool)
            .await?;

        sqlx::migrate!("./migrations-sqlite").run(&pool).await?;

        Ok(pool)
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

        Ok(pool)
    }
}

/// In-memory pool for unit tests (migrations still applied).
/// Public so external test crates can use it.
#[cfg(feature = "sqlite")]
pub async fn init_in_memory() -> Result<Pool> {
    let options = SqliteConnectOptions::new()
        .pragma("foreign_keys", "ON");

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;

    sqlx::migrate!("./migrations-sqlite").run(&pool).await?;

    Ok(pool)
}
