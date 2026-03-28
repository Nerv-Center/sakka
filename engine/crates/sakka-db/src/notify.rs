//! Database change notification.
//!
//! PostgreSQL: uses LISTEN/NOTIFY for instant cache invalidation.
//! SQLite: no-op notify (callers use polling instead).

/// Well-known notification channels.
pub mod channels {
    pub const SETTINGS: &str = "settings_changed";
    pub const FIREWALL: &str = "firewall_changed";
    pub const HONEYPOT: &str = "honeypot_changed";
}

/// Subscribe to database change notifications.
///
/// On PostgreSQL, this creates a `PgListener` that receives NOTIFY events.
/// On SQLite, this function is not available — callers should use polling.
#[cfg(feature = "postgres")]
pub async fn subscribe(
    pool: &super::Pool,
    channel_list: &[&str],
) -> Result<sqlx::postgres::PgListener, sqlx::Error> {
    let mut listener = sqlx::postgres::PgListener::connect_with(pool).await?;
    for ch in channel_list {
        listener.listen(ch).await?;
    }
    Ok(listener)
}

/// Emit a NOTIFY on the given channel with an optional payload.
/// On SQLite, this is a no-op.
#[cfg(feature = "postgres")]
pub async fn emit(pool: &super::Pool, channel: &str, payload: &str) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(channel)
        .bind(payload)
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(feature = "sqlite")]
pub async fn emit(
    _pool: &super::Pool,
    _channel: &str,
    _payload: &str,
) -> Result<(), sqlx::Error> {
    Ok(())
}
