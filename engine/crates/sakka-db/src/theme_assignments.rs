//! Theme-to-scope assignment mapping.
//!
//! Schema: `theme_assignments(scope PK, theme_slug, updated_at)`
//! Scopes: "default", "homepage", "space.{slug}"
//! Resolution: exact scope → "default" fallback.

use anyhow::Result;

use super::{q, Pool};

/// The slug of the built-in read-only theme.
pub const BUILTIN_THEME: &str = "vanilla-base";

const FALLBACK_THEME: &str = BUILTIN_THEME;

/// Get the theme assigned to a specific scope.
/// Returns `None` if no assignment exists.
pub async fn get(pool: &Pool, scope: &str) -> Result<Option<String>> {
    let row: Option<(String,)> = sqlx::query_as(
        &q("SELECT theme_slug FROM theme_assignments WHERE scope = $1"),
    )
    .bind(scope)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(s,)| s))
}

/// Resolve the theme for a scope: exact match → "default" fallback → hardcoded.
pub async fn resolve(pool: &Pool, scope: &str) -> Result<String> {
    if let Some(theme) = get(pool, scope).await? {
        return Ok(theme);
    }
    Ok(get_default(pool).await?)
}

/// Set (upsert) a theme assignment for a scope.
pub async fn set(pool: &Pool, scope: &str, theme_slug: &str) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(
        &q("INSERT INTO theme_assignments (scope, theme_slug, updated_at)
            VALUES ($1, $2, $3)
            ON CONFLICT(scope)
            DO UPDATE SET theme_slug = excluded.theme_slug, updated_at = excluded.updated_at"),
    )
    .bind(scope)
    .bind(theme_slug)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// Delete a scope assignment (reverts to default fallback).
pub async fn delete(pool: &Pool, scope: &str) -> Result<bool> {
    let result = sqlx::query(&q("DELETE FROM theme_assignments WHERE scope = $1"))
        .bind(scope)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

/// List all scopes assigned to a specific theme.
pub async fn list_for_theme(pool: &Pool, theme_slug: &str) -> Result<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(
        &q("SELECT scope FROM theme_assignments WHERE theme_slug = $1 ORDER BY scope"),
    )
    .bind(theme_slug)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(s,)| s).collect())
}

/// Get the default theme (scope = "default"), falling back to the hardcoded name.
pub async fn get_default(pool: &Pool) -> Result<String> {
    Ok(get(pool, "default").await?.unwrap_or_else(|| FALLBACK_THEME.to_string()))
}

/// List all assignments as (scope, theme_slug) pairs.
pub async fn get_all(pool: &Pool) -> Result<Vec<(String, String)>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        &q("SELECT scope, theme_slug FROM theme_assignments ORDER BY scope"),
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init_in_memory;

    #[tokio::test]
    async fn get_returns_none_for_missing() {
        let pool = init_in_memory().await.unwrap();
        assert!(get(&pool, "space.foo").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn set_and_get_roundtrip() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "default", "vanilla-base").await.unwrap();
        assert_eq!(get(&pool, "default").await.unwrap().unwrap(), "vanilla-base");
    }

    #[tokio::test]
    async fn set_upserts_on_conflict() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "default", "vanilla-base").await.unwrap();
        set(&pool, "default", "dark").await.unwrap();
        assert_eq!(get(&pool, "default").await.unwrap().unwrap(), "dark");
    }

    #[tokio::test]
    async fn resolve_falls_back_to_default() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "default", "vanilla-base").await.unwrap();
        assert_eq!(resolve(&pool, "space.photography").await.unwrap(), "vanilla-base");
    }

    #[tokio::test]
    async fn resolve_uses_specific_over_default() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "default", "vanilla-base").await.unwrap();
        set(&pool, "space.photography", "dark").await.unwrap();

        assert_eq!(resolve(&pool, "space.photography").await.unwrap(), "dark");
        assert_eq!(resolve(&pool, "space.travel").await.unwrap(), "vanilla-base");
    }

    #[tokio::test]
    async fn resolve_homepage_falls_back_to_default() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "default", "vanilla-base").await.unwrap();
        assert_eq!(resolve(&pool, "homepage").await.unwrap(), "vanilla-base");

        set(&pool, "homepage", "landing").await.unwrap();
        assert_eq!(resolve(&pool, "homepage").await.unwrap(), "landing");
    }

    #[tokio::test]
    async fn resolve_with_no_default_uses_fallback() {
        let pool = init_in_memory().await.unwrap();
        // Remove the migration-seeded default row to test the hardcoded fallback.
        delete(&pool, "default").await.unwrap();
        assert_eq!(resolve(&pool, "space.foo").await.unwrap(), "vanilla-base");
    }

    #[tokio::test]
    async fn list_for_theme_filters_correctly() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "default", "vanilla-base").await.unwrap();
        set(&pool, "homepage", "vanilla-base").await.unwrap();
        set(&pool, "space.photo", "dark").await.unwrap();

        let vb = list_for_theme(&pool, "vanilla-base").await.unwrap();
        assert_eq!(vb.len(), 2);
        assert!(vb.contains(&"default".to_string()));
        assert!(vb.contains(&"homepage".to_string()));

        let dark = list_for_theme(&pool, "dark").await.unwrap();
        assert_eq!(dark, vec!["space.photo"]);
    }

    #[tokio::test]
    async fn delete_removes_assignment() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "homepage", "dark").await.unwrap();
        assert!(delete(&pool, "homepage").await.unwrap());
        assert!(get(&pool, "homepage").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn delete_nonexistent_returns_false() {
        let pool = init_in_memory().await.unwrap();
        assert!(!delete(&pool, "nope").await.unwrap());
    }

    #[tokio::test]
    async fn get_all_returns_all_assignments() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "default", "vanilla-base").await.unwrap();
        set(&pool, "homepage", "dark").await.unwrap();

        let all = get_all(&pool).await.unwrap();
        assert_eq!(all.len(), 2);
    }

    #[tokio::test]
    async fn get_default_returns_fallback_when_unset() {
        let pool = init_in_memory().await.unwrap();
        // Remove the migration-seeded default row to test the hardcoded fallback.
        delete(&pool, "default").await.unwrap();
        assert_eq!(get_default(&pool).await.unwrap(), "vanilla-base");
    }

    #[tokio::test]
    async fn get_default_returns_configured_value() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "default", "custom").await.unwrap();
        assert_eq!(get_default(&pool).await.unwrap(), "custom");
    }
}
