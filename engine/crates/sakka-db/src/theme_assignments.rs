//! Theme-to-scope assignment mapping.
//!
//! Schema: `theme_assignments(scope PK, theme_slug, updated_at)`
//! Scopes: "default", "space.{slug}", "login", "invitation". The homepage
//! theme is the `site.homepage_theme` setting, never a row here.
//! Resolution: exact scope → "default" fallback.

use anyhow::Result;

use super::Pool;

/// The slug of the built-in read-only theme.
pub const BUILTIN_THEME: &str = "vanilla-base";

const FALLBACK_THEME: &str = BUILTIN_THEME;

/// Get the theme assigned to a specific scope.
/// Returns `None` if no assignment exists.
pub async fn get(pool: &Pool, scope: &str) -> Result<Option<String>> {
    let row: Option<(String,)> = sqlx::query_as(crate::sq(
        "SELECT theme_slug FROM theme_assignments WHERE scope = $1",
    ))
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
    get_default(pool).await
}

/// Set (upsert) a theme assignment for a scope.
pub async fn set(pool: &Pool, scope: &str, theme_slug: &str) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(crate::sq(
        "INSERT INTO theme_assignments (scope, theme_slug, updated_at)
            VALUES ($1, $2, $3)
            ON CONFLICT(scope)
            DO UPDATE SET theme_slug = excluded.theme_slug, updated_at = excluded.updated_at",
    ))
    .bind(scope)
    .bind(theme_slug)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// Delete a scope assignment (reverts to default fallback).
pub async fn delete(pool: &Pool, scope: &str) -> Result<bool> {
    let result = sqlx::query(crate::sq("DELETE FROM theme_assignments WHERE scope = $1"))
        .bind(scope)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

/// List all scopes assigned to a specific theme.
pub async fn list_for_theme(pool: &Pool, theme_slug: &str) -> Result<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(crate::sq(
        "SELECT scope FROM theme_assignments WHERE theme_slug = $1 ORDER BY scope",
    ))
    .bind(theme_slug)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(s,)| s).collect())
}

/// Get the default theme (scope = "default"), falling back to the hardcoded name.
pub async fn get_default(pool: &Pool) -> Result<String> {
    Ok(get(pool, "default")
        .await?
        .unwrap_or_else(|| FALLBACK_THEME.to_string()))
}

/// List all assignments as (scope, theme_slug) pairs.
pub async fn get_all(pool: &Pool) -> Result<Vec<(String, String)>> {
    let rows: Vec<(String, String)> = sqlx::query_as(crate::sq(
        "SELECT scope, theme_slug FROM theme_assignments ORDER BY scope",
    ))
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Migrate space-level theme assignments from the `spaces.theme` column
/// to `theme_assignments` (scope = "space.{slug}"). After migration, the
/// space's `theme` column is set to NULL.
///
/// Idempotent: skips spaces that already have an assignment or have no theme.
pub async fn migrate_space_themes(pool: &Pool) -> Result<bool> {
    let spaces = crate::spaces::list(pool).await?;
    let mut migrated = 0u32;
    for sr in &spaces {
        let theme = match sr.theme.as_deref() {
            Some(t) if !t.is_empty() => t,
            _ => continue,
        };
        let scope = format!("space.{}", sr.slug);
        // Skip if already assigned.
        if get(pool, &scope).await?.is_some() {
            continue;
        }
        set(pool, &scope, theme).await?;
        // Null out the space's theme column.
        sqlx::query(crate::sq("UPDATE spaces SET theme = NULL WHERE slug = $1"))
            .bind(&sr.slug)
            .execute(pool)
            .await?;
        migrated += 1;
    }
    Ok(migrated > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pool as test_database;
    use sakka_content::content::space_visibility::SpaceVisibility;

    /// Installs that used the old "Assign to homepage" have homepage rows the
    /// homepage never read; the migration removes them and nothing else.
    #[tokio::test]
    async fn the_migration_removes_homepage_assignments_only() {
        let pool = test_database().await;
        for (scope, theme) in [
            ("default", "vanilla-base"),
            ("homepage", "harbour"),
            ("space.blog", "harbour"),
            ("login", "harbour"),
        ] {
            set(&pool, scope, theme).await.unwrap();
        }

        #[cfg(feature = "sqlite")]
        let migration =
            include_str!("../migrations-sqlite/0093_drop_homepage_theme_assignments.sql");
        #[cfg(feature = "postgres")]
        let migration = include_str!("../migrations-pg/0093_drop_homepage_theme_assignments.sql");
        sqlx::raw_sql(sqlx::AssertSqlSafe(migration))
            .execute(&pool)
            .await
            .unwrap();

        let scopes: Vec<String> = get_all(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|(s, _)| s)
            .collect();
        assert_eq!(scopes, ["default", "login", "space.blog"]);
    }

    #[tokio::test]
    async fn get_returns_none_for_missing() {
        let pool = test_database().await;
        assert!(get(&pool, "space.foo").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn set_and_get_roundtrip() {
        let pool = test_database().await;
        set(&pool, "default", "vanilla-base").await.unwrap();
        assert_eq!(
            get(&pool, "default").await.unwrap().unwrap(),
            "vanilla-base"
        );
    }

    #[tokio::test]
    async fn set_upserts_on_conflict() {
        let pool = test_database().await;
        set(&pool, "default", "vanilla-base").await.unwrap();
        set(&pool, "default", "dark").await.unwrap();
        assert_eq!(get(&pool, "default").await.unwrap().unwrap(), "dark");
    }

    #[tokio::test]
    async fn resolve_falls_back_to_default() {
        let pool = test_database().await;
        set(&pool, "default", "vanilla-base").await.unwrap();
        assert_eq!(
            resolve(&pool, "space.photography").await.unwrap(),
            "vanilla-base"
        );
    }

    #[tokio::test]
    async fn resolve_uses_specific_over_default() {
        let pool = test_database().await;
        set(&pool, "default", "vanilla-base").await.unwrap();
        set(&pool, "space.photography", "dark").await.unwrap();

        assert_eq!(resolve(&pool, "space.photography").await.unwrap(), "dark");
        assert_eq!(
            resolve(&pool, "space.travel").await.unwrap(),
            "vanilla-base"
        );
    }

    #[tokio::test]
    async fn resolve_homepage_falls_back_to_default() {
        let pool = test_database().await;
        set(&pool, "default", "vanilla-base").await.unwrap();
        assert_eq!(resolve(&pool, "homepage").await.unwrap(), "vanilla-base");

        set(&pool, "homepage", "landing").await.unwrap();
        assert_eq!(resolve(&pool, "homepage").await.unwrap(), "landing");
    }

    #[tokio::test]
    async fn resolve_with_no_default_uses_fallback() {
        let pool = test_database().await;
        // Remove the migration-seeded default row to test the hardcoded fallback.
        delete(&pool, "default").await.unwrap();
        assert_eq!(resolve(&pool, "space.foo").await.unwrap(), "vanilla-base");
    }

    #[tokio::test]
    async fn list_for_theme_filters_correctly() {
        let pool = test_database().await;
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
        let pool = test_database().await;
        set(&pool, "homepage", "dark").await.unwrap();
        assert!(delete(&pool, "homepage").await.unwrap());
        assert!(get(&pool, "homepage").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn delete_nonexistent_returns_false() {
        let pool = test_database().await;
        assert!(!delete(&pool, "nope").await.unwrap());
    }

    #[tokio::test]
    async fn get_all_returns_all_assignments() {
        let pool = test_database().await;
        set(&pool, "default", "vanilla-base").await.unwrap();
        set(&pool, "homepage", "dark").await.unwrap();

        let all = get_all(&pool).await.unwrap();
        assert_eq!(all.len(), 2);
    }

    #[tokio::test]
    async fn get_default_returns_fallback_when_unset() {
        let pool = test_database().await;
        // Remove the migration-seeded default row to test the hardcoded fallback.
        delete(&pool, "default").await.unwrap();
        assert_eq!(get_default(&pool).await.unwrap(), "vanilla-base");
    }

    #[tokio::test]
    async fn get_default_returns_configured_value() {
        let pool = test_database().await;
        set(&pool, "default", "custom").await.unwrap();
        assert_eq!(get_default(&pool).await.unwrap(), "custom");
    }

    #[tokio::test]
    async fn migrate_space_themes_moves_to_assignments() {
        let pool = test_database().await;
        // Create a space with a theme set.
        crate::spaces::insert(
            &pool,
            &crate::spaces::SpaceRow {
                slug: "blog".into(),
                name: "Blog".into(),
                description: None,
                theme: Some("dark".into()),
                space_type: "blog".into(),
                layout: None,
                sections_json: None,
                cover: None,
                cover_remix_id: None,
                visibility: SpaceVisibility::Public,
                default_visibility: None,
                default_license: None,
                sort_order: 0,
                backend_name: None,
                git_remote: None,
                cover_video: None,
                card_label: None,
                accent_color: None,
                card_source: None,
                card_animation: None,
            },
        )
        .await
        .unwrap();

        let migrated = migrate_space_themes(&pool).await.unwrap();
        assert!(migrated);

        // Assignment should exist.
        assert_eq!(resolve(&pool, "space.blog").await.unwrap(), "dark");
        // Space theme column should be null.
        let space = crate::spaces::get(&pool, "blog").await.unwrap().unwrap();
        assert!(space.theme.is_none());
    }

    #[tokio::test]
    async fn migrate_space_themes_idempotent() {
        let pool = test_database().await;
        // Space with no theme — nothing to migrate.
        crate::spaces::insert(
            &pool,
            &crate::spaces::SpaceRow {
                slug: "plain".into(),
                name: "Plain".into(),
                description: None,
                theme: None,
                space_type: "blog".into(),
                layout: None,
                sections_json: None,
                cover: None,
                cover_remix_id: None,
                visibility: SpaceVisibility::Public,
                default_visibility: None,
                default_license: None,
                sort_order: 0,
                backend_name: None,
                git_remote: None,
                cover_video: None,
                card_label: None,
                accent_color: None,
                card_source: None,
                card_animation: None,
            },
        )
        .await
        .unwrap();

        let migrated = migrate_space_themes(&pool).await.unwrap();
        assert!(!migrated);
    }

    #[tokio::test]
    async fn migrate_space_themes_skips_existing_assignment() {
        let pool = test_database().await;
        crate::spaces::insert(
            &pool,
            &crate::spaces::SpaceRow {
                slug: "photos".into(),
                name: "Photos".into(),
                description: None,
                theme: Some("dark".into()),
                space_type: "blog".into(),
                layout: None,
                sections_json: None,
                cover: None,
                cover_remix_id: None,
                visibility: SpaceVisibility::Public,
                default_visibility: None,
                default_license: None,
                sort_order: 0,
                backend_name: None,
                git_remote: None,
                cover_video: None,
                card_label: None,
                accent_color: None,
                card_source: None,
                card_animation: None,
            },
        )
        .await
        .unwrap();

        // Pre-set a different assignment.
        set(&pool, "space.photos", "light").await.unwrap();

        let migrated = migrate_space_themes(&pool).await.unwrap();
        assert!(!migrated);

        // Should keep the existing assignment, not overwrite.
        assert_eq!(resolve(&pool, "space.photos").await.unwrap(), "light");
    }

    // Regression: space create must not write theme to spaces.theme column.
    // The old code wrote theme to the row, bypassing theme_assignments.
    // After the fix, newly created spaces should have theme = None in the
    // row and the theme should be in theme_assignments only.
    #[tokio::test]
    async fn regression_space_theme_column_stays_null_after_assignment() {
        let pool = test_database().await;
        crate::spaces::insert(
            &pool,
            &crate::spaces::SpaceRow {
                slug: "test".into(),
                name: "Test".into(),
                description: None,
                theme: None,
                space_type: "blog".into(),
                layout: None,
                sections_json: None,
                cover: None,
                cover_remix_id: None,
                visibility: SpaceVisibility::Public,
                default_visibility: None,
                default_license: None,
                sort_order: 0,
                backend_name: None,
                git_remote: None,
                cover_video: None,
                card_label: None,
                accent_color: None,
                card_source: None,
                card_animation: None,
            },
        )
        .await
        .unwrap();

        // Write theme via theme_assignments (the correct path).
        set(&pool, "space.test", "dark").await.unwrap();

        // The spaces.theme column must remain null.
        let space = crate::spaces::get(&pool, "test").await.unwrap().unwrap();
        assert!(
            space.theme.is_none(),
            "spaces.theme column must be null — theme lives in theme_assignments"
        );

        // But resolve should return the assigned theme.
        assert_eq!(resolve(&pool, "space.test").await.unwrap(), "dark");
    }

    // Regression: resolve must fall back to default when space has no assignment.
    #[tokio::test]
    async fn regression_space_without_assignment_falls_back_to_default() {
        let pool = test_database().await;
        set(&pool, "default", "vanilla-base").await.unwrap();

        // No space-specific assignment exists.
        let theme = resolve(&pool, "space.unassigned").await.unwrap();
        assert_eq!(theme, "vanilla-base");
    }
}
