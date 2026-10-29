//! Load and save MAC configuration from the settings table.

use anyhow::Result;
use sakka_auth::mac::MacConfig;

use super::Pool;
use crate::settings;

/// Load the MAC config from DB. Returns default (allow all) if not configured.
pub async fn load_config(pool: &Pool) -> Result<MacConfig> {
    match settings::get(pool, settings::MAC_CONFIG).await? {
        Some(raw) => Ok(serde_json::from_str(&raw)?),
        None => Ok(MacConfig::default()),
    }
}

/// Read the current MAC config inside an existing write transaction.
/// A malformed stored value is an error, so admission fails closed.
pub(crate) async fn load_config_in(tx: &mut sqlx::Transaction<'_, crate::Db>) -> Result<MacConfig> {
    let raw: Option<String> =
        sqlx::query_scalar(crate::sq("SELECT value FROM settings WHERE key = $1"))
            .bind(settings::MAC_CONFIG)
            .fetch_optional(&mut **tx)
            .await?;
    Ok(raw
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?
        .unwrap_or_default())
}

/// Save the MAC config to DB.
pub async fn save_config(pool: &Pool, config: &MacConfig) -> Result<()> {
    let json = serde_json::to_string(config)?;
    settings::set(pool, settings::MAC_CONFIG, &json).await
}
