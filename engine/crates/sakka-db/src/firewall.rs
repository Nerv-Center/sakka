//! Firewall storage isolated from content tables and their migration history.
//!
//! Stores manual allow/blocklists. Isolated from the content DB so
//! security state can be backed up, rotated, or wiped independently.

use std::net::IpAddr;
#[cfg(feature = "sqlite")]
use std::path::Path;

use super::Pool;
use anyhow::Result;
use serde::Serialize;
use sqlx::FromRow;

/// Initialize the firewall database.
#[cfg(feature = "sqlite")]
pub async fn init(project_dir: &Path) -> Result<Pool> {
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use std::time::Duration;

    let db_path = project_dir.join("firewall.sqlite");
    let options = SqliteConnectOptions::new()
        .filename(&db_path)
        .create_if_missing(true)
        .busy_timeout(Duration::from_secs(5))
        .pragma("foreign_keys", "ON");

    let pool = SqlitePoolOptions::new()
        .max_connections(4)
        .min_connections(1)
        .connect_with(options)
        .await?;

    sqlx::query("PRAGMA journal_mode=WAL")
        .execute(&pool)
        .await?;

    sqlx::migrate!("./firewall-migrations-sqlite")
        .run(&pool)
        .await?;

    Ok(pool)
}

#[cfg(feature = "postgres")]
mod postgres;
#[cfg(feature = "postgres")]
pub use postgres::init;

/// In-memory firewall pool for unit tests.
#[cfg(feature = "sqlite")]
pub async fn init_in_memory() -> Result<Pool> {
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    let options = SqliteConnectOptions::new().pragma("foreign_keys", "ON");

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;

    sqlx::migrate!("./firewall-migrations-sqlite")
        .run(&pool)
        .await?;

    Ok(pool)
}

// ── In-memory cache ─────────────────────────────────────────────────────────

/// Pre-parsed in-memory snapshot of firewall rules for fast per-request
/// lookups. Loaded from the DB periodically (e.g. every 60 s) to avoid
/// 2-4 SQL queries on every API request.
///
/// Exact IPs use a `HashSet` for O(1) lookup; CIDR ranges are pre-parsed
/// and checked linearly (typically < 100 rules).
pub struct FirewallSnapshot {
    allow_exact: std::collections::HashSet<IpAddr>,
    allow_cidrs: Vec<(IpAddr, u32)>,
    block_exact: std::collections::HashSet<IpAddr>,
    block_cidrs: Vec<(IpAddr, u32)>,
}

impl FirewallSnapshot {
    /// Build an empty snapshot (nothing allowed or blocked).
    pub fn empty() -> Self {
        Self {
            allow_exact: Default::default(),
            allow_cidrs: Vec::new(),
            block_exact: Default::default(),
            block_cidrs: Vec::new(),
        }
    }

    /// Build a snapshot from explicit allow/block lists (exact IPs or CIDRs).
    /// The parsing mirrors [`load`]; useful for constructing a known snapshot
    /// without a database round-trip (e.g. seeding a firewall state in tests).
    pub fn from_lists(allow: &[String], block: &[String]) -> Self {
        let (allow_exact, allow_cidrs) = parse_ip_list(allow);
        let (block_exact, block_cidrs) = parse_ip_list(block);
        Self {
            allow_exact,
            allow_cidrs,
            block_exact,
            block_cidrs,
        }
    }

    /// Load a fresh snapshot from the firewall database.
    pub async fn load(pool: &Pool) -> Result<Self> {
        let allow_rows = sqlx::query_scalar::<_, String>(crate::sq("SELECT ip FROM allowlist"))
            .fetch_all(pool)
            .await?;
        let block_rows = sqlx::query_scalar::<_, String>(crate::sq("SELECT ip FROM blocklist"))
            .fetch_all(pool)
            .await?;

        let (allow_exact, allow_cidrs) = parse_ip_list(&allow_rows);
        let (block_exact, block_cidrs) = parse_ip_list(&block_rows);

        Ok(Self {
            allow_exact,
            allow_cidrs,
            block_exact,
            block_cidrs,
        })
    }

    /// Check if an IP is in the cached allowlist.
    pub fn is_allowed(&self, ip: &str) -> bool {
        let addr: IpAddr = match ip.parse() {
            Ok(a) => a,
            Err(_) => return false,
        };
        if self.allow_exact.contains(&addr) {
            return true;
        }
        self.allow_cidrs
            .iter()
            .any(|&(net, prefix)| cidr_match(net, prefix, addr))
    }

    /// Check if an IP is in the cached blocklist.
    pub fn is_blocked(&self, ip: &str) -> bool {
        let addr: IpAddr = match ip.parse() {
            Ok(a) => a,
            Err(_) => return false,
        };
        if self.block_exact.contains(&addr) {
            return true;
        }
        self.block_cidrs
            .iter()
            .any(|&(net, prefix)| cidr_match(net, prefix, addr))
    }
}

/// Parse a list of IP/CIDR strings into exact addresses and CIDR ranges.
///
/// Shared by the firewall snapshot and the trusted-proxy resolver: both need to
/// turn a list of `"1.2.3.4"` / `"10.0.0.0/8"` strings into a fast exact set +
/// pre-parsed CIDR ranges. Unparseable entries are dropped.
pub fn parse_ip_list(rows: &[String]) -> (std::collections::HashSet<IpAddr>, Vec<(IpAddr, u32)>) {
    let mut exact = std::collections::HashSet::new();
    let mut cidrs = Vec::new();
    for s in rows {
        if let Some((ip_str, prefix_str)) = s.split_once('/') {
            if let (Ok(ip), Ok(prefix)) = (ip_str.parse::<IpAddr>(), prefix_str.parse::<u32>()) {
                cidrs.push((ip, prefix));
            }
        } else if let Ok(ip) = s.parse::<IpAddr>() {
            exact.insert(ip);
        }
    }
    (exact, cidrs)
}

// ── Types ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, FromRow, schemars::JsonSchema)]
pub struct AllowEntry {
    pub id: i64,
    pub ip: String,
    pub note: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, FromRow, schemars::JsonSchema)]
pub struct BlocklistEntry {
    pub id: i64,
    pub ip: String,
    pub reason: String,
    pub created_at: String,
}

// ── Allowlist CRUD ──────────────────────────────────────────────────────────

pub async fn allow_add(pool: &Pool, ip: &str, note: &str) -> Result<AllowEntry> {
    validate_ip_or_cidr(ip)?;
    let row = sqlx::query_as::<_, AllowEntry>(
        crate::sq("INSERT INTO allowlist (ip, note) VALUES ($1, $2) RETURNING id, ip, note, CAST(created_at AS TEXT) AS created_at"),
    )
    .bind(ip)
    .bind(note)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn allow_remove(pool: &Pool, ip: &str) -> Result<bool> {
    let result = sqlx::query(crate::sq("DELETE FROM allowlist WHERE ip = $1"))
        .bind(ip)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

/// Paginated allowlist, most recent first.
pub async fn allow_list_paginated(pool: &Pool, limit: i64, offset: i64) -> Result<Vec<AllowEntry>> {
    let rows = sqlx::query_as::<_, AllowEntry>(crate::sq(
        "SELECT id, ip, note, CAST(created_at AS TEXT) AS created_at FROM allowlist
         ORDER BY allowlist.created_at DESC
         LIMIT $1 OFFSET $2",
    ))
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Total number of allowlist entries (for pagination metadata).
pub async fn allow_count(pool: &Pool) -> Result<i64> {
    let count = sqlx::query_scalar::<_, i64>(crate::sq("SELECT COUNT(*) FROM allowlist"))
        .fetch_one(pool)
        .await?;
    Ok(count)
}

pub async fn allow_contains(pool: &Pool, ip: &str) -> Result<bool> {
    // Check exact match first
    let exact =
        sqlx::query_scalar::<_, i64>(crate::sq("SELECT COUNT(*) FROM allowlist WHERE ip = $1"))
            .bind(ip)
            .fetch_one(pool)
            .await?;
    if exact > 0 {
        return Ok(true);
    }

    // Check CIDR ranges — load all entries and check in Rust
    // (SQLite can't do CIDR matching natively)
    let entries =
        sqlx::query_scalar::<_, String>(crate::sq("SELECT ip FROM allowlist WHERE ip LIKE '%/%'"))
            .fetch_all(pool)
            .await?;

    let addr: IpAddr = match ip.parse() {
        Ok(a) => a,
        Err(_) => return Ok(false),
    };
    for entry in &entries {
        if cidr_contains(entry, addr) {
            return Ok(true);
        }
    }
    Ok(false)
}

// ── Blocklist CRUD ──────────────────────────────────────────────────────────

pub async fn block_add(pool: &Pool, ip: &str, reason: &str) -> Result<BlocklistEntry> {
    validate_ip_or_cidr(ip)?;
    let row = sqlx::query_as::<_, BlocklistEntry>(
        crate::sq("INSERT INTO blocklist (ip, reason) VALUES ($1, $2) RETURNING id, ip, reason, CAST(created_at AS TEXT) AS created_at"),
    )
    .bind(ip)
    .bind(reason)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn block_remove(pool: &Pool, ip: &str) -> Result<bool> {
    let result = sqlx::query(crate::sq("DELETE FROM blocklist WHERE ip = $1"))
        .bind(ip)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

/// Paginated blocklist, most recent first.
pub async fn block_list_paginated(
    pool: &Pool,
    limit: i64,
    offset: i64,
) -> Result<Vec<BlocklistEntry>> {
    let rows = sqlx::query_as::<_, BlocklistEntry>(crate::sq(
        "SELECT id, ip, reason, CAST(created_at AS TEXT) AS created_at FROM blocklist
         ORDER BY blocklist.created_at DESC
         LIMIT $1 OFFSET $2",
    ))
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Total number of blocklist entries (for pagination metadata).
pub async fn block_count(pool: &Pool) -> Result<i64> {
    let count = sqlx::query_scalar::<_, i64>(crate::sq("SELECT COUNT(*) FROM blocklist"))
        .fetch_one(pool)
        .await?;
    Ok(count)
}

pub async fn block_contains(pool: &Pool, ip: &str) -> Result<bool> {
    let exact =
        sqlx::query_scalar::<_, i64>(crate::sq("SELECT COUNT(*) FROM blocklist WHERE ip = $1"))
            .bind(ip)
            .fetch_one(pool)
            .await?;
    if exact > 0 {
        return Ok(true);
    }

    let entries =
        sqlx::query_scalar::<_, String>(crate::sq("SELECT ip FROM blocklist WHERE ip LIKE '%/%'"))
            .fetch_all(pool)
            .await?;

    let addr: IpAddr = match ip.parse() {
        Ok(a) => a,
        Err(_) => return Ok(false),
    };
    for entry in &entries {
        if cidr_contains(entry, addr) {
            return Ok(true);
        }
    }
    Ok(false)
}

// ── Connection log ─────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, FromRow, schemars::JsonSchema)]
pub struct ConnectionLogEntry {
    pub id: i64,
    pub ip: String,
    pub reason: String,
    pub score: Option<i64>,
    pub provider: String,
    pub country: Option<String>,
    pub hits: i64,
    pub first_seen: String,
    pub last_seen: String,
}

/// Record blocked-IP occurrences in the persistent log. Deduplicates by
/// (ip, reason): if already logged, adds `hits_delta` to the existing hit
/// count and updates last_seen; otherwise inserts a fresh row with `hits`
/// set to `hits_delta` (not the schema default of 1). `hits_delta` is the
/// number of occurrences this single call represents — the flush loop
/// batches everything queued between ticks into one call instead of
/// writing a row per occurrence.
pub async fn log_block(
    pool: &Pool,
    ip: &str,
    reason: &str,
    score: Option<i64>,
    provider: &str,
    country: Option<&str>,
    hits_delta: u32,
) -> Result<()> {
    #[cfg(feature = "sqlite")]
    let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    #[cfg(feature = "postgres")]
    let now = chrono::Utc::now().naive_utc();
    let delta = hits_delta as i64;
    sqlx::query(crate::sq(
        "INSERT INTO connection_log (ip, reason, score, provider, country, hits, first_seen, last_seen) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         ON CONFLICT(ip, reason) DO UPDATE SET \
           hits = connection_log.hits + $9, \
           last_seen = $10, \
           score = COALESCE(excluded.score, connection_log.score), \
           country = COALESCE(excluded.country, connection_log.country)"
    ))
    .bind(ip).bind(reason).bind(score).bind(provider).bind(country)
    .bind(delta)
    .bind(&now)
    .bind(&now)
    .bind(delta)
    .bind(&now)
    .execute(pool)
    .await?;
    Ok(())
}

/// Delete connection log entries older than `retention_days` days.
/// Returns the number of rows deleted.
pub async fn delete_log_older_than(pool: &Pool, retention_days: i64) -> Result<u64> {
    let cutoff = chrono::Utc::now()
        .checked_sub_signed(chrono::Duration::days(retention_days))
        .unwrap();
    #[cfg(feature = "sqlite")]
    let cutoff = cutoff.format("%Y-%m-%dT%H:%M:%SZ").to_string();
    #[cfg(feature = "postgres")]
    let cutoff = cutoff.naive_utc();
    let result = sqlx::query(crate::sq("DELETE FROM connection_log WHERE last_seen < $1"))
        .bind(&cutoff)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

/// Paginated connection log, most recent first.
pub async fn log_list(pool: &Pool, limit: i64, offset: i64) -> Result<Vec<ConnectionLogEntry>> {
    let rows = sqlx::query_as::<_, ConnectionLogEntry>(crate::sq(
        "SELECT id, ip, reason, score, provider, country, hits,
                 CAST(first_seen AS TEXT) AS first_seen, CAST(last_seen AS TEXT) AS last_seen
         FROM connection_log
         ORDER BY connection_log.last_seen DESC
         LIMIT $1 OFFSET $2",
    ))
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Total number of entries in the connection log.
pub async fn log_count(pool: &Pool) -> Result<i64> {
    let count = sqlx::query_scalar::<_, i64>(crate::sq("SELECT COUNT(*) FROM connection_log"))
        .fetch_one(pool)
        .await?;
    Ok(count)
}

/// Move a blocked IP to the allowlist atomically (transaction: remove from
/// blocklist + add to allowlist). If either step fails, neither takes effect.
pub async fn move_block_to_allow(pool: &Pool, ip: &str) -> Result<AllowEntry> {
    validate_ip_or_cidr(ip)?;

    let mut tx = pool.begin().await?;

    sqlx::query(crate::sq("DELETE FROM blocklist WHERE ip = $1"))
        .bind(ip)
        .execute(&mut *tx)
        .await?;

    let row = sqlx::query_as::<_, AllowEntry>(
        crate::sq("INSERT INTO allowlist (ip, note) VALUES ($1, $2) RETURNING id, ip, note, CAST(created_at AS TEXT) AS created_at"),
    )
    .bind(ip)
    .bind("Moved from blocklist")
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(row)
}

// ── Helpers ─────────────────────────────────────────────────────────────────

/// Validate that a string is a valid IP address or CIDR range.
fn validate_ip_or_cidr(s: &str) -> Result<()> {
    if s.contains('/') {
        let parts: Vec<&str> = s.splitn(2, '/').collect();
        if parts.len() != 2 {
            anyhow::bail!("Invalid CIDR: {s}");
        }
        parts[0]
            .parse::<IpAddr>()
            .map_err(|_| anyhow::anyhow!("Invalid IP in CIDR: {s}"))?;
        let prefix: u8 = parts[1]
            .parse()
            .map_err(|_| anyhow::anyhow!("Invalid prefix in CIDR: {s}"))?;
        let max = if parts[0].contains(':') { 128 } else { 32 };
        if prefix > max {
            anyhow::bail!("CIDR prefix {prefix} exceeds maximum {max} for {s}");
        }
    } else {
        s.parse::<IpAddr>()
            .map_err(|_| anyhow::anyhow!("Invalid IP address: {s}"))?;
    }
    Ok(())
}

/// Check if a CIDR range (as a string) contains an IP address.
fn cidr_contains(cidr: &str, addr: IpAddr) -> bool {
    let parts: Vec<&str> = cidr.splitn(2, '/').collect();
    if parts.len() != 2 {
        return false;
    }
    let Ok(network) = parts[0].parse::<IpAddr>() else {
        return false;
    };
    let Ok(prefix) = parts[1].parse::<u32>() else {
        return false;
    };
    cidr_match(network, prefix, addr)
}

/// Check if `addr` falls within the CIDR range defined by `network`/`prefix`.
pub fn cidr_match(network: IpAddr, prefix: u32, addr: IpAddr) -> bool {
    match (network, addr) {
        (IpAddr::V4(net), IpAddr::V4(ip)) => {
            if prefix > 32 {
                return false;
            }
            if prefix == 0 {
                return true;
            }
            let mask = !0u32 << (32 - prefix);
            (u32::from(net) & mask) == (u32::from(ip) & mask)
        }
        (IpAddr::V6(net), IpAddr::V6(ip)) => {
            if prefix > 128 {
                return false;
            }
            if prefix == 0 {
                return true;
            }
            let net_bits = u128::from(net);
            let ip_bits = u128::from(ip);
            let mask = !0u128 << (128 - prefix);
            (net_bits & mask) == (ip_bits & mask)
        }
        _ => false, // v4 vs v6 mismatch
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── Validation ──

    #[test]
    fn valid_ipv4() {
        assert!(validate_ip_or_cidr("1.2.3.4").is_ok());
    }

    #[test]
    fn valid_ipv6() {
        assert!(validate_ip_or_cidr("::1").is_ok());
        assert!(validate_ip_or_cidr("2001:db8::1").is_ok());
    }

    #[test]
    fn valid_cidr_v4() {
        assert!(validate_ip_or_cidr("10.0.0.0/8").is_ok());
        assert!(validate_ip_or_cidr("192.168.1.0/24").is_ok());
        assert!(validate_ip_or_cidr("0.0.0.0/0").is_ok());
    }

    #[test]
    fn valid_cidr_v6() {
        assert!(validate_ip_or_cidr("2001:db8::/32").is_ok());
        assert!(validate_ip_or_cidr("::/0").is_ok());
    }

    #[test]
    fn invalid_ip() {
        assert!(validate_ip_or_cidr("not-an-ip").is_err());
        assert!(validate_ip_or_cidr("999.999.999.999").is_err());
        assert!(validate_ip_or_cidr("").is_err());
    }

    #[test]
    fn invalid_cidr() {
        assert!(validate_ip_or_cidr("1.2.3.4/33").is_err()); // prefix too large
        assert!(validate_ip_or_cidr("1.2.3.4/abc").is_err());
        assert!(validate_ip_or_cidr("not-ip/24").is_err());
    }

    // ── CIDR matching ──

    #[test]
    fn cidr_v4_contains() {
        let addr: IpAddr = "192.168.1.50".parse().unwrap();
        assert!(cidr_contains("192.168.1.0/24", addr));
        assert!(!cidr_contains("192.168.2.0/24", addr));
        assert!(cidr_contains("192.168.0.0/16", addr));
        assert!(cidr_contains("0.0.0.0/0", addr)); // matches everything
    }

    #[test]
    fn cidr_v4_exact_host() {
        let addr: IpAddr = "1.2.3.4".parse().unwrap();
        assert!(cidr_contains("1.2.3.4/32", addr));
        assert!(!cidr_contains("1.2.3.5/32", addr));
    }

    #[test]
    fn cidr_v6_contains() {
        let addr: IpAddr = "2001:db8::1".parse().unwrap();
        assert!(cidr_contains("2001:db8::/32", addr));
        assert!(!cidr_contains("2001:db9::/32", addr));
        assert!(cidr_contains("::/0", addr));
    }

    #[test]
    fn cidr_v4_v6_mismatch() {
        let v4: IpAddr = "1.2.3.4".parse().unwrap();
        assert!(!cidr_contains("::1/128", v4)); // v6 cidr, v4 addr
    }

    // ── Database operations ──

    #[tokio::test]
    async fn allowlist_crud() {
        let pool = crate::test_support::firewall_pool().await;

        // Add
        let entry = allow_add(&pool, "1.2.3.4", "trusted server").await.unwrap();
        assert_eq!(entry.ip, "1.2.3.4");
        assert_eq!(entry.note, "trusted server");

        // List
        let list = allow_list_paginated(&pool, 100, 0).await.unwrap();
        assert_eq!(list.len(), 1);

        // Contains
        assert!(allow_contains(&pool, "1.2.3.4").await.unwrap());
        assert!(!allow_contains(&pool, "5.6.7.8").await.unwrap());

        // Remove
        assert!(allow_remove(&pool, "1.2.3.4").await.unwrap());
        assert!(!allow_contains(&pool, "1.2.3.4").await.unwrap());

        // Remove non-existent
        assert!(!allow_remove(&pool, "9.9.9.9").await.unwrap());
    }

    #[tokio::test]
    async fn blocklist_crud() {
        let pool = crate::test_support::firewall_pool().await;

        let entry = block_add(&pool, "91.132.147.89", "abuse reports")
            .await
            .unwrap();
        assert_eq!(entry.ip, "91.132.147.89");
        assert_eq!(entry.reason, "abuse reports");

        assert!(block_contains(&pool, "91.132.147.89").await.unwrap());
        assert!(!block_contains(&pool, "8.8.8.8").await.unwrap());

        assert!(block_remove(&pool, "91.132.147.89").await.unwrap());
        assert!(!block_contains(&pool, "91.132.147.89").await.unwrap());
    }

    #[tokio::test]
    async fn cidr_allowlist() {
        let pool = crate::test_support::firewall_pool().await;

        allow_add(&pool, "10.0.0.0/8", "internal network")
            .await
            .unwrap();
        assert!(allow_contains(&pool, "10.1.2.3").await.unwrap());
        assert!(allow_contains(&pool, "10.255.255.255").await.unwrap());
        assert!(!allow_contains(&pool, "11.0.0.1").await.unwrap());
    }

    #[tokio::test]
    async fn cidr_blocklist() {
        let pool = crate::test_support::firewall_pool().await;

        block_add(&pool, "198.51.100.0/24", "known bad range")
            .await
            .unwrap();
        assert!(block_contains(&pool, "198.51.100.1").await.unwrap());
        assert!(block_contains(&pool, "198.51.100.254").await.unwrap());
        assert!(!block_contains(&pool, "198.51.101.1").await.unwrap());
    }

    #[tokio::test]
    async fn duplicate_ip_rejected() {
        let pool = crate::test_support::firewall_pool().await;

        allow_add(&pool, "1.2.3.4", "first").await.unwrap();
        let dup = allow_add(&pool, "1.2.3.4", "second").await;
        assert!(dup.is_err()); // unique constraint
    }

    #[tokio::test]
    async fn invalid_ip_rejected() {
        let pool = crate::test_support::firewall_pool().await;

        let result = allow_add(&pool, "not-an-ip", "bad").await;
        assert!(result.is_err());

        let result = block_add(&pool, "999.999.999.999", "bad").await;
        assert!(result.is_err());
    }

    // ── Admin-list cap regression ───────────────────────────────────────

    /// The admin allow/blocklist views must stay bounded by their LIMIT: a
    /// firewall with thousands of manual rules can never dump every row into
    /// one response. The `/admin/firewall/allowlist` and `.../blocklist`
    /// handlers default the limit to 100 and cap it at 500; this guards the
    /// DB layer they call — same smell, same fix as the honeypot list.
    #[tokio::test]
    async fn allow_and_block_lists_enforce_limit_and_report_total() {
        let pool = crate::test_support::firewall_pool().await;

        // More rows than a single page holds.
        for i in 0..150u32 {
            let ip = format!("10.0.{}.{}", i / 256, i % 256);
            allow_add(&pool, &ip, "bulk").await.unwrap();
        }

        // A page returns at most `limit` rows, never the whole table...
        let page = allow_list_paginated(&pool, 100, 0).await.unwrap();
        assert_eq!(page.len(), 100, "LIMIT bounds the page, not the table size");

        // ...while count() still reports the true total for pagination metadata.
        assert_eq!(allow_count(&pool).await.unwrap(), 150);

        // A limit wider than the table simply returns everything present.
        let all = allow_list_paginated(&pool, 500, 0).await.unwrap();
        assert_eq!(all.len(), 150);

        // Same guarantees for the blocklist, a separate table/query pair.
        for i in 0..150u32 {
            let ip = format!("172.16.{}.{}", i / 256, i % 256);
            block_add(&pool, &ip, "bulk").await.unwrap();
        }

        let page = block_list_paginated(&pool, 100, 0).await.unwrap();
        assert_eq!(page.len(), 100, "LIMIT bounds the page, not the table size");

        assert_eq!(block_count(&pool).await.unwrap(), 150);

        let all = block_list_paginated(&pool, 500, 0).await.unwrap();
        assert_eq!(all.len(), 150);
    }

    // ── Connection log ──

    #[tokio::test]
    async fn connection_log_insert_and_dedup() {
        let pool = crate::test_support::firewall_pool().await;

        // First block
        log_block(&pool, "1.2.3.4", "tor", None, "tor-list", Some("DE"), 1)
            .await
            .unwrap();
        let entries = log_list(&pool, 50, 0).await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].ip, "1.2.3.4");
        assert_eq!(entries[0].reason, "tor");
        assert_eq!(entries[0].country.as_deref(), Some("DE"));
        assert_eq!(entries[0].hits, 1);

        // Same IP + reason = dedup (increment hits)
        log_block(&pool, "1.2.3.4", "tor", None, "tor-list", Some("DE"), 1)
            .await
            .unwrap();
        let entries = log_list(&pool, 50, 0).await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].hits, 2);

        // Different reason = new entry
        log_block(
            &pool,
            "1.2.3.4",
            "reputation",
            Some(95),
            "abuseipdb",
            Some("DE"),
            1,
        )
        .await
        .unwrap();
        let entries = log_list(&pool, 50, 0).await.unwrap();
        assert_eq!(entries.len(), 2);
    }

    #[tokio::test]
    async fn log_block_insert_sets_explicit_hits_delta() {
        let pool = crate::test_support::firewall_pool().await;

        log_block(&pool, "1.2.3.4", "tor", None, "tor-list", Some("DE"), 3)
            .await
            .unwrap();
        let entries = log_list(&pool, 50, 0).await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].hits, 3,
            "INSERT arm must set hits to the delta, not the schema default of 1"
        );
    }

    #[tokio::test]
    async fn log_block_conflict_adds_delta() {
        let pool = crate::test_support::firewall_pool().await;

        log_block(&pool, "1.2.3.4", "tor", None, "tor-list", Some("DE"), 3)
            .await
            .unwrap();
        log_block(&pool, "1.2.3.4", "tor", None, "tor-list", Some("DE"), 2)
            .await
            .unwrap();

        let entries = log_list(&pool, 50, 0).await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].hits, 5,
            "ON CONFLICT arm must add the delta to the existing hits"
        );
    }

    #[tokio::test]
    async fn connection_log_wide_counters_and_historical_retention() {
        let pool = crate::test_support::firewall_pool().await;
        log_block(
            &pool,
            "1.2.3.4",
            "tor",
            Some(3_000_000_000),
            "tor-list",
            None,
            3_000_000_000,
        )
        .await
        .unwrap();
        let entries = log_list(&pool, 10, 0).await.unwrap();
        assert_eq!(entries[0].score, Some(3_000_000_000));
        assert_eq!(entries[0].hits, 3_000_000_000);
        assert!(!entries[0].first_seen.is_empty());
        sqlx::query(crate::sq(
            "UPDATE connection_log SET last_seen = '2000-01-01 00:00:00' WHERE ip = $1",
        ))
        .bind("1.2.3.4")
        .execute(&pool)
        .await
        .unwrap();
        assert!(
            log_list(&pool, 10, 0).await.unwrap()[0]
                .last_seen
                .starts_with("2000-01-01")
        );
        assert_eq!(delete_log_older_than(&pool, 1).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn connection_log_count() {
        let pool = crate::test_support::firewall_pool().await;

        assert_eq!(log_count(&pool).await.unwrap(), 0);
        log_block(&pool, "10.0.0.1", "vpn", None, "vpn-list", None, 1)
            .await
            .unwrap();
        log_block(&pool, "10.0.0.2", "geo", None, "geoip", Some("RU"), 1)
            .await
            .unwrap();
        assert_eq!(log_count(&pool).await.unwrap(), 2);
    }

    #[tokio::test]
    async fn connection_log_pagination() {
        let pool = crate::test_support::firewall_pool().await;

        for i in 1..=5 {
            log_block(
                &pool,
                &format!("10.0.0.{i}"),
                "tor",
                None,
                "tor-list",
                None,
                1,
            )
            .await
            .unwrap();
        }

        let page1 = log_list(&pool, 2, 0).await.unwrap();
        assert_eq!(page1.len(), 2);
        let page2 = log_list(&pool, 2, 2).await.unwrap();
        assert_eq!(page2.len(), 2);
        let page3 = log_list(&pool, 2, 4).await.unwrap();
        assert_eq!(page3.len(), 1);
    }

    #[tokio::test]
    async fn move_block_to_allow_works() {
        let pool = crate::test_support::firewall_pool().await;

        block_add(&pool, "5.6.7.8", "suspicious").await.unwrap();
        assert!(block_contains(&pool, "5.6.7.8").await.unwrap());

        let entry = move_block_to_allow(&pool, "5.6.7.8").await.unwrap();
        assert_eq!(entry.ip, "5.6.7.8");
        assert_eq!(entry.note, "Moved from blocklist");

        // Should be in allowlist now, not blocklist
        assert!(allow_contains(&pool, "5.6.7.8").await.unwrap());
        assert!(!block_contains(&pool, "5.6.7.8").await.unwrap());
    }

    #[tokio::test]
    async fn move_to_allow_works_without_blocklist_entry() {
        let pool = crate::test_support::firewall_pool().await;

        // IP not in blocklist — should still add to allowlist
        let entry = move_block_to_allow(&pool, "9.9.9.9").await.unwrap();
        assert_eq!(entry.ip, "9.9.9.9");
        assert!(allow_contains(&pool, "9.9.9.9").await.unwrap());
    }

    // ── Scalability regression tests ────────────────────────────────────

    /// Scalability regression: `block_contains` and `allow_contains` query
    /// the database on every invocation — there is no in-memory cache.
    ///
    /// Proof: closing the pool makes subsequent lookups fail immediately,
    /// demonstrating that each call requires a live DB connection. With an
    /// in-memory cache, lookups would still succeed on cached data even
    /// after the pool is closed.
    ///
    /// Impact: every API request triggers 2-4 DB queries just for firewall
    /// checks (allow exact + CIDR, block exact + CIDR) before any business
    /// logic runs.
    #[tokio::test]
    async fn scalability_firewall_lookups_hit_db_every_call() {
        let pool = crate::test_support::firewall_pool().await;
        block_add(&pool, "10.0.0.1", "test").await.unwrap();
        allow_add(&pool, "192.168.1.0/24", "trusted net")
            .await
            .unwrap();

        // Works while pool is alive — proves the DB path is exercised
        assert!(block_contains(&pool, "10.0.0.1").await.unwrap());
        assert!(allow_contains(&pool, "192.168.1.50").await.unwrap());

        // Close the pool — all connections dropped
        pool.close().await;

        // Both fail — no cache layer exists to serve stale results
        assert!(
            block_contains(&pool, "10.0.0.1").await.is_err(),
            "block_contains must fail without DB — no in-memory cache exists"
        );
        assert!(
            allow_contains(&pool, "192.168.1.50").await.is_err(),
            "allow_contains must fail without DB — no in-memory cache exists"
        );
    }

    /// Scalability regression: every `block_contains` call independently
    /// round-trips to the DB. Mutations are visible on the very next call,
    /// confirming there is no stale-read window from caching.
    ///
    /// After adding a `FirewallCache` with periodic refresh, this test
    /// should be updated: mutations will NOT be immediately visible — they
    /// appear only after the next cache refresh cycle.
    #[tokio::test]
    async fn scalability_firewall_mutations_visible_immediately() {
        let pool = crate::test_support::firewall_pool().await;

        // Not blocked yet
        assert!(!block_contains(&pool, "10.0.0.1").await.unwrap());

        // Block, immediately visible
        block_add(&pool, "10.0.0.1", "test").await.unwrap();
        assert!(block_contains(&pool, "10.0.0.1").await.unwrap());

        // Unblock, immediately invisible
        block_remove(&pool, "10.0.0.1").await.unwrap();
        assert!(!block_contains(&pool, "10.0.0.1").await.unwrap());

        // Same for allowlist with CIDR
        assert!(!allow_contains(&pool, "172.16.5.10").await.unwrap());
        allow_add(&pool, "172.16.0.0/12", "internal").await.unwrap();
        assert!(allow_contains(&pool, "172.16.5.10").await.unwrap());
        allow_remove(&pool, "172.16.0.0/12").await.unwrap();
        assert!(!allow_contains(&pool, "172.16.5.10").await.unwrap());
    }

    /// Regression: `move_block_to_allow` is atomic — if `allow_add` fails
    /// (e.g. unique constraint), the blocklist removal rolls back too.
    #[tokio::test]
    async fn move_block_to_allow_is_atomic() {
        let pool = crate::test_support::firewall_pool().await;

        // Pre-populate: IP already in allowlist + blocklist
        allow_add(&pool, "5.5.5.5", "pre-existing").await.unwrap();
        block_add(&pool, "5.5.5.5", "flagged").await.unwrap();

        // move_block_to_allow fails because IP already in allowlist
        let result = move_block_to_allow(&pool, "5.5.5.5").await;
        assert!(result.is_err(), "should fail: IP already in allowlist");

        // Transaction rolled back: IP is STILL in the blocklist
        assert!(
            block_contains(&pool, "5.5.5.5").await.unwrap(),
            "IP must remain in blocklist when transaction rolls back"
        );
        // IP is still in allowlist (pre-existing entry, untouched)
        assert!(allow_contains(&pool, "5.5.5.5").await.unwrap());
    }

    // ── FirewallSnapshot tests ──────────────────────────────────────────

    #[tokio::test]
    async fn snapshot_load_and_exact_match() {
        let pool = crate::test_support::firewall_pool().await;
        allow_add(&pool, "1.2.3.4", "trusted").await.unwrap();
        block_add(&pool, "9.8.7.6", "malicious").await.unwrap();

        let snap = FirewallSnapshot::load(&pool).await.unwrap();

        assert!(snap.is_allowed("1.2.3.4"));
        assert!(!snap.is_allowed("5.5.5.5"));
        assert!(snap.is_blocked("9.8.7.6"));
        assert!(!snap.is_blocked("1.1.1.1"));
    }

    #[tokio::test]
    async fn snapshot_cidr_matching() {
        let pool = crate::test_support::firewall_pool().await;
        allow_add(&pool, "10.0.0.0/8", "private").await.unwrap();
        block_add(&pool, "198.51.100.0/24", "test range")
            .await
            .unwrap();

        let snap = FirewallSnapshot::load(&pool).await.unwrap();

        assert!(snap.is_allowed("10.1.2.3"));
        assert!(snap.is_allowed("10.255.255.255"));
        assert!(!snap.is_allowed("11.0.0.1"));

        assert!(snap.is_blocked("198.51.100.1"));
        assert!(snap.is_blocked("198.51.100.254"));
        assert!(!snap.is_blocked("198.51.101.1"));
    }

    /// The cache serves lookups after the pool is closed — the whole point
    /// of the cache is to avoid DB dependency on every request.
    #[tokio::test]
    async fn snapshot_survives_closed_pool() {
        let pool = crate::test_support::firewall_pool().await;
        block_add(&pool, "10.0.0.1", "test").await.unwrap();
        allow_add(&pool, "192.168.1.0/24", "net").await.unwrap();

        let snap = FirewallSnapshot::load(&pool).await.unwrap();

        // Close the pool — snapshot still works
        pool.close().await;

        assert!(snap.is_blocked("10.0.0.1"));
        assert!(snap.is_allowed("192.168.1.50"));
        assert!(!snap.is_blocked("99.99.99.99"));
    }

    #[test]
    fn snapshot_empty_matches_nothing() {
        let snap = FirewallSnapshot::empty();
        assert!(!snap.is_allowed("1.2.3.4"));
        assert!(!snap.is_blocked("1.2.3.4"));
    }

    #[test]
    fn snapshot_invalid_ip_returns_false() {
        let snap = FirewallSnapshot::empty();
        assert!(!snap.is_allowed("not-an-ip"));
        assert!(!snap.is_blocked("not-an-ip"));
    }
}
