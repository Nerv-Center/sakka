//! Per-theme configuration storage.
//!
//! Schema: `theme_configs(theme_slug, scope, key, config JSON, updated_at)`
//! - scope groups related config (e.g. "component", "portal")
//! - key identifies the specific item within the scope
//! - config is a JSON blob with all fields for that item
//!
//! A missing row means "use the code default" — no sentinel rows are stored.

mod palette;
pub use palette::get_palette_overrides;

use anyhow::Result;
use serde_json::Value;

use super::{Pool, q};

/// Get a single config blob for a theme/scope/key.
/// Returns `None` if no override exists (caller should use code default).
pub async fn get(pool: &Pool, theme: &str, scope: &str, key: &str) -> Result<Option<Value>> {
    let row: Option<(String,)> = sqlx::query_as(crate::sq(
        "SELECT config FROM theme_configs WHERE theme_slug = $1 AND scope = $2 AND key = $3",
    ))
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
    let rows: Vec<(String, String)> = sqlx::query_as(crate::sq(
        "SELECT key, config FROM theme_configs WHERE theme_slug = $1 AND scope = $2 ORDER BY key",
    ))
    .bind(theme)
    .bind(scope)
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .map(|(k, json_str)| Ok((k, serde_json::from_str(&json_str)?)))
        .collect()
}

/// Batch-load config blobs for a fixed `key` across many `(theme, scope)`
/// pairs.  Returns a map from `(theme, scope)` to its decoded config for every
/// pair that has a stored override; pairs without a row are simply absent.
/// Replaces an N-query loop (`get` per scope) with one query per chunk — used
/// by per-scope appearance resolution during static-site bakes.
pub async fn get_many_for_key(
    pool: &Pool,
    key: &str,
    theme_scopes: &[(String, String)],
) -> Result<std::collections::HashMap<(String, String), Value>> {
    let mut out: std::collections::HashMap<(String, String), Value> =
        std::collections::HashMap::new();
    if theme_scopes.is_empty() {
        return Ok(out);
    }
    for chunk in theme_scopes.chunks(300) {
        // `$1` is the key; each pair contributes two more binds.  Chunking keeps
        // the bind count under SQLite's default 999-variable ceiling.
        let mut clauses = Vec::with_capacity(chunk.len());
        let mut n = 1;
        for _ in chunk {
            clauses.push(format!("(theme_slug = ${} AND scope = ${})", n + 1, n + 2));
            n += 2;
        }
        let raw = format!(
            "SELECT theme_slug, scope, config FROM theme_configs WHERE key = $1 AND ({})",
            clauses.join(" OR "),
        );
        let sql = q(&raw);
        let mut query = sqlx::query_as::<_, (String, String, String)>(sqlx::AssertSqlSafe(sql));
        query = query.bind(key);
        for (theme, scope) in chunk {
            query = query.bind(theme).bind(scope);
        }
        for (theme, scope, json_str) in query.fetch_all(pool).await? {
            out.insert((theme, scope), serde_json::from_str(&json_str)?);
        }
    }
    Ok(out)
}

/// Every config entry in `scope` across all themes, as `(theme, key, config)`,
/// ordered by theme then key. One query for what the build needs per theme.
pub async fn get_all_in_scope(pool: &Pool, scope: &str) -> Result<Vec<(String, String, Value)>> {
    let rows: Vec<(String, String, String)> = sqlx::query_as(crate::sq(
        "SELECT theme_slug, key, config FROM theme_configs WHERE scope = $1 ORDER BY theme_slug, key",
    ))
    .bind(scope)
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .map(|(theme, key, json)| Ok((theme, key, serde_json::from_str(&json)?)))
        .collect()
}

/// Set (upsert) a config blob for a theme/scope/key.
pub async fn set(pool: &Pool, theme: &str, scope: &str, key: &str, config: &Value) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    let json_str = serde_json::to_string(config)?;
    sqlx::query(crate::sq(
        "INSERT INTO theme_configs (theme_slug, scope, key, config, updated_at)
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT(theme_slug, scope, key)
            DO UPDATE SET config = excluded.config, updated_at = excluded.updated_at",
    ))
    .bind(theme)
    .bind(scope)
    .bind(key)
    .bind(&json_str)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// One stored config of a theme: `(scope, key, config)`.
pub type ThemeConfigRow = (String, String, Value);

/// Replace every config entry of `theme` (all scopes) with `rows`, in one write
/// transaction, so the theme ends up with exactly `rows` and never with a mix.
pub async fn replace_theme(pool: &Pool, theme: &str, rows: &[ThemeConfigRow]) -> Result<()> {
    let mut tx = crate::begin_write(pool).await?;
    replace_theme_in(&mut tx, theme, rows).await?;
    tx.commit().await?;
    Ok(())
}

/// Replace a theme's settings inside an existing authorized write transaction.
pub(crate) async fn replace_theme_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    theme: &str,
    rows: &[ThemeConfigRow],
) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    sqlx::query(crate::sq("DELETE FROM theme_configs WHERE theme_slug = $1"))
        .bind(theme)
        .execute(&mut **tx)
        .await?;
    for (scope, key, config) in rows {
        sqlx::query(crate::sq(
            "INSERT INTO theme_configs (theme_slug, scope, key, config, updated_at)
                VALUES ($1, $2, $3, $4, $5)",
        ))
        .bind(theme)
        .bind(scope)
        .bind(key)
        .bind(serde_json::to_string(config)?)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Make `to`'s config entries (all scopes) a copy of `from`'s, replacing any
/// `to` already had. Returns the number of entries copied.
pub async fn copy_theme(pool: &Pool, from: &str, to: &str) -> Result<u64> {
    let mut tx = crate::begin_write(pool).await?;
    let count = copy_theme_in(&mut tx, from, to).await?;
    tx.commit().await?;
    Ok(count)
}

/// Copy source settings to a theme within the caller's write transaction.
pub(crate) async fn copy_theme_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    from: &str,
    to: &str,
) -> Result<u64> {
    let encoded: Vec<(String, String, String)> = sqlx::query_as(crate::sq(
        "SELECT scope, key, config FROM theme_configs WHERE theme_slug = $1 ORDER BY scope, key",
    ))
    .bind(from)
    .fetch_all(&mut **tx)
    .await?;
    let rows: Vec<ThemeConfigRow> = encoded
        .into_iter()
        .map(|(scope, key, json)| Ok((scope, key, serde_json::from_str(&json)?)))
        .collect::<Result<_>>()?;
    replace_theme_in(tx, to, &rows).await?;
    Ok(rows.len() as u64)
}

/// Delete a single config entry.
pub async fn delete(pool: &Pool, theme: &str, scope: &str, key: &str) -> Result<bool> {
    let result = sqlx::query(crate::sq(
        "DELETE FROM theme_configs WHERE theme_slug = $1 AND scope = $2 AND key = $3",
    ))
    .bind(theme)
    .bind(scope)
    .bind(key)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

/// Delete all config entries for a theme (all scopes).
pub async fn delete_theme(pool: &Pool, theme: &str) -> Result<u64> {
    let result = sqlx::query(crate::sq("DELETE FROM theme_configs WHERE theme_slug = $1"))
        .bind(theme)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

/// Every config entry of a theme (all scopes), ordered by scope then key.
pub async fn get_all(pool: &Pool, theme: &str) -> Result<Vec<ThemeConfigRow>> {
    let rows: Vec<(String, String, String)> = sqlx::query_as(crate::sq(
        "SELECT scope, key, config FROM theme_configs WHERE theme_slug = $1 ORDER BY scope, key",
    ))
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
    use crate::test_support::pool as test_database;

    #[tokio::test]
    async fn get_returns_none_for_missing() {
        let pool = test_database().await;
        let result = get(&pool, "mytheme", "component", "spoiler").await.unwrap();
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn set_and_get_roundtrip() {
        let pool = test_database().await;
        let config = serde_json::json!({"blur_amount": "10", "placeholder_bg": "#333"});
        set(&pool, "mytheme", "component", "spoiler", &config)
            .await
            .unwrap();

        let result = get(&pool, "mytheme", "component", "spoiler")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(result["blur_amount"], "10");
        assert_eq!(result["placeholder_bg"], "#333");
    }

    #[tokio::test]
    async fn set_overwrites_existing() {
        let pool = test_database().await;
        let v1 = serde_json::json!({"shape": "sharp"});
        set(&pool, "mytheme", "component", "cards", &v1)
            .await
            .unwrap();

        let v2 = serde_json::json!({"shape": "rounded"});
        set(&pool, "mytheme", "component", "cards", &v2)
            .await
            .unwrap();

        let result = get(&pool, "mytheme", "component", "cards")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(result["shape"], "rounded");
    }

    #[tokio::test]
    async fn get_scope_returns_all_keys() {
        let pool = test_database().await;
        set(
            &pool,
            "t",
            "component",
            "spoiler",
            &serde_json::json!({"a": "1"}),
        )
        .await
        .unwrap();
        set(
            &pool,
            "t",
            "component",
            "cards",
            &serde_json::json!({"b": "2"}),
        )
        .await
        .unwrap();
        set(&pool, "t", "portal", "sections", &serde_json::json!([1, 2]))
            .await
            .unwrap();

        let components = get_scope(&pool, "t", "component").await.unwrap();
        assert_eq!(components.len(), 2);

        let portal = get_scope(&pool, "t", "portal").await.unwrap();
        assert_eq!(portal.len(), 1);
    }

    #[tokio::test]
    async fn different_themes_are_independent() {
        let pool = test_database().await;
        set(
            &pool,
            "dark",
            "component",
            "spoiler",
            &serde_json::json!({"blur": "20"}),
        )
        .await
        .unwrap();
        set(
            &pool,
            "light",
            "component",
            "spoiler",
            &serde_json::json!({"blur": "5"}),
        )
        .await
        .unwrap();

        let dark = get(&pool, "dark", "component", "spoiler")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(dark["blur"], "20");
        let light = get(&pool, "light", "component", "spoiler")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(light["blur"], "5");
    }

    #[tokio::test]
    async fn copy_theme_duplicates_all_scopes() {
        let pool = test_database().await;
        set(
            &pool,
            "src",
            "component",
            "spoiler",
            &serde_json::json!({"x": "1"}),
        )
        .await
        .unwrap();
        set(
            &pool,
            "src",
            "portal",
            "sections",
            &serde_json::json!([{"type": "hero"}]),
        )
        .await
        .unwrap();

        let count = copy_theme(&pool, "src", "dst").await.unwrap();
        assert_eq!(count, 2);

        let s = get(&pool, "dst", "component", "spoiler")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(s["x"], "1");
        let p = get(&pool, "dst", "portal", "sections")
            .await
            .unwrap()
            .unwrap();
        assert!(p.is_array());
    }

    /// A copy starts from exactly the source's settings: rows left under the
    /// target slug (a deleted theme of the same name) don't survive it.
    #[tokio::test]
    async fn copy_theme_replaces_rows_already_under_the_target() {
        let pool = test_database().await;
        let accent = serde_json::json!({"color.accent": "#0f766e"});
        set(&pool, "src", "default", "tokens", &accent)
            .await
            .unwrap();
        let stale = serde_json::json!({"x": "stale"});
        set(&pool, "dst", "component", "spoiler", &stale)
            .await
            .unwrap();

        copy_theme(&pool, "src", "dst").await.unwrap();

        assert_eq!(
            get_all(&pool, "dst").await.unwrap(),
            vec![("default".to_string(), "tokens".to_string(), accent)]
        );
    }

    #[tokio::test]
    async fn get_all_in_scope_reads_one_scope_of_every_theme() {
        let pool = test_database().await;
        let cards = serde_json::json!({"depth": "elevated"});
        let shape = serde_json::json!({"preset": "sharp"});
        set(&pool, "a", "component", "cards", &cards).await.unwrap();
        set(&pool, "b", "component", "shape", &shape).await.unwrap();
        set(&pool, "a", "default", "tokens", &serde_json::json!({}))
            .await
            .unwrap();

        // Migrations seed rows of their own; look at the themes made here.
        let rows: Vec<_> = get_all_in_scope(&pool, "component")
            .await
            .unwrap()
            .into_iter()
            .filter(|(theme, _, _)| theme == "a" || theme == "b")
            .collect();

        assert_eq!(
            rows,
            vec![
                ("a".to_string(), "cards".to_string(), cards),
                ("b".to_string(), "shape".to_string(), shape),
            ]
        );
    }

    #[tokio::test]
    async fn delete_removes_entry() {
        let pool = test_database().await;
        set(
            &pool,
            "t",
            "component",
            "spoiler",
            &serde_json::json!({"a": "1"}),
        )
        .await
        .unwrap();
        assert!(delete(&pool, "t", "component", "spoiler").await.unwrap());
        assert!(
            get(&pool, "t", "component", "spoiler")
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn delete_nonexistent_returns_false() {
        let pool = test_database().await;
        assert!(!delete(&pool, "t", "component", "nope").await.unwrap());
    }

    #[tokio::test]
    async fn delete_theme_removes_all() {
        let pool = test_database().await;
        set(
            &pool,
            "t",
            "component",
            "spoiler",
            &serde_json::json!({"a": "1"}),
        )
        .await
        .unwrap();
        set(&pool, "t", "portal", "sections", &serde_json::json!([]))
            .await
            .unwrap();
        let count = delete_theme(&pool, "t").await.unwrap();
        assert_eq!(count, 2);
        assert!(get_scope(&pool, "t", "component").await.unwrap().is_empty());
    }

    /// The batched per-key lookup must agree with N individual `get` calls:
    /// every stored `(theme, scope)` pair for the requested key is returned,
    /// pairs without a row or under a different key are omitted.  Locks the
    /// contract that replaces the per-scope N+1 in appearance resolution.
    #[tokio::test]
    async fn get_many_for_key_matches_per_pair_get() {
        let pool = test_database().await;
        let bg_default = serde_json::json!({"effect": "aurora"});
        let bg_space = serde_json::json!({"effect": "stars"});
        let bg_light = serde_json::json!({"effect": "none"});
        set(&pool, "dark", "default", "background", &bg_default)
            .await
            .unwrap();
        set(&pool, "dark", "space.docs", "background", &bg_space)
            .await
            .unwrap();
        set(&pool, "light", "default", "background", &bg_light)
            .await
            .unwrap();
        // Noise: a different key on the same pair must not leak in.
        set(
            &pool,
            "dark",
            "default",
            "decoration",
            &serde_json::json!([{"x": 1}]),
        )
        .await
        .unwrap();

        let pairs = vec![
            ("dark".to_string(), "default".to_string()),
            ("dark".to_string(), "space.docs".to_string()),
            ("light".to_string(), "default".to_string()),
            ("dark".to_string(), "space.missing".to_string()),
        ];
        let map = get_many_for_key(&pool, "background", &pairs).await.unwrap();

        assert_eq!(map.len(), 3, "three stored background overrides");
        assert_eq!(
            map.get(&("dark".into(), "default".into())).unwrap()["effect"],
            "aurora"
        );
        assert_eq!(
            map.get(&("dark".into(), "space.docs".into())).unwrap()["effect"],
            "stars"
        );
        assert_eq!(
            map.get(&("light".into(), "default".into())).unwrap()["effect"],
            "none"
        );
        assert!(!map.contains_key(&("dark".into(), "space.missing".into())));

        // Equivalence with the per-pair `get` for this key.
        for (theme, scope) in &pairs {
            let single = get(&pool, theme, scope, "background").await.unwrap();
            assert_eq!(map.get(&(theme.clone(), scope.clone())).cloned(), single);
        }
    }

    #[tokio::test]
    async fn get_many_for_key_empty_input() {
        let pool = test_database().await;
        assert!(
            get_many_for_key(&pool, "background", &[])
                .await
                .unwrap()
                .is_empty()
        );
    }
}
