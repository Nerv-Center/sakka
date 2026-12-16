//! Database reachability check for the health endpoint. It runs one
//! read on the pool and takes no write lock.
use crate::Pool;
use anyhow::Result;

/// Run `SELECT 1` on `pool`.
pub async fn ping(pool: &Pool) -> Result<()> {
    sqlx::query("SELECT 1").execute(pool).await?;
    Ok(())
}
