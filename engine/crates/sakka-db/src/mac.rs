//! Load and save MAC configuration from the settings table.

use anyhow::Result;
use sakka_auth::mac::MacConfig;
use sqlx::SqlitePool;

use crate::settings;

/// Load the MAC config from DB. Returns default (allow all) if not configured.
pub async fn load_config(pool: &SqlitePool) -> Result<MacConfig> {
    match settings::get(pool, settings::MAC_CONFIG).await? {
        Some(raw) => Ok(serde_json::from_str(&raw)?),
        None => Ok(MacConfig::default()),
    }
}

/// Save the MAC config to DB.
pub async fn save_config(pool: &SqlitePool, config: &MacConfig) -> Result<()> {
    let json = serde_json::to_string(config)?;
    settings::set(pool, settings::MAC_CONFIG, &json).await
}
