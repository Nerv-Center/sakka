//! Bounded, batched default token overrides for palette metadata.
//! Invalid rows remain distinguishable from absent overrides.

use crate::{Pool, q};
use serde_json::Value;
use std::collections::HashMap;

/// Read default token overrides without returning oversized database strings.
/// Invalid or oversized rows map to null; the caller must treat them as unavailable.
pub async fn get_palette_overrides(
    pool: &Pool,
    themes: &[String],
) -> anyhow::Result<HashMap<String, Value>> {
    let mut out = HashMap::new();
    for chunk in themes.chunks(300) {
        let binds = (1..=chunk.len())
            .map(|i| format!("${i}"))
            .collect::<Vec<_>>()
            .join(",");
        // SQL length counts characters on both SQLite and PostgreSQL, so the
        // returned UTF-8 string is bounded to at most 256 KiB before decoding.
        let sql = q(&format!(
            "SELECT theme_slug, CASE WHEN length(config) <= 65536 THEN config ELSE 'null' END FROM theme_configs WHERE scope = 'default' AND key = 'tokens' AND theme_slug IN ({binds})"
        ));
        let mut query = sqlx::query_as::<_, (String, String)>(sqlx::AssertSqlSafe(sql));
        for theme in chunk {
            query = query.bind(theme);
        }
        for (theme, raw) in query.fetch_all(pool).await? {
            let value = if raw.len() > 65536 {
                Value::Null
            } else {
                serde_json::from_str(&raw).unwrap_or(Value::Null)
            };
            out.insert(theme, value);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{test_support::pool as test_database, theme_configs::set};

    #[tokio::test]
    async fn batches_more_than_300_themes_and_isolates_scope_and_key() {
        let pool = test_database().await;
        let themes: Vec<_> = (0..310).map(|i| format!("theme-{i}")).collect();
        for theme in &themes {
            set(
                &pool,
                theme,
                "default",
                "tokens",
                &serde_json::json!({"color.accent":"red"}),
            )
            .await
            .unwrap();
        }
        set(
            &pool,
            "theme-0",
            "space",
            "tokens",
            &serde_json::json!({"color.accent":"blue"}),
        )
        .await
        .unwrap();
        set(
            &pool,
            "theme-0",
            "default",
            "tokens-dark",
            &serde_json::json!({"color.accent":"green"}),
        )
        .await
        .unwrap();
        let result = get_palette_overrides(&pool, &themes).await.unwrap();
        assert_eq!(result.len(), 310);
        assert_eq!(result["theme-0"]["color.accent"], "red");
        assert!(get_palette_overrides(&pool, &[]).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn oversized_or_invalid_rows_do_not_poison_other_palettes() {
        let pool = test_database().await;
        set(
            &pool,
            "huge",
            "default",
            "tokens",
            &serde_json::json!("x".repeat(70000)),
        )
        .await
        .unwrap();
        set(
            &pool,
            "wide",
            "default",
            "tokens",
            &serde_json::json!("😀".repeat(20000)),
        )
        .await
        .unwrap();
        set(
            &pool,
            "valid",
            "default",
            "tokens",
            &serde_json::json!({"color.accent":"red"}),
        )
        .await
        .unwrap();
        let themes = ["huge", "wide", "valid", "missing"].map(str::to_owned);
        let result = get_palette_overrides(&pool, &themes).await.unwrap();
        assert!(result["huge"].is_null());
        assert!(result["wide"].is_null());
        assert_eq!(result["valid"]["color.accent"], "red");
        assert!(!result.contains_key("missing"));
    }
}
