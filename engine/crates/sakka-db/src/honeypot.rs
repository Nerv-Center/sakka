use sqlx::SqlitePool;

/// Record a honeypot hit for the given IP. Upserts: first hit inserts,
/// subsequent hits increment the counter and update last_seen.
pub async fn record_hit(pool: &SqlitePool, ip: &str, ua: &str) -> Result<(), sqlx::Error> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(
        "INSERT INTO honeypot_hits (ip, user_agent, hits, first_seen, last_seen)
         VALUES (?, ?, 1, ?, ?)
         ON CONFLICT(ip) DO UPDATE SET
            hits = hits + 1,
            user_agent = excluded.user_agent,
            last_seen = excluded.last_seen",
    )
    .bind(ip)
    .bind(ua)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// Check if an IP has been caught by the honeypot.
pub async fn is_blocked(pool: &SqlitePool, ip: &str) -> bool {
    sqlx::query_scalar::<_, i32>("SELECT 1 FROM honeypot_hits WHERE ip = ?")
        .bind(ip)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .is_some()
}

/// List all blocked IPs (for admin UI / debugging).
pub async fn list_blocked(pool: &SqlitePool) -> Result<Vec<HoneypotEntry>, sqlx::Error> {
    sqlx::query_as::<_, HoneypotEntry>(
        "SELECT ip, user_agent, hits, first_seen, last_seen
         FROM honeypot_hits ORDER BY last_seen DESC",
    )
    .fetch_all(pool)
    .await
}

/// Remove an IP from the blocklist (admin action).
pub async fn unblock(pool: &SqlitePool, ip: &str) -> Result<bool, sqlx::Error> {
    let res = sqlx::query("DELETE FROM honeypot_hits WHERE ip = ?")
        .bind(ip)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}

#[derive(Debug, sqlx::FromRow, serde::Serialize)]
pub struct HoneypotEntry {
    pub ip: String,
    pub user_agent: String,
    pub hits: i32,
    pub first_seen: i64,
    pub last_seen: i64,
}
