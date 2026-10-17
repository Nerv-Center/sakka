//! Fallible build settings; missing values retain defaults, failed reads and writes are errors.

use crate::{Pool, settings as s};
use anyhow::Result;
use std::collections::HashMap;

pub(super) const DEFAULT_HOME_SECTIONS: &str = r#"[{"type":"spaces"}]"#;

pub async fn layout_overrides(pool: &Pool) -> Result<s::LayoutOverrides> {
    let int = |v: Option<String>| v.and_then(|s| s.parse::<i64>().ok());
    let boolean = |v: Option<String>| v.map(|s| s.trim() == "true");
    Ok(s::LayoutOverrides {
        max_width: int(s::get(pool, s::LAYOUT_MAX_WIDTH).await?),
        sticky_nav: boolean(s::get(pool, s::LAYOUT_STICKY_NAV).await?),
        grid_min_width: int(s::get(pool, s::LAYOUT_GRID_MIN_WIDTH).await?),
        grid_max_columns: int(s::get(pool, s::LAYOUT_GRID_MAX_COLUMNS).await?),
        post_follows_page: boolean(s::get(pool, s::LAYOUT_POST_FOLLOWS_PAGE).await?),
        post_width: int(s::get(pool, s::LAYOUT_POST_WIDTH).await?),
        toc: s::get(pool, s::LAYOUT_TOC).await?,
        show_tags: boolean(s::get(pool, s::LAYOUT_SHOW_TAGS).await?),
        show_date: boolean(s::get(pool, s::LAYOUT_SHOW_DATE).await?),
        show_author: boolean(s::get(pool, s::LAYOUT_SHOW_AUTHOR).await?),
    })
}

pub async fn home_sections(pool: &Pool) -> Result<String> {
    Ok(s::get(pool, s::HOME_SECTIONS)
        .await?
        .unwrap_or_else(|| DEFAULT_HOME_SECTIONS.into()))
}

pub async fn crawler_policy(pool: &Pool) -> Result<String> {
    Ok(s::get(pool, s::CRAWLER_POLICY)
        .await?
        .unwrap_or_else(|| "standard".into()))
}

pub async fn crawler_custom_flags(pool: &Pool) -> Result<HashMap<String, String>> {
    let rows: Vec<(String, String)> = sqlx::query_as(crate::sq(
        "SELECT key, value FROM settings WHERE key LIKE 'crawler.%'",
    ))
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

pub(super) fn new_canary_secret() -> String {
    use rand::RngExt;
    rand::rng()
        .sample_iter(&rand::distr::Alphanumeric)
        .take(48)
        .map(char::from)
        .collect()
}

pub async fn canary_secret(pool: &Pool) -> Result<String> {
    if let Some(secret) = s::get(pool, s::CANARY_SECRET).await? {
        if !secret.is_empty() {
            return Ok(secret);
        }
    }
    let secret = new_canary_secret();
    s::set(pool, s::CANARY_SECRET, &secret).await?;
    Ok(secret)
}

/// A failed legacy migration cannot silently erase snippets or report success.
pub async fn custom_snippets_migrated(pool: &Pool) -> Result<String> {
    let existing = s::get(pool, s::SITE_CUSTOM_SNIPPETS)
        .await?
        .unwrap_or_else(|| "[]".into());
    if existing != "[]" && !existing.is_empty() {
        return Ok(existing);
    }
    let legacy_css = s::get(pool, s::SITE_CUSTOM_CSS).await?.unwrap_or_default();
    let legacy_js = s::get(pool, s::SITE_CUSTOM_JS).await?.unwrap_or_default();
    if legacy_css.is_empty() && legacy_js.is_empty() {
        return Ok("[]".into());
    }
    let mut snippets = Vec::new();
    for (kind, name, code, order) in [
        ("css", "Legacy CSS", legacy_css, 0),
        ("js", "Legacy JS", legacy_js, 1),
    ] {
        if !code.is_empty() {
            snippets.push(serde_json::json!({
                "id": uuid::Uuid::new_v4().to_string(), "name": name,
                "type": kind, "code": code, "enabled": true, "sort_order": order,
            }));
        }
    }
    let json = serde_json::to_string(&snippets)?;
    s::set_batch(
        pool,
        &[
            (s::SITE_CUSTOM_SNIPPETS, &json),
            (s::SITE_CUSTOM_CSS, ""),
            (s::SITE_CUSTOM_JS, ""),
        ],
    )
    .await?;
    Ok(json)
}

#[cfg(test)]
mod tests;
