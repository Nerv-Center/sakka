use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;

pub mod dialect;
pub use dialect::q;

pub mod api_tokens;
pub mod audit;
pub mod categories;
pub mod firewall;
pub mod honeypot;
pub mod invitations;
pub mod mac;
pub mod media;
pub mod oidc;
pub mod passkeys;
pub mod permissions;
pub mod post_access;
pub mod posts;
pub mod sessions;
pub mod settings;
pub mod spaces;
pub mod totp;
pub mod user_preferences;
pub mod users;

pub async fn init(project_dir: &Path) -> Result<SqlitePool> {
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

    sqlx::migrate!("./migrations").run(&pool).await?;

    Ok(pool)
}

/// In-memory pool for unit tests (migrations still applied).
/// Public so external test crates can use it.
pub async fn init_in_memory() -> Result<SqlitePool> {
    let options = SqliteConnectOptions::new()
        .pragma("foreign_keys", "ON");

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;

    sqlx::migrate!("./migrations").run(&pool).await?;

    Ok(pool)
}
