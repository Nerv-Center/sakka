//! Per-theme configuration storage.
//!
//! Schema: `theme_configs(theme_slug, scope, key, config JSON, updated_at)`
//! - scope groups related config (e.g. "component", "portal")
//! - key identifies the specific item within the scope
//! - config is a JSON blob with all fields for that item
//!
//! A missing row means "use the code default" — no sentinel rows are stored.

use anyhow::Result;
use serde_json::Value;

use super::{q, Pool};

/// Get a single config blob for a theme/scope/key.
/// Returns `None` if no override exists (caller should use code default).
pub async fn get(pool: &Pool, theme: &str, scope: &str, key: &str) -> Result<Option<Value>> {
    let row: Option<(String,)> = sqlx::query_as(
        &q("SELECT config FROM theme_configs WHERE theme_slug = $1 AND scope = $2 AND key = $3"),
    )
    .bind(theme)
    .bind(scope)
    .bind(key)
    .fetch_optional(pool)
    .await?;

    match row {
        Some((json_str,)) => Ok(Some(serde_json::from_str(&json_str)?)),
        None => Ok(None),
    }
}

/// Get all config entries for a theme within a single scope.
pub async fn get_scope(pool: &Pool, theme: &str, scope: &str) -> Result<Vec<(String, Value)>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        &q("SELECT key, config FROM theme_configs WHERE theme_slug = $1 AND scope = $2 ORDER BY key"),
    )
    .bind(theme)
    .bind(scope)
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .map(|(k, json_str)| Ok((k, serde_json::from_str(&json_str)?)))
        .collect()
}

/// Set (upsert) a config blob for a theme/scope/key.
pub async fn set(
    pool: &Pool,
    theme: &str,
    scope: &str,
    key: &str,
    config: &Value,
) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    let json_str = serde_json::to_string(config)?;
    sqlx::query(
        &q("INSERT INTO theme_configs (theme_slug, scope, key, config, updated_at)
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT(theme_slug, scope, key)
            DO UPDATE SET config = excluded.config, updated_at = excluded.updated_at"),
    )
    .bind(theme)
    .bind(scope)
    .bind(key)
    .bind(&json_str)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// Copy all config entries from one theme to another (all scopes).
pub async fn copy_theme(pool: &Pool, from: &str, to: &str) -> Result<u64> {
    let rows = get_all(pool, from).await?;
    let now = chrono::Utc::now().timestamp();
    let mut count = 0u64;
    for (scope, key, config) in &rows {
        let json_str = serde_json::to_string(config)?;
        sqlx::query(
            &q("INSERT INTO theme_configs (theme_slug, scope, key, config, updated_at)
                VALUES ($1, $2, $3, $4, $5)
                ON CONFLICT(theme_slug, scope, key)
                DO UPDATE SET config = excluded.config, updated_at = excluded.updated_at"),
        )
        .bind(to)
        .bind(scope)
        .bind(key)
        .bind(&json_str)
        .bind(now)
        .execute(pool)
        .await?;
        count += 1;
    }
    Ok(count)
}

/// Delete a single config entry.
pub async fn delete(pool: &Pool, theme: &str, scope: &str, key: &str) -> Result<bool> {
    let result = sqlx::query(
        &q("DELETE FROM theme_configs WHERE theme_slug = $1 AND scope = $2 AND key = $3"),
    )
    .bind(theme)
    .bind(scope)
    .bind(key)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

/// Delete all config entries for a theme (all scopes).
pub async fn delete_theme(pool: &Pool, theme: &str) -> Result<u64> {
    let result = sqlx::query(&q("DELETE FROM theme_configs WHERE theme_slug = $1"))
        .bind(theme)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

/// Returns all configs for a theme as (scope, key, config) tuples.
async fn get_all(pool: &Pool, theme: &str) -> Result<Vec<(String, String, Value)>> {
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        &q("SELECT scope, key, config FROM theme_configs WHERE theme_slug = $1"),
    )
    .bind(theme)
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .map(|(s, k, json_str)| Ok((s, k, serde_json::from_str(&json_str)?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init_in_memory;

    #[tokio::test]
    async fn get_returns_none_for_missing() {
        let pool = init_in_memory().await.unwrap();
        let result = get(&pool, "mytheme", "component", "spoiler").await.unwrap();
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn set_and_get_roundtrip() {
        let pool = init_in_memory().await.unwrap();
        let config = serde_json::json!({"blur_amount": "10", "placeholder_bg": "#333"});
        set(&pool, "mytheme", "component", "spoiler", &config).await.unwrap();

        let result = get(&pool, "mytheme", "component", "spoiler").await.unwrap().unwrap();
        assert_eq!(result["blur_amount"], "10");
        assert_eq!(result["placeholder_bg"], "#333");
    }

    #[tokio::test]
    async fn set_overwrites_existing() {
        let pool = init_in_memory().await.unwrap();
        let v1 = serde_json::json!({"shape": "sharp"});
        set(&pool, "mytheme", "component", "cards", &v1).await.unwrap();

        let v2 = serde_json::json!({"shape": "rounded"});
        set(&pool, "mytheme", "component", "cards", &v2).await.unwrap();

        let result = get(&pool, "mytheme", "component", "cards").await.unwrap().unwrap();
        assert_eq!(result["shape"], "rounded");
    }

    #[tokio::test]
    async fn get_scope_returns_all_keys() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "t", "component", "spoiler", &serde_json::json!({"a": "1"})).await.unwrap();
        set(&pool, "t", "component", "cards", &serde_json::json!({"b": "2"})).await.unwrap();
        set(&pool, "t", "portal", "sections", &serde_json::json!([1, 2])).await.unwrap();

        let components = get_scope(&pool, "t", "component").await.unwrap();
        assert_eq!(components.len(), 2);

        let portal = get_scope(&pool, "t", "portal").await.unwrap();
        assert_eq!(portal.len(), 1);
    }

    #[tokio::test]
    async fn different_themes_are_independent() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "dark", "component", "spoiler", &serde_json::json!({"blur": "20"})).await.unwrap();
        set(&pool, "light", "component", "spoiler", &serde_json::json!({"blur": "5"})).await.unwrap();

        let dark = get(&pool, "dark", "component", "spoiler").await.unwrap().unwrap();
        assert_eq!(dark["blur"], "20");
        let light = get(&pool, "light", "component", "spoiler").await.unwrap().unwrap();
        assert_eq!(light["blur"], "5");
    }

    #[tokio::test]
    async fn copy_theme_duplicates_all_scopes() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "src", "component", "spoiler", &serde_json::json!({"x": "1"})).await.unwrap();
        set(&pool, "src", "portal", "sections", &serde_json::json!([{"type": "hero"}])).await.unwrap();

        let count = copy_theme(&pool, "src", "dst").await.unwrap();
        assert_eq!(count, 2);

        let s = get(&pool, "dst", "component", "spoiler").await.unwrap().unwrap();
        assert_eq!(s["x"], "1");
        let p = get(&pool, "dst", "portal", "sections").await.unwrap().unwrap();
        assert!(p.is_array());
    }

    #[tokio::test]
    async fn delete_removes_entry() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "t", "component", "spoiler", &serde_json::json!({"a": "1"})).await.unwrap();
        assert!(delete(&pool, "t", "component", "spoiler").await.unwrap());
        assert!(get(&pool, "t", "component", "spoiler").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn delete_nonexistent_returns_false() {
        let pool = init_in_memory().await.unwrap();
        assert!(!delete(&pool, "t", "component", "nope").await.unwrap());
    }

    #[tokio::test]
    async fn delete_theme_removes_all() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "t", "component", "spoiler", &serde_json::json!({"a": "1"})).await.unwrap();
        set(&pool, "t", "portal", "sections", &serde_json::json!([])).await.unwrap();
        let count = delete_theme(&pool, "t").await.unwrap();
        assert_eq!(count, 2);
        assert!(get_scope(&pool, "t", "component").await.unwrap().is_empty());
    }
}
