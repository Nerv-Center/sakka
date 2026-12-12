//! PostgreSQL firewall initialization with an independent migration history.
//! An explicit firewall URL retains its existing schema; the content URL
//! fallback uses a dedicated schema in the same database.

use std::{path::Path, str::FromStr, time::Duration};

use anyhow::Result;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

use crate::Pool;

pub async fn init(_project_dir: &Path) -> Result<Pool> {
    let (url, schema) = match std::env::var("FIREWALL_DATABASE_URL") {
        Ok(url) => (url, None),
        Err(_) => (
            std::env::var("DATABASE_URL").map_err(|_| {
                anyhow::anyhow!("FIREWALL_DATABASE_URL or DATABASE_URL must be set")
            })?,
            Some("sakka_firewall"),
        ),
    };
    connect(PgConnectOptions::from_str(&url)?, schema).await
}

async fn connect(options: PgConnectOptions, schema: Option<&str>) -> Result<Pool> {
    // Quote an identifier rather than interpolate a search-path expression.
    // Each connection gets the same schema, including replacements in the pool.
    let schema = schema.map(|name| format!("\"{}\"", name.replace('"', "\"\"")));
    let options = match &schema {
        Some(schema) => options.options([("search_path", schema)]),
        None => options,
    };
    let pool = PgPoolOptions::new()
        .max_connections(4)
        .min_connections(1)
        .acquire_timeout(Duration::from_secs(3))
        .idle_timeout(Duration::from_secs(600))
        .connect_with(options)
        .await?;
    if let Some(schema) = schema {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE SCHEMA IF NOT EXISTS {schema}"
        )))
        .execute(&pool)
        .await?;
    }
    sqlx::migrate!("./firewall-migrations-pg")
        .run(&pool)
        .await?;
    Ok(pool)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{firewall, test_support};

    async fn applied_versions(pool: &Pool) -> Vec<i64> {
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
            .fetch_all(pool)
            .await
            .unwrap()
    }

    fn source_versions(migrations: &sqlx::migrate::Migrator) -> Vec<i64> {
        migrations.iter().map(|m| m.version).collect()
    }

    #[tokio::test]
    async fn shared_database_keeps_migration_histories_separate_on_restart() {
        let main = test_support::pool().await;
        let options = (*main.connect_options()).clone();
        let schema = format!("owned_test_{}", uuid::Uuid::new_v4().simple());
        // Connections to a fixture schema carry its name, so other tests
        // never take it for one left behind.
        let options = options.application_name(&schema);
        let firewall = connect(options.clone(), Some(&schema)).await.unwrap();
        let mut writer = test_support::rule_writer(&main).await;
        firewall::allow_add(&mut writer, &firewall, "192.0.2.1", "persisted")
            .await
            .unwrap();
        writer.commit().await.unwrap();
        // The restarted pool opens before the first closes, so the schema,
        // which carries no fixture creation time, never lacks a session.
        let reopened = connect(options, Some(&schema)).await.unwrap();
        firewall.close().await;
        assert!(
            firewall::allow_contains(&reopened, "192.0.2.1")
                .await
                .unwrap()
        );
        let content_migrations = applied_versions(&main).await;
        let firewall_migrations = applied_versions(&reopened).await;
        assert_eq!(
            content_migrations,
            source_versions(&sqlx::migrate!("./migrations-pg"))
        );
        assert_eq!(
            firewall_migrations,
            source_versions(&sqlx::migrate!("./firewall-migrations-pg"))
        );
        assert_ne!(content_migrations, firewall_migrations);
        test_support::cleanup(reopened).await;
        test_support::cleanup(main).await;
    }

    #[tokio::test]
    async fn explicit_firewall_database_upgrades_existing_rules_in_place() {
        let mut migrations = sqlx::migrate!("./firewall-migrations-pg");
        migrations.migrations = migrations
            .iter()
            .filter(|m| m.version < 5)
            .cloned()
            .collect::<Vec<_>>()
            .into();
        let legacy = test_support::postgres_pool(migrations).await;
        let options = (*legacy.connect_options()).clone();
        sqlx::query("INSERT INTO allowlist(ip,note) VALUES('198.51.100.1','retained')")
            .execute(&legacy)
            .await
            .unwrap();
        let _hold = test_support::hold_fixture(&legacy).await;
        legacy.close().await;
        let upgraded = connect(options, None).await.unwrap();
        let entries = firewall::allow_list_paginated(&upgraded, 10, 0)
            .await
            .unwrap();
        assert_eq!(entries[0].note, "retained");
        test_support::cleanup(upgraded).await;
    }
}
