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

/// Load all blocked IPs as a set (for in-memory cache).
pub async fn blocked_ip_set(pool: &SqlitePool) -> Result<std::collections::HashSet<String>, sqlx::Error> {
    let ips: Vec<(String,)> = sqlx::query_as("SELECT ip FROM honeypot_hits")
        .fetch_all(pool)
        .await?;
    Ok(ips.into_iter().map(|(ip,)| ip).collect())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn blocked_ip_set_returns_all_ips() {
        let pool = crate::init_in_memory().await.unwrap();
        record_hit(&pool, "1.2.3.4", "bot").await.unwrap();
        record_hit(&pool, "5.6.7.8", "scraper").await.unwrap();
        record_hit(&pool, "1.2.3.4", "bot").await.unwrap(); // duplicate

        let set = blocked_ip_set(&pool).await.unwrap();
        assert_eq!(set.len(), 2);
        assert!(set.contains("1.2.3.4"));
        assert!(set.contains("5.6.7.8"));
    }

    #[tokio::test]
    async fn blocked_ip_set_empty_when_no_hits() {
        let pool = crate::init_in_memory().await.unwrap();
        let set = blocked_ip_set(&pool).await.unwrap();
        assert!(set.is_empty());
    }

    /// Regression: previously honeypot was checked via DB query per request.
    /// Now we load the full set into memory and check HashSet::contains().
    /// This test proves the HashSet lookup matches the DB is_blocked() result.
    #[tokio::test]
    async fn blocked_ip_set_matches_is_blocked() {
        let pool = crate::init_in_memory().await.unwrap();
        record_hit(&pool, "10.0.0.1", "bot").await.unwrap();

        let set = blocked_ip_set(&pool).await.unwrap();

        // In-memory set should agree with DB lookup
        assert_eq!(set.contains("10.0.0.1"), is_blocked(&pool, "10.0.0.1").await);
        assert_eq!(set.contains("10.0.0.2"), is_blocked(&pool, "10.0.0.2").await);
    }
}

#[derive(Debug, sqlx::FromRow, serde::Serialize)]
pub struct HoneypotEntry {
    pub ip: String,
    pub user_agent: String,
    pub hits: i32,
    pub first_seen: i64,
    pub last_seen: i64,
}
