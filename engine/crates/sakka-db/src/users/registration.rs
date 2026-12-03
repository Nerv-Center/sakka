//! The admission policy lock: the seeded `registration_open` settings row.
//!
//! Admissions and policy or firewall writers order themselves on this row.

use anyhow::Result;

/// Lock and read the seeded registration setting. Invitation redemption uses
/// the row as a shared policy lock even when open registration is disabled.
pub(crate) async fn registration_policy_row_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
) -> Result<Option<String>> {
    #[cfg(feature = "sqlite")]
    let policy_sql = "SELECT value FROM settings WHERE key='registration_open'";
    #[cfg(feature = "postgres")]
    let policy_sql = "SELECT value FROM settings WHERE key='registration_open' FOR UPDATE";
    sqlx::query_scalar(policy_sql)
        .fetch_optional(&mut **tx)
        .await
        .map_err(Into::into)
}

/// Take the admission policy lock shared and read the registration setting.
/// Admissions use this row as their policy lock: on PostgreSQL they hold it
/// shared, so sign-ins do not wait for each other, while policy and firewall
/// writers take it exclusively. On SQLite the immediate write transaction
/// already orders every writer.
pub(crate) async fn admission_policy_shared_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
) -> Result<Option<String>> {
    #[cfg(feature = "sqlite")]
    let policy_sql = "SELECT value FROM settings WHERE key='registration_open'";
    #[cfg(feature = "postgres")]
    let policy_sql = "SELECT value FROM settings WHERE key='registration_open' FOR SHARE";
    sqlx::query_scalar(policy_sql)
        .fetch_optional(&mut **tx)
        .await
        .map_err(Into::into)
}
