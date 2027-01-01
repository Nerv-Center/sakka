//! Shared admission budgets for requests that present a secret.
//!
//! Each IP spends a GCRA slot in a database transaction. The database clock
//! and serialized row update make the same budget apply across server processes.
//! Sign-in attempts and instance tokens have a row of their own, so an address
//! that spent one budget still has the other.

use std::net::IpAddr;
use std::time::Duration;

use anyhow::{Result, ensure};

use crate::{Pool, sq};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    Allowed,
    Limited { retry_after: Duration },
}

async fn database_now(executor: impl sqlx::Executor<'_, Database = crate::Db>) -> Result<i64> {
    #[cfg(feature = "sqlite")]
    let sql = "SELECT CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)";
    #[cfg(feature = "postgres")]
    let sql = "SELECT CAST(EXTRACT(EPOCH FROM clock_timestamp()) * 1000 AS BIGINT)";
    let now: i64 = sqlx::query_scalar(sql).fetch_one(executor).await?;
    ensure!(now >= 0, "database auth-quota clock is invalid");
    Ok(now)
}

/// How a stored slot is judged.
struct Budget {
    /// How far ahead of the clock a slot may lie and still admit an attempt.
    tolerance: i64,
    /// How far ahead of the clock a slot can lie at all.
    max_advance: i64,
}

impl Budget {
    /// How long a client whose slot is `tat` must wait at `now`, or `None` when
    /// it has an attempt left.
    fn wait(&self, tat: i64, now: i64) -> Result<Option<Duration>> {
        ensure!(now >= 0, "auth quota clock is invalid");
        let latest_valid = now
            .checked_add(self.max_advance)
            .ok_or_else(|| anyhow::anyhow!("auth quota clock overflow"))?;
        ensure!(
            tat >= 0 && tat <= latest_valid,
            "auth quota state is malformed"
        );
        let allowed_at = tat
            .checked_sub(self.tolerance)
            .ok_or_else(|| anyhow::anyhow!("auth quota state overflow"))?;
        if now >= allowed_at {
            return Ok(None);
        }
        Ok(Some(Duration::from_millis(u64::try_from(
            allowed_at - now,
        )?)))
    }
}

async fn spend_in(
    pool: &Pool,
    key: &str,
    burst: u32,
    period: Duration,
    override_now: Option<i64>,
) -> Result<Admission> {
    ensure!(burst > 0, "auth quota burst must be positive");
    let period_ms = i64::try_from(period.as_millis())?;
    ensure!(period_ms > 0, "auth quota period must be positive");
    let budget = Budget {
        tolerance: period_ms
            .checked_mul(i64::from(burst - 1))
            .ok_or_else(|| anyhow::anyhow!("auth quota tolerance overflow"))?,
        max_advance: period_ms
            .checked_mul(i64::from(burst))
            .ok_or_else(|| anyhow::anyhow!("auth quota burst overflow"))?,
    };
    // A client without an attempt left is refused on this read alone, so it
    // cannot keep other writers of the database waiting.
    let stored: Option<i64> = sqlx::query_scalar(sq("SELECT tat_ms FROM auth_quota WHERE ip=$1"))
        .bind(key)
        .fetch_optional(pool)
        .await?;
    if let Some(tat) = stored {
        let now = match override_now {
            Some(now) => now,
            None => database_now(pool).await?,
        };
        if let Some(retry_after) = budget.wait(tat, now)? {
            return Ok(Admission::Limited { retry_after });
        }
    }
    let mut tx = crate::begin_write(pool).await?;
    sqlx::query(sq(
        "INSERT INTO auth_quota(ip,tat_ms) VALUES($1,0) ON CONFLICT(ip) DO NOTHING",
    ))
    .bind(key)
    .execute(&mut **tx)
    .await?;
    #[cfg(feature = "postgres")]
    let sql = "SELECT tat_ms FROM auth_quota WHERE ip=$1 FOR UPDATE";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT tat_ms FROM auth_quota WHERE ip=$1";
    let tat: i64 = sqlx::query_scalar(sq(sql))
        .bind(key)
        .fetch_one(&mut **tx)
        .await?;
    let now = match override_now {
        Some(now) => now,
        None => database_now(&mut **tx).await?,
    };
    if let Some(retry_after) = budget.wait(tat, now)? {
        return Ok(Admission::Limited { retry_after });
    }
    let next_tat = now
        .max(tat)
        .checked_add(period_ms)
        .ok_or_else(|| anyhow::anyhow!("auth quota state overflow"))?;
    sqlx::query(sq("UPDATE auth_quota SET tat_ms=$1 WHERE ip=$2"))
        .bind(next_tat)
        .bind(key)
        .execute(&mut **tx)
        .await?;
    tx.commit().await?;
    Ok(Admission::Allowed)
}

/// Spend one sign-in attempt of `ip`.
pub async fn spend(pool: &Pool, ip: IpAddr, burst: u32, period: Duration) -> Result<Admission> {
    spend_in(pool, &ip.to_string(), burst, period, None).await
}

/// Spend one attempt of `ip` to present an instance token.
pub async fn spend_instance_token(
    pool: &Pool,
    ip: IpAddr,
    burst: u32,
    period: Duration,
) -> Result<Admission> {
    spend_in(pool, &format!("instance-token {ip}"), burst, period, None).await
}

#[cfg(test)]
async fn spend_at(
    pool: &Pool,
    ip: IpAddr,
    burst: u32,
    period: Duration,
    now: i64,
) -> Result<Admission> {
    spend_in(pool, &ip.to_string(), burst, period, Some(now)).await
}

async fn prune_batch(pool: &Pool, limit: i64, override_now: Option<i64>) -> Result<u64> {
    ensure!(limit > 0, "auth quota cleanup limit must be positive");
    let mut tx = crate::begin_write(pool).await?;
    let now = match override_now {
        Some(now) => now,
        None => database_now(&mut **tx).await?,
    };
    ensure!(now >= 0, "auth quota cleanup clock is invalid");
    let deleted = sqlx::query(sq("DELETE FROM auth_quota WHERE ip IN (
           SELECT ip FROM auth_quota WHERE tat_ms < $1 ORDER BY tat_ms LIMIT $2
         ) AND tat_ms < $1"))
    .bind(now)
    .bind(limit)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(deleted)
}

async fn prune_idle_in(pool: &Pool, batch: i64, override_now: Option<i64>) -> Result<u64> {
    let mut deleted = 0;
    loop {
        let removed = prune_batch(pool, batch, override_now).await?;
        deleted += removed;
        if removed < u64::try_from(batch)? {
            return Ok(deleted);
        }
    }
}

/// Delete the rows whose clients have their whole budget back, `batch` rows
/// per transaction so other writers get their turn. Returns how many it
/// deleted. Stops early when another server deletes the same rows; the next
/// run takes what is left.
pub async fn prune_idle(pool: &Pool, batch: i64) -> Result<u64> {
    prune_idle_in(pool, batch, None).await
}

#[cfg(test)]
async fn prune_idle_at(pool: &Pool, now: i64, batch: i64) -> Result<u64> {
    prune_idle_in(pool, batch, Some(now)).await
}

#[cfg(test)]
mod tests;
