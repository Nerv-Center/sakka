//! Theme-to-scope assignment mapping.
//!
//! Schema: `theme_assignments(scope PK, theme_slug, updated_at)`
//! Scopes: "space.{slug}", "login", "invitation". The site default and the
//! homepage theme are the `site.default_theme` and `site.homepage_theme`
//! settings, never rows here; a scope without a row renders with the site
//! default, which the server resolves (`crate::site_themes` in the engine).

use anyhow::Result;

use super::Pool;

/// The slug of the built-in read-only theme.
pub const BUILTIN_THEME: &str = "vanilla-base";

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

/// Set (upsert) a theme assignment for a scope.
pub async fn set(pool: &Pool, scope: &str, theme_slug: &str) -> Result<()> {
    set_with(pool, scope, theme_slug).await
}

/// Set an assignment inside a caller-owned authorized transaction.
pub(crate) async fn set_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    scope: &str,
    theme_slug: &str,
) -> Result<()> {
    set_with(&mut **tx, scope, theme_slug).await
}

async fn set_with<'e>(
    executor: impl sqlx::Executor<'e, Database = crate::Db>,
    scope: &str,
    theme_slug: &str,
) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    sqlx::query(crate::sq(
        "INSERT INTO theme_assignments (scope, theme_slug, updated_at)
            VALUES ($1, $2, $3)
            ON CONFLICT(scope)
            DO UPDATE SET theme_slug = excluded.theme_slug, updated_at = excluded.updated_at",
    ))
    .bind(scope)
    .bind(theme_slug)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}

/// Delete a scope assignment (the scope then renders with the site default).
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

/// List all assignments as (scope, theme_slug) pairs.
pub async fn get_all(pool: &Pool) -> Result<Vec<(String, String)>> {
    let rows: Vec<(String, String)> = sqlx::query_as(crate::sq(
        "SELECT scope, theme_slug FROM theme_assignments ORDER BY scope",
    ))
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Instance inventory omits private scopes outside the caller's memberships.
pub async fn get_all_visible(pool: &Pool, actor: i64) -> Result<Vec<(String, String)>> {
    let sql = format!(
        "SELECT a.scope,a.theme_slug FROM theme_assignments a
         WHERE a.scope NOT LIKE 'space.%' OR {} ORDER BY a.scope",
        crate::reach::space("$1", "substr(a.scope, 7)")
    );
    Ok(sqlx::query_as(crate::sq(&sql))
        .bind(actor)
        .fetch_all(pool)
        .await?)
}

/// Themes `actor` may not learn about: every scope they are assigned to is a
/// space `actor` may not read. `None` is an anonymous caller. A theme with no
/// assignment is not listed.
pub async fn hidden_themes(pool: &Pool, actor: Option<i64>) -> Result<Vec<String>> {
    let sql = format!(
        "SELECT a.theme_slug FROM theme_assignments a GROUP BY a.theme_slug
         HAVING SUM(CASE WHEN a.scope LIKE 'space.%' AND NOT {} THEN 0 ELSE 1 END) = 0",
        crate::reach::space("$1", "substr(a.scope, 7)")
    );
    Ok(sqlx::query_scalar(crate::sq(&sql))
        .bind(actor)
        .fetch_all(pool)
        .await?)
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

    /// A homepage row was read for the homepage's background, decorations and
    /// addons, so it records the owner's choice: the migration moves it into
    /// site.homepage_theme unless the setting holds a choice of its own.
    #[tokio::test]
    async fn the_migration_moves_the_homepage_row_into_the_setting() {
        use crate::settings::{HOMEPAGE_THEME, get as setting};

        #[cfg(feature = "sqlite")]
        let migration =
            include_str!("../migrations-sqlite/0093_drop_homepage_theme_assignments.sql");
        #[cfg(feature = "postgres")]
        let migration = include_str!("../migrations-pg/0093_drop_homepage_theme_assignments.sql");

        /// Set up the homepage row (written at `row_at`) and the setting, run the
        /// migration, and return the setting afterwards.
        async fn run(
            migration: &str,
            row_at: i64,
            setting_row: Option<(&str, i64)>,
        ) -> Option<String> {
            let pool = test_database().await;
            sqlx::query(crate::sq("DELETE FROM settings WHERE key = $1"))
                .bind(HOMEPAGE_THEME)
                .execute(&pool)
                .await
                .unwrap();
            if let Some((value, at)) = setting_row {
                sqlx::query(crate::sq(
                    "INSERT INTO settings (key, value, updated_at) VALUES ($1, $2, $3)",
                ))
                .bind(HOMEPAGE_THEME)
                .bind(value)
                .bind(at)
                .execute(&pool)
                .await
                .unwrap();
            }
            sqlx::query(crate::sq(
                "INSERT INTO theme_assignments (scope, theme_slug, updated_at) VALUES ('homepage', 'harbour', $1)",
            ))
            .bind(row_at)
            .execute(&pool)
            .await
            .unwrap();
            set(&pool, "space.blog", "harbour").await.unwrap();
            sqlx::raw_sql(sqlx::AssertSqlSafe(migration.to_string()))
                .execute(&pool)
                .await
                .unwrap();
            assert!(
                get(&pool, "homepage").await.unwrap().is_none(),
                "the row goes"
            );
            assert_eq!(
                get(&pool, "space.blog").await.unwrap().as_deref(),
                Some("harbour")
            );
            setting(&pool, HOMEPAGE_THEME).await.unwrap()
        }

        // A homepage theme setting wins.
        assert_eq!(
            run(migration, 200, Some(("terminal", 100)))
                .await
                .as_deref(),
            Some("terminal")
        );
        // No setting: the assigned theme becomes the setting.
        assert_eq!(run(migration, 200, None).await.as_deref(), Some("harbour"));
        // An empty setting older than the row: the row was the later choice.
        assert_eq!(
            run(migration, 200, Some(("", 100))).await.as_deref(),
            Some("harbour")
        );
        // An empty setting newer than the row: the owner cleared the homepage
        // theme after the row was written (a row 0042 copied from the setting,
        // or an assignment made before the clear), so the row is not revived.
        assert_eq!(
            run(migration, 100, Some(("", 200))).await.as_deref(),
            Some("")
        );
    }

    /// The default row and the site.default_theme setting were two stores for
    /// the site default. The migration keeps the setting when it is set and
    /// otherwise moves the row's theme into it; the row goes either way.
    #[tokio::test]
    async fn the_migration_moves_the_default_row_into_the_setting() {
        use crate::settings::{SITE_DEFAULT_THEME, get as setting, set as set_setting};

        #[cfg(feature = "sqlite")]
        let migration = include_str!("../migrations-sqlite/0094_site_default_theme_setting.sql");
        #[cfg(feature = "postgres")]
        let migration = include_str!("../migrations-pg/0094_site_default_theme_setting.sql");
        let migrate = |pool: crate::Pool| async move {
            sqlx::raw_sql(sqlx::AssertSqlSafe(migration))
                .execute(&pool)
                .await
                .unwrap();
        };

        // The setting is set: it wins and the row goes.
        let pool = test_database().await;
        set_setting(&pool, SITE_DEFAULT_THEME, "editorial")
            .await
            .unwrap();
        set(&pool, "default", "terminal").await.unwrap();
        set(&pool, "space.blog", "terminal").await.unwrap();
        migrate(pool.clone()).await;
        assert_eq!(
            setting(&pool, SITE_DEFAULT_THEME).await.unwrap().as_deref(),
            Some("editorial")
        );
        assert!(get(&pool, "default").await.unwrap().is_none());
        assert_eq!(
            get(&pool, "space.blog").await.unwrap().as_deref(),
            Some("terminal")
        );

        // The setting is unset or empty: the row's theme moves into it.
        for unset in [None, Some("")] {
            let pool = test_database().await;
            crate::settings::delete(&pool, SITE_DEFAULT_THEME)
                .await
                .unwrap();
            if let Some(value) = unset {
                set_setting(&pool, SITE_DEFAULT_THEME, value).await.unwrap();
            }
            set(&pool, "default", "terminal").await.unwrap();
            migrate(pool.clone()).await;
            assert_eq!(
                setting(&pool, SITE_DEFAULT_THEME).await.unwrap().as_deref(),
                Some("terminal"),
                "{unset:?}"
            );
            assert!(get(&pool, "default").await.unwrap().is_none());
        }

        // The seeded built-in row records no choice: the setting stays unset,
        // so sakka.toml's default_theme still applies.
        let pool = test_database().await;
        crate::settings::delete(&pool, SITE_DEFAULT_THEME)
            .await
            .unwrap();
        set(&pool, "default", "vanilla-base").await.unwrap();
        migrate(pool.clone()).await;
        assert!(setting(&pool, SITE_DEFAULT_THEME).await.unwrap().is_none());
        assert!(get(&pool, "default").await.unwrap().is_none());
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
    async fn get_reads_each_scope_on_its_own() {
        let pool = test_database().await;
        set(&pool, "space.photography", "dark").await.unwrap();

        assert_eq!(
            get(&pool, "space.photography").await.unwrap().unwrap(),
            "dark"
        );
        assert!(get(&pool, "space.travel").await.unwrap().is_none());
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
        assert_eq!(get(&pool, "space.blog").await.unwrap().unwrap(), "dark");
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
        assert_eq!(get(&pool, "space.photos").await.unwrap().unwrap(), "light");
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
        assert_eq!(get(&pool, "space.test").await.unwrap().unwrap(), "dark");
    }

    // Regression: resolve must fall back to default when space has no assignment.
}
