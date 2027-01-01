//! Firewall storage isolated from content tables and their migration history.
//!
//! Stores manual allow/blocklists. Isolated from the content DB so
//! security state can be backed up, rotated, or wiped independently.

use std::net::IpAddr;
#[cfg(feature = "sqlite")]
use std::path::Path;

use super::Pool;
use anyhow::{Context, Result};
use serde::Serialize;
use sqlx::FromRow;

/// Initialize the firewall database.
#[cfg(feature = "sqlite")]
pub async fn init(project_dir: &Path) -> Result<Pool> {
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use std::time::Duration;

    let db_path = crate::database_files::create(project_dir, crate::database_files::FIREWALL)?;
    let options = SqliteConnectOptions::new()
        .filename(&db_path)
        .create_if_missing(true)
        .busy_timeout(Duration::from_secs(5))
        .pragma("foreign_keys", "ON");

    let pool = SqlitePoolOptions::new()
        .max_connections(4)
        .min_connections(1)
        .connect_with(options)
        .await
        .with_context(|| format!("Failed to open {}", db_path.display()))?;

    sqlx::query("PRAGMA journal_mode=WAL")
        .execute(&pool)
        .await?;

    sqlx::migrate!("./firewall-migrations-sqlite")
        .run(&pool)
        .await?;

    Ok(pool)
}

mod gate;
pub use gate::{Gate, Verdict};

#[cfg(feature = "postgres")]
mod postgres;
#[cfg(feature = "postgres")]
pub use postgres::init;

/// In-memory firewall pool for unit tests.
#[cfg(feature = "sqlite")]
pub async fn init_in_memory() -> Result<Pool> {
    let pool = open_in_memory().await?;
    sqlx::migrate!("./firewall-migrations-sqlite")
        .run(&pool)
        .await?;

    Ok(pool)
}

/// An empty in-memory firewall database on one connection, opened as
/// [`init_in_memory`] opens it.
#[cfg(feature = "sqlite")]
pub(crate) async fn open_in_memory() -> Result<Pool> {
    use sqlx::sqlite::SqliteConnectOptions;

    let options = SqliteConnectOptions::new().pragma("foreign_keys", "ON");
    Ok(crate::in_memory_pool_options()
        .connect_with(options)
        .await?)
}

// ── In-memory cache ─────────────────────────────────────────────────────────

/// Pre-parsed in-memory snapshot of firewall rules for fast per-request
/// lookups. A shared revision query on each non-local request detects
/// cross-process changes; periodic reloads also keep the cache warm.
///
/// Exact IPs use a `HashSet` for O(1) lookup; CIDR ranges are pre-parsed
/// and checked linearly (typically < 100 rules).
pub struct FirewallSnapshot {
    revision: i64,
    allow_exact: std::collections::HashSet<IpAddr>,
    allow_cidrs: Vec<(IpAddr, u32)>,
    block_exact: std::collections::HashSet<IpAddr>,
    block_cidrs: Vec<(IpAddr, u32)>,
}

impl FirewallSnapshot {
    /// Build an empty snapshot (nothing allowed or blocked).
    pub fn empty() -> Self {
        Self {
            revision: -1,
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
            revision: 0,
            allow_exact,
            allow_cidrs,
            block_exact,
            block_cidrs,
        }
    }

    /// Load a fresh snapshot from the firewall database.
    pub async fn load(pool: &Pool) -> Result<Self> {
        // A rule mutation advances the revision in the same transaction.
        // Reading it both before and after the lists avoids publishing a
        // torn snapshot under PostgreSQL READ COMMITTED.
        for _ in 0..5 {
            let before = revision(pool).await?;
            let allow_rows = sqlx::query_scalar::<_, String>(crate::sq("SELECT ip FROM allowlist"))
                .fetch_all(pool)
                .await?;
            let block_rows = sqlx::query_scalar::<_, String>(crate::sq("SELECT ip FROM blocklist"))
                .fetch_all(pool)
                .await?;
            let after = revision(pool).await?;
            if before == after {
                let (allow_exact, allow_cidrs) = parse_ip_list(&allow_rows);
                let (block_exact, block_cidrs) = parse_ip_list(&block_rows);
                return Ok(Self {
                    revision: after,
                    allow_exact,
                    allow_cidrs,
                    block_exact,
                    block_cidrs,
                });
            }
        }
        anyhow::bail!("firewall rules changed during snapshot load")
    }

    /// Revision represented by these parsed rules.
    pub fn revision(&self) -> i64 {
        self.revision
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

/// Read the generation shared by all server processes.
pub async fn revision(pool: &Pool) -> Result<i64> {
    Ok(
        sqlx::query_scalar::<_, i64>("SELECT revision FROM firewall_revision WHERE id=1")
            .fetch_one(pool)
            .await?,
    )
}

// Keep the database-facing utility paths stable for existing callers.
pub use mamori::network::{cidr_match, parse_ip_list};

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

/// Add an allowlist rule. The writer holds the admission policy lock until
/// it commits, after the caller has reloaded the cached rules, so no
/// credential admission can decide between this write and that reload.
pub async fn allow_add(
    writer: &mut crate::settings::admin_write::AdminWrite,
    pool: &Pool,
    ip: &str,
    note: &str,
) -> Result<AllowEntry> {
    validate_ip_or_cidr(ip)?;
    writer.lock_admission_policy().await?;
    let row = sqlx::query_as::<_, AllowEntry>(
        crate::sq("INSERT INTO allowlist (ip, note) VALUES ($1, $2) RETURNING id, ip, note, CAST(created_at AS TEXT) AS created_at"),
    )
    .bind(ip)
    .bind(note)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Remove an allowlist rule under the writer's admission policy lock.
pub async fn allow_remove(
    writer: &mut crate::settings::admin_write::AdminWrite,
    pool: &Pool,
    ip: &str,
) -> Result<bool> {
    writer.lock_admission_policy().await?;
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

/// Add a blocklist rule under the writer's admission policy lock.
pub async fn block_add(
    writer: &mut crate::settings::admin_write::AdminWrite,
    pool: &Pool,
    ip: &str,
    reason: &str,
) -> Result<BlocklistEntry> {
    validate_ip_or_cidr(ip)?;
    writer.lock_admission_policy().await?;
    let row = sqlx::query_as::<_, BlocklistEntry>(
        crate::sq("INSERT INTO blocklist (ip, reason) VALUES ($1, $2) RETURNING id, ip, reason, CAST(created_at AS TEXT) AS created_at"),
    )
    .bind(ip)
    .bind(reason)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Remove a blocklist rule under the writer's admission policy lock.
pub async fn block_remove(
    writer: &mut crate::settings::admin_write::AdminWrite,
    pool: &Pool,
    ip: &str,
) -> Result<bool> {
    writer.lock_admission_policy().await?;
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

/// Connection-log times are TEXT `YYYY-MM-DDTHH:MM:SSZ` on SQLite, so the
/// statements bind the text as is.
#[cfg(feature = "sqlite")]
const LOG_BLOCK: &str = "INSERT INTO connection_log (ip, reason, score, provider, country, hits, first_seen, last_seen) \
     VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
     ON CONFLICT(ip, reason) DO UPDATE SET \
       hits = connection_log.hits + $9, \
       last_seen = $10, \
       score = COALESCE(excluded.score, connection_log.score), \
       country = COALESCE(excluded.country, connection_log.country)";
#[cfg(feature = "sqlite")]
const DELETE_LOG_BEFORE: &str = "DELETE FROM connection_log WHERE last_seen < $1";

/// Connection-log times are TIMESTAMP columns on PostgreSQL; the statements
/// cast the bound text into them.
#[cfg(feature = "postgres")]
const LOG_BLOCK: &str = "INSERT INTO connection_log (ip, reason, score, provider, country, hits, first_seen, last_seen) \
     VALUES ($1, $2, $3, $4, $5, $6, CAST($7 AS TIMESTAMP), CAST($8 AS TIMESTAMP)) \
     ON CONFLICT(ip, reason) DO UPDATE SET \
       hits = connection_log.hits + $9, \
       last_seen = CAST($10 AS TIMESTAMP), \
       score = COALESCE(excluded.score, connection_log.score), \
       country = COALESCE(excluded.country, connection_log.country)";
#[cfg(feature = "postgres")]
const DELETE_LOG_BEFORE: &str =
    "DELETE FROM connection_log WHERE last_seen < CAST($1 AS TIMESTAMP)";

/// SQLite log text: the UTC second, rounded down.
#[cfg(feature = "sqlite")]
pub(crate) fn log_time(time: jiff::Timestamp) -> String {
    let second = time.as_second() - i64::from(time.subsec_nanosecond() < 0);
    sakka_content::dates::utc_seconds_z(second).unwrap_or_default()
}

/// PostgreSQL TIMESTAMP text in UTC, cut to whole microseconds as the
/// column stores them, for years 1 to 9999.
#[cfg(feature = "postgres")]
pub(crate) fn log_time(time: jiff::Timestamp) -> String {
    let utc = jiff::tz::TimeZone::UTC.to_datetime(time);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:06}",
        utc.year(),
        utc.month(),
        utc.day(),
        utc.hour(),
        utc.minute(),
        utc.second(),
        utc.subsec_nanosecond() / 1_000
    )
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
    let now = log_time(sakka_content::dates::now());
    let now = now.as_str();
    let delta = i64::from(hits_delta);
    sqlx::query(crate::sq(LOG_BLOCK))
        .bind(ip)
        .bind(reason)
        .bind(score)
        .bind(provider)
        .bind(country)
        .bind(delta)
        .bind(now)
        .bind(now)
        .bind(delta)
        .bind(now)
        .execute(pool)
        .await?;
    Ok(())
}

/// Delete connection log entries older than `retention_days` days.
/// Returns the number of rows deleted.
pub async fn delete_log_older_than(pool: &Pool, retention_days: i64) -> Result<u64> {
    let out_of_range = || format!("log retention of {retention_days} days is out of range");
    let age = retention_days
        .checked_mul(86_400)
        .map(jiff::SignedDuration::from_secs)
        .with_context(out_of_range)?;
    let cutoff = log_time(
        sakka_content::dates::now()
            .checked_sub(age)
            .with_context(out_of_range)?,
    );
    let result = sqlx::query(crate::sq(DELETE_LOG_BEFORE))
        .bind(cutoff)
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
/// An address that is already on the allowlist keeps its entry and note.
/// The writer holds the admission policy lock, as for the other rule writes.
pub async fn move_block_to_allow(
    writer: &mut crate::settings::admin_write::AdminWrite,
    pool: &Pool,
    ip: &str,
) -> Result<AllowEntry> {
    validate_ip_or_cidr(ip)?;
    writer.lock_admission_policy().await?;

    let mut tx = pool.begin().await?;

    sqlx::query(crate::sq("DELETE FROM blocklist WHERE ip = $1"))
        .bind(ip)
        .execute(&mut *tx)
        .await?;

    let row = sqlx::query_as::<_, AllowEntry>(
        crate::sq("INSERT INTO allowlist (ip, note) VALUES ($1, $2) ON CONFLICT (ip) DO UPDATE SET ip = excluded.ip RETURNING id, ip, note, CAST(created_at AS TEXT) AS created_at"),
    )
    .bind(ip)
    .bind("Moved from blocklist")
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(row)
}

// ── Helpers ─────────────────────────────────────────────────────────────────

/// Check that a string is an IP address or a CIDR range. The error names what
/// is wrong with it. Every rule write checks this too.
pub fn validate_ip_or_cidr(s: &str) -> Result<()> {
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

#[cfg(test)]
mod tests;
