//! Shared admission budget for anonymous authentication routes.
//!
//! Each IP spends a GCRA slot in a database transaction. The database clock
//! and serialized row update make the same budget apply across server processes.

use std::net::IpAddr;
use std::time::Duration;

use anyhow::{Result, ensure};

use crate::{Pool, sq};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    Allowed,
    Limited { retry_after: Duration },
}

async fn database_now(tx: &mut crate::WriteTransaction) -> Result<i64> {
    #[cfg(feature = "sqlite")]
    let sql = "SELECT CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)";
    #[cfg(feature = "postgres")]
    let sql = "SELECT CAST(EXTRACT(EPOCH FROM clock_timestamp()) * 1000 AS BIGINT)";
    let now: i64 = sqlx::query_scalar(sql).fetch_one(&mut ***tx).await?;
    ensure!(now >= 0, "database auth-quota clock is invalid");
    Ok(now)
}

async fn spend_in(
    pool: &Pool,
    ip: IpAddr,
    burst: u32,
    period: Duration,
    override_now: Option<i64>,
) -> Result<Admission> {
    ensure!(burst > 0, "auth quota burst must be positive");
    let period_ms = i64::try_from(period.as_millis())?;
    ensure!(period_ms > 0, "auth quota period must be positive");
    let tolerance = period_ms
        .checked_mul(i64::from(burst - 1))
        .ok_or_else(|| anyhow::anyhow!("auth quota tolerance overflow"))?;
    let max_advance = period_ms
        .checked_mul(i64::from(burst))
        .ok_or_else(|| anyhow::anyhow!("auth quota burst overflow"))?;
    let mut tx = crate::begin_write(pool).await?;
    let ip = ip.to_string();
    sqlx::query(sq(
        "INSERT INTO auth_quota(ip,tat_ms) VALUES($1,0) ON CONFLICT(ip) DO NOTHING",
    ))
    .bind(&ip)
    .execute(&mut **tx)
    .await?;
    #[cfg(feature = "postgres")]
    let sql = "SELECT tat_ms FROM auth_quota WHERE ip=$1 FOR UPDATE";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT tat_ms FROM auth_quota WHERE ip=$1";
    let tat: i64 = sqlx::query_scalar(sq(sql))
        .bind(&ip)
        .fetch_one(&mut **tx)
        .await?;
    let now = match override_now {
        Some(now) => now,
        None => database_now(&mut tx).await?,
    };
    ensure!(now >= 0, "auth quota clock is invalid");
    let latest_valid = now
        .checked_add(max_advance)
        .ok_or_else(|| anyhow::anyhow!("auth quota clock overflow"))?;
    ensure!(
        tat >= 0 && tat <= latest_valid,
        "auth quota state is malformed"
    );
    let allowed_at = tat
        .checked_sub(tolerance)
        .ok_or_else(|| anyhow::anyhow!("auth quota state overflow"))?;
    if now < allowed_at {
        let retry_ms = u64::try_from(allowed_at - now)?;
        return Ok(Admission::Limited {
            retry_after: Duration::from_millis(retry_ms),
        });
    }
    let next_tat = now
        .max(tat)
        .checked_add(period_ms)
        .ok_or_else(|| anyhow::anyhow!("auth quota state overflow"))?;
    sqlx::query(sq("UPDATE auth_quota SET tat_ms=$1 WHERE ip=$2"))
        .bind(next_tat)
        .bind(&ip)
        .execute(&mut **tx)
        .await?;
    tx.commit().await?;
    Ok(Admission::Allowed)
}

pub async fn spend(pool: &Pool, ip: IpAddr, burst: u32, period: Duration) -> Result<Admission> {
    spend_in(pool, ip, burst, period, None).await
}

#[cfg(test)]
async fn spend_at(
    pool: &Pool,
    ip: IpAddr,
    burst: u32,
    period: Duration,
    now: i64,
) -> Result<Admission> {
    spend_in(pool, ip, burst, period, Some(now)).await
}

async fn prune_idle_in(pool: &Pool, limit: i64, override_now: Option<i64>) -> Result<u64> {
    ensure!(limit > 0, "auth quota cleanup limit must be positive");
    let mut tx = crate::begin_write(pool).await?;
    let now = match override_now {
        Some(now) => now,
        None => database_now(&mut tx).await?,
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

pub async fn prune_idle(pool: &Pool, limit: i64) -> Result<u64> {
    prune_idle_in(pool, limit, None).await
}

#[cfg(test)]
async fn prune_idle_at(pool: &Pool, now: i64, limit: i64) -> Result<u64> {
    prune_idle_in(pool, limit, Some(now)).await
}

#[cfg(test)]
mod tests;
