//! Account-bound temporary access and durable investigation events. These
//! records never grant ordinary space roles, post shares or bearer capabilities.

mod model;
mod read_state;
mod store;
pub use model::*;
pub use read_state::*;
pub use store::*;

/// Minimum retention after access ends, independent of the general audit log.
pub const RETENTION_SECONDS: i64 = 365 * 24 * 60 * 60;

/// Durable revision at an exact content address, including deleted addresses.
pub async fn revision(pool: &crate::Pool, key: &str) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(crate::sq(
        "SELECT revision FROM investigation_versions WHERE key=$1",
    ))
    .bind(key)
    .fetch_optional(pool)
    .await?
    .unwrap_or(0))
}

/// Read a revision within the caller's serialized content transaction.
pub async fn revision_in(
    conn: &mut crate::content_references::Connection,
    key: &str,
) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(crate::sq(
        "SELECT revision FROM investigation_versions WHERE key=$1",
    ))
    .bind(key)
    .fetch_optional(conn)
    .await?
    .unwrap_or(0))
}

#[cfg(test)]
mod tests;
