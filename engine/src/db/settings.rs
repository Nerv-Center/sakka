// Runtime settings CRUD not yet wired to API handlers; reserved for Phase 8 multi-user.
#![allow(dead_code)]

use std::collections::HashMap;

use anyhow::{Context, Result};
use sqlx::SqlitePool;

pub const REGISTRATION_OPEN: &str = "registration_open";
pub const DEFAULT_ROLE:       &str = "default_role";
pub const INVITE_TTL_HOURS:   &str = "invite_ttl_hours";

pub async fn get(pool: &SqlitePool, key: &str) -> Result<Option<String>> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT value FROM settings WHERE key = ?")
            .bind(key)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|(v,)| v))
}

pub async fn set(pool: &SqlitePool, key: &str, value: &str) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(
        "INSERT INTO settings (key, value, updated_at) VALUES (?, ?, ?)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    )
    .bind(key)
    .bind(value)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_all(pool: &SqlitePool) -> Result<HashMap<String, String>> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT key, value FROM settings ORDER BY key ASC")
            .fetch_all(pool)
            .await?;
    Ok(rows.into_iter().collect())
}

// --- Typed helpers ---

pub async fn registration_open(pool: &SqlitePool) -> Result<bool> {
    let val = get(pool, REGISTRATION_OPEN)
        .await?
        .unwrap_or_else(|| "false".to_string());
    Ok(val.trim() == "true")
}

pub async fn default_role(pool: &SqlitePool) -> Result<String> {
    Ok(get(pool, DEFAULT_ROLE)
        .await?
        .unwrap_or_else(|| "author".to_string()))
}

pub async fn invite_ttl_hours(pool: &SqlitePool) -> Result<u64> {
    let val = get(pool, INVITE_TTL_HOURS)
        .await?
        .unwrap_or_else(|| "72".to_string());
    val.trim()
        .parse::<u64>()
        .with_context(|| format!("invalid invite_ttl_hours value: {val:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::init_in_memory;

    #[tokio::test]
    async fn test_get_unknown_key_returns_none() {
        let pool = init_in_memory().await.unwrap();
        assert!(get(&pool, "nonexistent_key").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_set_and_get_round_trip() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, "custom_key", "hello world").await.unwrap();
        let val = get(&pool, "custom_key").await.unwrap().expect("must exist");
        assert_eq!(val, "hello world");
    }

    #[tokio::test]
    async fn test_set_overwrites_existing_value() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, REGISTRATION_OPEN, "false").await.unwrap();
        set(&pool, REGISTRATION_OPEN, "true").await.unwrap();
        let val = get(&pool, REGISTRATION_OPEN).await.unwrap().unwrap();
        assert_eq!(val, "true");
    }

    #[tokio::test]
    async fn test_get_all_contains_seeded_defaults() {
        let pool = init_in_memory().await.unwrap();
        let all = get_all(&pool).await.unwrap();
        assert_eq!(all.get(REGISTRATION_OPEN).map(|s| s.as_str()), Some("false"));
        assert_eq!(all.get(DEFAULT_ROLE).map(|s| s.as_str()), Some("author"));
        assert_eq!(all.get(INVITE_TTL_HOURS).map(|s| s.as_str()), Some("72"));
    }

    #[tokio::test]
    async fn test_registration_open_parses_false() {
        let pool = init_in_memory().await.unwrap();
        assert!(!registration_open(&pool).await.unwrap());
    }

    #[tokio::test]
    async fn test_registration_open_parses_true() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, REGISTRATION_OPEN, "true").await.unwrap();
        assert!(registration_open(&pool).await.unwrap());
    }

    #[tokio::test]
    async fn test_invite_ttl_hours_parses_u64() {
        let pool = init_in_memory().await.unwrap();
        assert_eq!(invite_ttl_hours(&pool).await.unwrap(), 72);
    }

    #[tokio::test]
    async fn test_invite_ttl_hours_custom_value() {
        let pool = init_in_memory().await.unwrap();
        set(&pool, INVITE_TTL_HOURS, "168").await.unwrap();
        assert_eq!(invite_ttl_hours(&pool).await.unwrap(), 168);
    }

    #[tokio::test]
    async fn test_sql_injection_in_key() {
        let pool = init_in_memory().await.unwrap();
        let injection = "'; DROP TABLE settings; --";
        set(&pool, injection, "value").await.unwrap();
        // Table must survive.
        let val = get(&pool, injection).await.unwrap().expect("must find injected key");
        assert_eq!(val, "value");
        // Other keys must be unaffected.
        assert!(get(&pool, REGISTRATION_OPEN).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn test_sql_injection_in_value() {
        let pool = init_in_memory().await.unwrap();
        let injection = "'; DROP TABLE settings; --";
        set(&pool, "test_key", injection).await.unwrap();
        let val = get(&pool, "test_key").await.unwrap().expect("must exist");
        assert_eq!(val, injection);
    }
}
