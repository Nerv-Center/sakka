use super::Pool;

/// Record a honeypot hit for the given IP. Upserts: first hit inserts,
/// subsequent hits increment the counter and update last_seen. The hit's
/// `crawler.honeypot_hit` audit row commits with it or not at all.
pub async fn record_hit(pool: &Pool, ip: &str, ua: &str) -> anyhow::Result<()> {
    let now = sakka_content::dates::now_seconds();
    let mut tx = crate::begin_write(pool).await?;
    sqlx::query(crate::sq(
        "INSERT INTO honeypot_hits (ip, user_agent, hits, first_seen, last_seen)
         VALUES ($1, $2, 1, $3, $4)
         ON CONFLICT(ip) DO UPDATE SET
            hits = honeypot_hits.hits + 1,
            user_agent = excluded.user_agent,
            last_seen = excluded.last_seen",
    ))
    .bind(ip)
    .bind(ua)
    .bind(now)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    let detail = format!("honeypot: ip={ip} ua={ua}");
    crate::audit::log_in(
        &mut tx,
        None,
        "crawler.honeypot_hit",
        None,
        None,
        Some(&detail),
        None,
    )
    .await?;
    tx.commit().await?;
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

/// Paginated blocked IPs list.
pub async fn list_blocked_paginated(
    pool: &Pool,
    limit: i64,
    offset: i64,
) -> Result<Vec<HoneypotEntry>, sqlx::Error> {
    sqlx::query_as::<_, HoneypotEntry>(crate::sq(
        "SELECT ip, user_agent, hits, first_seen, last_seen
         FROM honeypot_hits ORDER BY last_seen DESC LIMIT $1 OFFSET $2",
    ))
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

/// Remove an IP from the blocklist, under the administrator's authorized
/// write.
pub async fn unblock(
    write: &mut crate::authorized::Authorized,
    ip: &str,
) -> Result<bool, sqlx::Error> {
    let res = sqlx::query(crate::sq("DELETE FROM honeypot_hits WHERE ip = $1"))
        .bind(ip)
        .execute(&mut ***write.tx())
        .await?;
    Ok(res.rows_affected() > 0)
}

/// Delete honeypot entries older than `retention_days` days.
/// Returns the number of rows deleted.
pub async fn delete_older_than(pool: &Pool, retention_days: i64) -> Result<u64, sqlx::Error> {
    let cutoff = sakka_content::dates::now_seconds() - retention_days * 86_400;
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
        let pool = crate::test_support::pool().await;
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
        let pool = crate::test_support::pool().await;
        let set = blocked_ip_set(&pool).await.unwrap();
        assert!(set.is_empty());
    }

    /// Regression: previously honeypot was checked via DB query per request.
    /// Now we load the full set into memory and check HashSet::contains().
    /// This test proves the HashSet lookup matches the DB is_blocked() result.
    #[tokio::test]
    async fn blocked_ip_set_matches_is_blocked() {
        let pool = crate::test_support::pool().await;
        record_hit(&pool, "10.0.0.1", "bot").await.unwrap();

        let set = blocked_ip_set(&pool).await.unwrap();

        // In-memory set should agree with DB lookup
        assert_eq!(
            set.contains("10.0.0.1"),
            is_blocked(&pool, "10.0.0.1").await
        );
        assert_eq!(
            set.contains("10.0.0.2"),
            is_blocked(&pool, "10.0.0.2").await
        );
    }

    // ── Admin-list cap regression ───────────────────────────────────────

    /// The admin honeypot list must stay bounded by its LIMIT: a busy
    /// honeypot_hits table (thousands of trapped IPs) can never dump every
    /// row into one response. The `/admin/honeypot` handler defaults the
    /// limit to 100 and caps it at 500; this guards the DB layer it calls.
    #[tokio::test]
    async fn list_blocked_paginated_enforces_limit() {
        let pool = crate::test_support::pool().await;

        // More rows than a single page holds.
        for i in 0..150u32 {
            let ip = format!("10.0.{}.{}", i / 256, i % 256);
            record_hit(&pool, &ip, "bot").await.unwrap();
        }

        // A page returns at most `limit` rows, never the whole table...
        let page = list_blocked_paginated(&pool, 100, 0).await.unwrap();
        assert_eq!(page.len(), 100, "LIMIT bounds the page, not the table size");

        // ...while count() still reports the true total for pagination metadata.
        assert_eq!(count(&pool).await.unwrap(), 150);

        // A limit wider than the table simply returns everything present.
        let all = list_blocked_paginated(&pool, 500, 0).await.unwrap();
        assert_eq!(all.len(), 150);
    }

    // ── Retention cleanup tests ─────────────────────────────────────────

    #[tokio::test]
    async fn delete_older_than_removes_stale_entries() {
        let pool = crate::test_support::pool().await;

        // Insert two entries
        record_hit(&pool, "1.1.1.1", "old-bot").await.unwrap();
        record_hit(&pool, "2.2.2.2", "new-bot").await.unwrap();

        // Backdate the first entry to 60 days ago
        let old_ts = sakka_content::dates::now_seconds() - 60 * 86_400;
        sqlx::query(crate::sq(
            "UPDATE honeypot_hits SET last_seen = $1 WHERE ip = $2",
        ))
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
        let pool = crate::test_support::pool().await;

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
