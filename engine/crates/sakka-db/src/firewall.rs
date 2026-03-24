//! Firewall database — separate SQLite file for security state.
//!
//! Stores manual allow/blocklists. Isolated from the content DB so
//! security state can be backed up, rotated, or wiped independently.

use std::net::IpAddr;
use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use serde::Serialize;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{FromRow, SqlitePool};

/// Initialize the firewall database at `<project_dir>/firewall.sqlite`.
pub async fn init(project_dir: &Path) -> Result<SqlitePool> {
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

    sqlx::migrate!("./firewall-migrations").run(&pool).await?;

    Ok(pool)
}

/// In-memory firewall pool for unit tests.
pub async fn init_in_memory() -> Result<SqlitePool> {
    let options = SqliteConnectOptions::new()
        .pragma("foreign_keys", "ON");

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;

    sqlx::migrate!("./firewall-migrations").run(&pool).await?;

    Ok(pool)
}

// ── Types ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct AllowEntry {
    pub id: i64,
    pub ip: String,
    pub note: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct BlockEntry {
    pub id: i64,
    pub ip: String,
    pub reason: String,
    pub created_at: String,
}

// ── Allowlist CRUD ──────────────────────────────────────────────────────────

pub async fn allow_add(pool: &SqlitePool, ip: &str, note: &str) -> Result<AllowEntry> {
    validate_ip_or_cidr(ip)?;
    let row = sqlx::query_as::<_, AllowEntry>(
        "INSERT INTO allowlist (ip, note) VALUES (?, ?) RETURNING id, ip, note, created_at",
    )
    .bind(ip)
    .bind(note)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn allow_remove(pool: &SqlitePool, ip: &str) -> Result<bool> {
    let result = sqlx::query("DELETE FROM allowlist WHERE ip = ?")
        .bind(ip)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn allow_list(pool: &SqlitePool) -> Result<Vec<AllowEntry>> {
    let rows = sqlx::query_as::<_, AllowEntry>(
        "SELECT id, ip, note, created_at FROM allowlist ORDER BY created_at DESC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn allow_contains(pool: &SqlitePool, ip: &str) -> Result<bool> {
    // Check exact match first
    let exact = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM allowlist WHERE ip = ?",
    )
    .bind(ip)
    .fetch_one(pool)
    .await?;
    if exact > 0 {
        return Ok(true);
    }

    // Check CIDR ranges — load all entries and check in Rust
    // (SQLite can't do CIDR matching natively)
    let entries = sqlx::query_scalar::<_, String>(
        "SELECT ip FROM allowlist WHERE ip LIKE '%/%'",
    )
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

pub async fn block_add(pool: &SqlitePool, ip: &str, reason: &str) -> Result<BlockEntry> {
    validate_ip_or_cidr(ip)?;
    let row = sqlx::query_as::<_, BlockEntry>(
        "INSERT INTO blocklist (ip, reason) VALUES (?, ?) RETURNING id, ip, reason, created_at",
    )
    .bind(ip)
    .bind(reason)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn block_remove(pool: &SqlitePool, ip: &str) -> Result<bool> {
    let result = sqlx::query("DELETE FROM blocklist WHERE ip = ?")
        .bind(ip)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn block_list(pool: &SqlitePool) -> Result<Vec<BlockEntry>> {
    let rows = sqlx::query_as::<_, BlockEntry>(
        "SELECT id, ip, reason, created_at FROM blocklist ORDER BY created_at DESC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn block_contains(pool: &SqlitePool, ip: &str) -> Result<bool> {
    let exact = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM blocklist WHERE ip = ?",
    )
    .bind(ip)
    .fetch_one(pool)
    .await?;
    if exact > 0 {
        return Ok(true);
    }

    let entries = sqlx::query_scalar::<_, String>(
        "SELECT ip FROM blocklist WHERE ip LIKE '%/%'",
    )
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

#[derive(Debug, Clone, Serialize, FromRow)]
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

/// Record a blocked IP in the persistent log. Deduplicates by (ip, reason):
/// if already logged, increments hits and updates last_seen.
pub async fn log_block(
    pool: &SqlitePool,
    ip: &str,
    reason: &str,
    score: Option<i64>,
    provider: &str,
    country: Option<&str>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO connection_log (ip, reason, score, provider, country)
         VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(ip, reason) DO UPDATE SET
           hits = connection_log.hits + 1,
           last_seen = datetime('now'),
           score = COALESCE(excluded.score, connection_log.score),
           country = COALESCE(excluded.country, connection_log.country)",
    )
    .bind(ip)
    .bind(reason)
    .bind(score)
    .bind(provider)
    .bind(country)
    .execute(pool)
    .await?;
    Ok(())
}

/// Delete connection log entries older than `retention_days` days.
/// Returns the number of rows deleted.
pub async fn delete_log_older_than(pool: &SqlitePool, retention_days: i64) -> Result<u64> {
    let result = sqlx::query(
        "DELETE FROM connection_log WHERE last_seen < datetime('now', '-' || ? || ' days')",
    )
    .bind(retention_days)
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

/// Paginated connection log, most recent first.
pub async fn log_list(pool: &SqlitePool, limit: i64, offset: i64) -> Result<Vec<ConnectionLogEntry>> {
    let rows = sqlx::query_as::<_, ConnectionLogEntry>(
        "SELECT id, ip, reason, score, provider, country, hits, first_seen, last_seen
         FROM connection_log
         ORDER BY last_seen DESC
         LIMIT ? OFFSET ?",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Total number of entries in the connection log.
pub async fn log_count(pool: &SqlitePool) -> Result<i64> {
    let count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM connection_log")
        .fetch_one(pool)
        .await?;
    Ok(count)
}

/// Move a blocked IP to the allowlist (remove from blocklist, add to allowlist).
pub async fn move_block_to_allow(pool: &SqlitePool, ip: &str) -> Result<AllowEntry> {
    // Remove from blocklist if present
    block_remove(pool, ip).await.ok();

    // Add to allowlist (validate first)
    allow_add(pool, ip, "Moved from blocklist").await
}

// ── Helpers ─────────────────────────────────────────────────────────────────

/// Validate that a string is a valid IP address or CIDR range.
fn validate_ip_or_cidr(s: &str) -> Result<()> {
    if s.contains('/') {
        let parts: Vec<&str> = s.splitn(2, '/').collect();
        if parts.len() != 2 {
            anyhow::bail!("Invalid CIDR: {s}");
        }
        parts[0].parse::<IpAddr>().map_err(|_| anyhow::anyhow!("Invalid IP in CIDR: {s}"))?;
        let prefix: u8 = parts[1].parse().map_err(|_| anyhow::anyhow!("Invalid prefix in CIDR: {s}"))?;
        let max = if parts[0].contains(':') { 128 } else { 32 };
        if prefix > max {
            anyhow::bail!("CIDR prefix {prefix} exceeds maximum {max} for {s}");
        }
    } else {
        s.parse::<IpAddr>().map_err(|_| anyhow::anyhow!("Invalid IP address: {s}"))?;
    }
    Ok(())
}

/// Check if a CIDR range contains an IP address.
fn cidr_contains(cidr: &str, addr: IpAddr) -> bool {
    let parts: Vec<&str> = cidr.splitn(2, '/').collect();
    if parts.len() != 2 {
        return false;
    }
    let Ok(network) = parts[0].parse::<IpAddr>() else { return false };
    let Ok(prefix) = parts[1].parse::<u32>() else { return false };

    match (network, addr) {
        (IpAddr::V4(net), IpAddr::V4(ip)) => {
            if prefix > 32 { return false; }
            if prefix == 0 { return true; }
            let mask = !0u32 << (32 - prefix);
            (u32::from(net) & mask) == (u32::from(ip) & mask)
        }
        (IpAddr::V6(net), IpAddr::V6(ip)) => {
            if prefix > 128 { return false; }
            if prefix == 0 { return true; }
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
        let pool = init_in_memory().await.unwrap();

        // Add
        let entry = allow_add(&pool, "1.2.3.4", "trusted server").await.unwrap();
        assert_eq!(entry.ip, "1.2.3.4");
        assert_eq!(entry.note, "trusted server");

        // List
        let list = allow_list(&pool).await.unwrap();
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
        let pool = init_in_memory().await.unwrap();

        let entry = block_add(&pool, "91.132.147.89", "abuse reports").await.unwrap();
        assert_eq!(entry.ip, "91.132.147.89");
        assert_eq!(entry.reason, "abuse reports");

        assert!(block_contains(&pool, "91.132.147.89").await.unwrap());
        assert!(!block_contains(&pool, "8.8.8.8").await.unwrap());

        assert!(block_remove(&pool, "91.132.147.89").await.unwrap());
        assert!(!block_contains(&pool, "91.132.147.89").await.unwrap());
    }

    #[tokio::test]
    async fn cidr_allowlist() {
        let pool = init_in_memory().await.unwrap();

        allow_add(&pool, "10.0.0.0/8", "internal network").await.unwrap();
        assert!(allow_contains(&pool, "10.1.2.3").await.unwrap());
        assert!(allow_contains(&pool, "10.255.255.255").await.unwrap());
        assert!(!allow_contains(&pool, "11.0.0.1").await.unwrap());
    }

    #[tokio::test]
    async fn cidr_blocklist() {
        let pool = init_in_memory().await.unwrap();

        block_add(&pool, "198.51.100.0/24", "known bad range").await.unwrap();
        assert!(block_contains(&pool, "198.51.100.1").await.unwrap());
        assert!(block_contains(&pool, "198.51.100.254").await.unwrap());
        assert!(!block_contains(&pool, "198.51.101.1").await.unwrap());
    }

    #[tokio::test]
    async fn duplicate_ip_rejected() {
        let pool = init_in_memory().await.unwrap();

        allow_add(&pool, "1.2.3.4", "first").await.unwrap();
        let dup = allow_add(&pool, "1.2.3.4", "second").await;
        assert!(dup.is_err()); // unique constraint
    }

    #[tokio::test]
    async fn invalid_ip_rejected() {
        let pool = init_in_memory().await.unwrap();

        let result = allow_add(&pool, "not-an-ip", "bad").await;
        assert!(result.is_err());

        let result = block_add(&pool, "999.999.999.999", "bad").await;
        assert!(result.is_err());
    }

    // ── Connection log ──

    #[tokio::test]
    async fn connection_log_insert_and_dedup() {
        let pool = init_in_memory().await.unwrap();

        // First block
        log_block(&pool, "1.2.3.4", "tor", None, "tor-list", Some("DE")).await.unwrap();
        let entries = log_list(&pool, 50, 0).await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].ip, "1.2.3.4");
        assert_eq!(entries[0].reason, "tor");
        assert_eq!(entries[0].country.as_deref(), Some("DE"));
        assert_eq!(entries[0].hits, 1);

        // Same IP + reason = dedup (increment hits)
        log_block(&pool, "1.2.3.4", "tor", None, "tor-list", Some("DE")).await.unwrap();
        let entries = log_list(&pool, 50, 0).await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].hits, 2);

        // Different reason = new entry
        log_block(&pool, "1.2.3.4", "reputation", Some(95), "abuseipdb", Some("DE")).await.unwrap();
        let entries = log_list(&pool, 50, 0).await.unwrap();
        assert_eq!(entries.len(), 2);
    }

    #[tokio::test]
    async fn connection_log_count() {
        let pool = init_in_memory().await.unwrap();

        assert_eq!(log_count(&pool).await.unwrap(), 0);
        log_block(&pool, "10.0.0.1", "vpn", None, "vpn-list", None).await.unwrap();
        log_block(&pool, "10.0.0.2", "geo", None, "geoip", Some("RU")).await.unwrap();
        assert_eq!(log_count(&pool).await.unwrap(), 2);
    }

    #[tokio::test]
    async fn connection_log_pagination() {
        let pool = init_in_memory().await.unwrap();

        for i in 1..=5 {
            log_block(&pool, &format!("10.0.0.{i}"), "tor", None, "tor-list", None).await.unwrap();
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
        let pool = init_in_memory().await.unwrap();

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
        let pool = init_in_memory().await.unwrap();

        // IP not in blocklist — should still add to allowlist
        let entry = move_block_to_allow(&pool, "9.9.9.9").await.unwrap();
        assert_eq!(entry.ip, "9.9.9.9");
        assert!(allow_contains(&pool, "9.9.9.9").await.unwrap());
    }
}
