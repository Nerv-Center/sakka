//! CSS-extension addon serving: the per-scope `addons.css` sheet that injects
//! every placed addon's validated, scoped CSS into a page.
//!
//! Served dynamically and `no-cache` — its content changes whenever placements
//! change, behind a stable URL — which also keeps it clear of the
//! precompress-staleness trap that bites post-build-rewritten static files.

use std::path::Path;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::header;
use axum::response::IntoResponse;
use serde::Deserialize;

use sakka_content::css_addon;
use sakka_content::css_slots::scan_placement;
use sakka_content::render::manifest::ThemeManifest;

use crate::serve::AppState;

#[derive(Deserialize)]
pub struct AddonsCssQuery {
    #[serde(default = "default_scope")]
    scope: String,
}

fn default_scope() -> String {
    "default".to_string()
}

/// `GET /api/addons.css?scope=…` — the per-scope addon stylesheet. **Public**
/// (it styles public pages) and **graceful**: a missing or rejected placement
/// is skipped rather than erroring, so a slightly-off link never breaks a page.
pub async fn addons_css(
    State(state): State<Arc<AppState>>,
    Query(q): Query<AddonsCssQuery>,
) -> impl IntoResponse {
    let css = resolve_addons_css(&state.pool, &state.project_dir, &q.scope)
        .await
        .unwrap_or_default();
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        css,
    )
}

/// Resolve the combined scoped CSS for every addon placed in `scope` — the
/// site-wide `default` placements plus this scope's own. Each placement's addon
/// is loaded from disk, scanned + scoped under its slot's container (mapped by
/// the scope's theme), its parameter values injected, and the results
/// concatenated. Missing or rejected placements are skipped (graceful).
pub(crate) async fn resolve_addons_css(
    pool: &sakka_db::Pool,
    project_dir: &Path,
    scope: &str,
) -> anyhow::Result<String> {
    let mut placements = sakka_db::addon_placements::list_for_scope(pool, "default").await?;
    if scope != "default" {
        placements.extend(sakka_db::addon_placements::list_for_scope(pool, scope).await?);
    }
    if placements.is_empty() {
        return Ok(String::new());
    }

    // The theme rendering this scope provides the slot → container mappings.
    let theme = sakka_db::theme_assignments::resolve(pool, scope).await?;
    let manifest = ThemeManifest::load(&project_dir.join("themes").join(&theme))
        .ok()
        .flatten();
    let addons_root = project_dir.join("addons");

    let mut out = String::new();
    for placement in placements {
        let Ok(addon) = css_addon::load_from_root(&addons_root, &placement.addon_id) else {
            continue; // missing / invalid addon package
        };
        let container = manifest
            .as_ref()
            .and_then(|m| m.slot_container(&placement.slot_id));
        if let Ok(result) =
            scan_placement(&addon, &placement.slot_id, container, &placement.params)
        {
            if let Some(css) = result.scoped_css {
                out.push_str(&css);
                out.push('\n');
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn seed_addon(root: &Path, id: &str, css: &str) {
        let dir = root.join("addons").join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("style.css"), css).unwrap();
    }

    #[tokio::test]
    async fn resolves_placed_addon_scoped() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        let tmp = TempDir::new().unwrap();
        seed_addon(tmp.path(), "scanlines", ".frame { opacity: 0.5; }");
        sakka_db::addon_placements::place(
            &pool, "default", "page-background", "scanlines", &serde_json::json!({}),
        )
        .await
        .unwrap();

        let css = resolve_addons_css(&pool, tmp.path(), "default").await.unwrap();
        assert!(css.contains(".sakka-page"), "scoped under the slot container: {css}");
        assert!(css.contains("opacity"), "addon declaration present: {css}");
    }

    #[tokio::test]
    async fn empty_when_no_placements() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        let tmp = TempDir::new().unwrap();
        let css = resolve_addons_css(&pool, tmp.path(), "default").await.unwrap();
        assert!(css.is_empty());
    }

    #[tokio::test]
    async fn skips_missing_addon_package() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        let tmp = TempDir::new().unwrap();
        // Placement references an addon that isn't on disk → skipped, not an error.
        sakka_db::addon_placements::place(&pool, "default", "card", "ghost", &serde_json::json!({}))
            .await
            .unwrap();
        let css = resolve_addons_css(&pool, tmp.path(), "default").await.unwrap();
        assert!(css.is_empty(), "missing addon skipped gracefully: {css}");
    }

    #[tokio::test]
    async fn includes_both_default_and_page_scope() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        let tmp = TempDir::new().unwrap();
        seed_addon(tmp.path(), "a", ".a { color: red; }");
        seed_addon(tmp.path(), "b", ".b { color: blue; }");
        sakka_db::addon_placements::place(&pool, "default", "card", "a", &serde_json::json!({})).await.unwrap();
        sakka_db::addon_placements::place(&pool, "space.blog", "masthead", "b", &serde_json::json!({})).await.unwrap();

        let css = resolve_addons_css(&pool, tmp.path(), "space.blog").await.unwrap();
        assert!(css.contains(".a"), "default-scope addon included: {css}");
        assert!(css.contains(".b"), "page-scope addon included: {css}");
    }
}
