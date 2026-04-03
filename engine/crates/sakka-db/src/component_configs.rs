//! Theme-scoped component configuration.
//!
//! Each component key (e.g. `component.spoiler.blur_amount`) is stored per
//! theme.  Code-defined defaults are NOT in the DB — a missing row means
//! "use the compiled-in default".

use std::collections::HashMap;

use anyhow::Result;
use super::{Pool, q};

/// Get a single component config value for a theme.
/// Returns `None` if no override exists (caller should use code default).
pub async fn get(pool: &Pool, theme: &str, key: &str) -> Result<Option<String>> {
    let row: Option<(String,)> = sqlx::query_as(
        &q("SELECT value FROM theme_component_configs WHERE theme_slug = $1 AND key = $2"),
    )
    .bind(theme)
    .bind(key)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(v,)| v))
}

/// Get all component config overrides for a theme.
/// Only returns keys that have been explicitly set — missing keys should
/// fall back to code defaults.
pub async fn get_all(pool: &Pool, theme: &str) -> Result<HashMap<String, String>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        &q("SELECT key, value FROM theme_component_configs WHERE theme_slug = $1 ORDER BY key"),
    )
    .bind(theme)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Set a single component config value for a theme (upsert).
pub async fn set(pool: &Pool, theme: &str, key: &str, value: &str) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(
        &q("INSERT INTO theme_component_configs (theme_slug, key, value, updated_at)
            VALUES ($1, $2, $3, $4)
            ON CONFLICT(theme_slug, key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at"),
    )
    .bind(theme)
    .bind(key)
    .bind(value)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// Batch-set multiple component config values for a theme.
pub async fn set_many(pool: &Pool, theme: &str, pairs: &[(&str, &str)]) -> Result<usize> {
    let now = chrono::Utc::now().timestamp();
    let mut count = 0;
    for (key, value) in pairs {
        sqlx::query(
            &q("INSERT INTO theme_component_configs (theme_slug, key, value, updated_at)
                VALUES ($1, $2, $3, $4)
                ON CONFLICT(theme_slug, key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at"),
        )
        .bind(theme)
        .bind(*key)
        .bind(*value)
        .bind(now)
        .execute(pool)
        .await?;
        count += 1;
    }
    Ok(count)
}

/// Delete a single component config override (reverts to code default).
pub async fn delete(pool: &Pool, theme: &str, key: &str) -> Result<bool> {
    let result = sqlx::query(
        &q("DELETE FROM theme_component_configs WHERE theme_slug = $1 AND key = $2"),
    )
    .bind(theme)
    .bind(key)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

/// Delete all component config overrides for a theme.
pub async fn delete_all_for_theme(pool: &Pool, theme: &str) -> Result<u64> {
    let result = sqlx::query(
        &q("DELETE FROM theme_component_configs WHERE theme_slug = $1"),
    )
    .bind(theme)
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

/// Copy all component overrides from one theme to another.
pub async fn copy_theme(pool: &Pool, from: &str, to: &str) -> Result<u64> {
    let rows = get_all(pool, from).await?;
    let pairs: Vec<(&str, &str)> = rows.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let count = set_many(pool, to, &pairs).await?;
    Ok(count as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init_in_memory;

    #[tokio::test]
    async fn get_returns_none_for_missing_key() {
        let pool = init_in_memory().await.unwrap();
        assert!(get(&pool, "default", "component.spoiler.blur_amount").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn set_and_get_round_trip() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "dark", "component.spoiler.blur_amount", "20").await.unwrap();
        let val = get(&pool, "dark", "component.spoiler.blur_amount").await.unwrap();
        assert_eq!(val.as_deref(), Some("20"));
    }

    #[tokio::test]
    async fn set_upserts_on_conflict() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "dark", "component.spoiler.blur_amount", "10").await.unwrap();
        set(&pool, "dark", "component.spoiler.blur_amount", "25").await.unwrap();
        let val = get(&pool, "dark", "component.spoiler.blur_amount").await.unwrap();
        assert_eq!(val.as_deref(), Some("25"));
    }

    #[tokio::test]
    async fn different_themes_are_independent() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "dark", "component.spoiler.blur_amount", "20").await.unwrap();
        set(&pool, "light", "component.spoiler.blur_amount", "5").await.unwrap();
        assert_eq!(get(&pool, "dark", "component.spoiler.blur_amount").await.unwrap().as_deref(), Some("20"));
        assert_eq!(get(&pool, "light", "component.spoiler.blur_amount").await.unwrap().as_deref(), Some("5"));
    }

    #[tokio::test]
    async fn get_all_returns_only_theme_overrides() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "dark", "component.spoiler.blur_amount", "20").await.unwrap();
        set(&pool, "dark", "component.carousel.speed", "500").await.unwrap();
        set(&pool, "light", "component.spoiler.blur_amount", "5").await.unwrap();

        let dark = get_all(&pool, "dark").await.unwrap();
        assert_eq!(dark.len(), 2);
        assert_eq!(dark.get("component.spoiler.blur_amount").unwrap(), "20");

        let light = get_all(&pool, "light").await.unwrap();
        assert_eq!(light.len(), 1);
    }

    #[tokio::test]
    async fn delete_reverts_to_none() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "dark", "component.spoiler.blur_amount", "20").await.unwrap();
        assert!(delete(&pool, "dark", "component.spoiler.blur_amount").await.unwrap());
        assert!(get(&pool, "dark", "component.spoiler.blur_amount").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn delete_all_for_theme_clears_only_that_theme() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "dark", "component.spoiler.blur_amount", "20").await.unwrap();
        set(&pool, "dark", "component.carousel.speed", "500").await.unwrap();
        set(&pool, "light", "component.spoiler.blur_amount", "5").await.unwrap();

        delete_all_for_theme(&pool, "dark").await.unwrap();
        assert!(get_all(&pool, "dark").await.unwrap().is_empty());
        assert_eq!(get_all(&pool, "light").await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn copy_theme_duplicates_overrides() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "dark", "component.spoiler.blur_amount", "20").await.unwrap();
        set(&pool, "dark", "component.carousel.speed", "500").await.unwrap();

        copy_theme(&pool, "dark", "midnight").await.unwrap();

        let midnight = get_all(&pool, "midnight").await.unwrap();
        assert_eq!(midnight.len(), 2);
        assert_eq!(midnight.get("component.spoiler.blur_amount").unwrap(), "20");
    }
}
