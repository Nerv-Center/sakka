use super::Pool;

/// Record a honeypot hit for the given IP. Upserts: first hit inserts,
/// subsequent hits increment the counter and update last_seen.
pub async fn record_hit(pool: &Pool, ip: &str, ua: &str) -> Result<(), sqlx::Error> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(
        crate::sq("INSERT INTO honeypot_hits (ip, user_agent, hits, first_seen, last_seen)
         VALUES ($1, $2, 1, $3, $4)
         ON CONFLICT(ip) DO UPDATE SET
            hits = hits + 1,
            user_agent = excluded.user_agent,
            last_seen = excluded.last_seen"),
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
pub async fn is_blocked(pool: &Pool, ip: &str) -> bool {
    sqlx::query_scalar::<_, i32>(crate::sq("SELECT 1 FROM honeypot_hits WHERE ip = $1"))
        .bind(ip)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .is_some()
}

/// Load all blocked IPs as a set (for in-memory cache).
pub async fn blocked_ip_set(pool: &Pool) -> Result<std::collections::HashSet<String>, sqlx::Error> {
    let ips: Vec<(String,)> = sqlx::query_as(crate::sq("SELECT ip FROM honeypot_hits"))
        .fetch_all(pool)
        .await?;
    Ok(ips.into_iter().map(|(ip,)| ip).collect())
}

/// List all blocked IPs (for admin UI / debugging).
pub async fn list_blocked(pool: &Pool) -> Result<Vec<HoneypotEntry>, sqlx::Error> {
    sqlx::query_as::<_, HoneypotEntry>(
        crate::sq("SELECT ip, user_agent, hits, first_seen, last_seen
         FROM honeypot_hits ORDER BY last_seen DESC"),
    )
    .fetch_all(pool)
    .await
}

/// Paginated blocked IPs list.
pub async fn list_blocked_paginated(pool: &Pool, limit: i64, offset: i64) -> Result<Vec<HoneypotEntry>, sqlx::Error> {
    sqlx::query_as::<_, HoneypotEntry>(
        crate::sq("SELECT ip, user_agent, hits, first_seen, last_seen
         FROM honeypot_hits ORDER BY last_seen DESC LIMIT $1 OFFSET $2"),
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await
}

/// Total number of honeypot entries (for pagination metadata).
pub async fn count(pool: &Pool) -> Result<i64, sqlx::Error> {
    let c = sqlx::query_scalar::<_, i64>(crate::sq("SELECT COUNT(*) FROM honeypot_hits"))
        .fetch_one(pool)
        .await?;
    Ok(c)
}

/// Remove an IP from the blocklist (admin action).
pub async fn unblock(pool: &Pool, ip: &str) -> Result<bool, sqlx::Error> {
    let res = sqlx::query(crate::sq("DELETE FROM honeypot_hits WHERE ip = $1"))
        .bind(ip)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}

/// Delete honeypot entries older than `retention_days` days.
/// Returns the number of rows deleted.
pub async fn delete_older_than(pool: &Pool, retention_days: i64) -> Result<u64, sqlx::Error> {
    let cutoff = chrono::Utc::now().timestamp() - retention_days * 86_400;
    let res = sqlx::query(crate::sq("DELETE FROM honeypot_hits WHERE last_seen < $1"))
        .bind(cutoff)
        .execute(pool)
        .await?;
    Ok(res.rows_affected())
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

    // ── Scalability regression tests ────────────────────────────────────

    /// Scalability regression: honeypot_hits table grows unbounded because
    /// there is no retention cleanup function.
    ///
    /// This test accumulates 100 entries and proves they ALL persist — no
    /// automatic eviction, no TTL, no size cap. On a long-running server,
    /// this table grows indefinitely, increasing `blocked_ip_set()` load
    /// time and memory usage.
    ///
    /// After fix: a `delete_older_than(pool, days)` function will be
    /// added and called in the periodic cleanup loop.
    #[tokio::test]
    async fn scalability_honeypot_grows_unbounded() {
        let pool = crate::init_in_memory().await.unwrap();

        // Accumulate 100 unique IPs
        for i in 0..100u32 {
            let ip = format!("10.{}.{}.{}", i / 256 / 256 % 256, i / 256 % 256, i % 256);
            record_hit(&pool, &ip, "bot").await.unwrap();
        }

        let set = blocked_ip_set(&pool).await.unwrap();
        assert_eq!(set.len(), 100, "all 100 entries persist — no eviction");

        // unblock() exists for manual admin removal, but there is no
        // retention-based cleanup function (e.g. delete_older_than).
        // This means the only way to shrink the table is one-by-one
        // manual admin action.
        let list = list_blocked(&pool).await.unwrap();
        assert_eq!(list.len(), 100, "list_blocked returns all 100 — no LIMIT, no retention");
    }

    /// Scalability regression: list_blocked() has no pagination — it
    /// returns ALL rows in one query. With 10k+ honeypot entries, this
    /// becomes a memory and latency problem for the admin UI.
    #[tokio::test]
    async fn scalability_list_blocked_no_pagination() {
        let pool = crate::init_in_memory().await.unwrap();

        for i in 0..50u32 {
            let ip = format!("192.168.{}.{}", i / 256, i % 256);
            record_hit(&pool, &ip, "scraper").await.unwrap();
        }

        // list_blocked returns everything — no limit/offset parameters
        let all = list_blocked(&pool).await.unwrap();
        assert_eq!(all.len(), 50, "all 50 returned — no pagination support");
    }

    // ── Retention cleanup tests ─────────────────────────────────────────

    #[tokio::test]
    async fn delete_older_than_removes_stale_entries() {
        let pool = crate::init_in_memory().await.unwrap();

        // Insert two entries
        record_hit(&pool, "1.1.1.1", "old-bot").await.unwrap();
        record_hit(&pool, "2.2.2.2", "new-bot").await.unwrap();

        // Backdate the first entry to 60 days ago
        let old_ts = chrono::Utc::now().timestamp() - 60 * 86_400;
        sqlx::query(crate::sq("UPDATE honeypot_hits SET last_seen = $1 WHERE ip = $2"))
            .bind(old_ts)
            .bind("1.1.1.1")
            .execute(&pool)
            .await
            .unwrap();

        // Delete entries older than 30 days
        let deleted = delete_older_than(&pool, 30).await.unwrap();
        assert_eq!(deleted, 1);

        // Only the recent entry remains
        let set = blocked_ip_set(&pool).await.unwrap();
        assert_eq!(set.len(), 1);
        assert!(set.contains("2.2.2.2"));
        assert!(!set.contains("1.1.1.1"));
    }

    #[tokio::test]
    async fn delete_older_than_noop_when_all_recent() {
        let pool = crate::init_in_memory().await.unwrap();

        record_hit(&pool, "3.3.3.3", "bot").await.unwrap();

        let deleted = delete_older_than(&pool, 30).await.unwrap();
        assert_eq!(deleted, 0);
        assert!(is_blocked(&pool, "3.3.3.3").await);
    }
}

#[derive(Debug, sqlx::FromRow, serde::Serialize, schemars::JsonSchema)]
pub struct HoneypotEntry {
    pub ip: String,
    pub user_agent: String,
    pub hits: i32,
    pub first_seen: i64,
    pub last_seen: i64,
}
