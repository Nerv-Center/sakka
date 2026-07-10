//! Per-scope theme appearance (animated background + decoration layers).
//!
//! A theme ships its default `background`/`decoration` in `theme.toml`
//! (`ThemeManifest`). Per-scope overrides store a whole-object replacement in
//! `theme_configs(theme, scope, "background"|"decoration")`. Resolution:
//! this-scope → default-scope → manifest default (nearest non-empty wins).
//! This is a whole-object replace, not a merge — a scope override shadows the
//! entire upstream value.

use std::path::Path;
use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::{Extension, Json};
use serde_json::{json, Value};

use crate::api::auth::AuthUser;
use crate::api::{validate_slug, ApiError};
use crate::serve::AppState;
use sakka_content::render::manifest::ThemeManifest;
use sakka_content::render::tokens::is_safe_css_value;

use super::tokens::{validate_scope, ScopeQuery};

pub(crate) const BACKGROUND_KEY: &str = "background";
pub(crate) const DECORATION_KEY: &str = "decoration";

/// Recursively verify that every string inside an appearance value (a
/// background object or a decoration-layer array) is safe to emit into the
/// client-side CSS / inline-style sinks it reaches (`url(...)`, `background-*`,
/// `mix-blend-mode`, the `customSize` value, …). Reuses the token
/// write-boundary guard. Numbers, booleans, and null carry no injection vector.
///
/// Applied both as a write-time reject (PUT) and an emit-time drop, so a value
/// smuggled in through the generic `theme-configs` endpoint still cannot inject
/// CSS into the served `bg-config.js` / `deco-config.js`.
/// A backdrop object produces client DOM only when visible with media; used
/// to decide whether a backdrop-only background config is worth emitting.
fn backdrop_is_usable(b: &Value) -> bool {
    if b.get("visible").and_then(Value::as_bool) == Some(false) {
        return false;
    }
    let has = |k: &str| b.get(k).and_then(Value::as_str).map(|s| !s.is_empty()).unwrap_or(false);
    has("image") || has("video")
}

fn appearance_value_is_safe(value: &Value) -> bool {
    match value {
        Value::String(s) => is_safe_css_value(s),
        Value::Array(items) => items.iter().all(appearance_value_is_safe),
        Value::Object(map) => map.values().all(appearance_value_is_safe),
        _ => true,
    }
}

async fn load_scope_value(
    pool: &sakka_db::Pool,
    theme: &str,
    scope: &str,
    key: &str,
) -> anyhow::Result<Option<Value>> {
    Ok(sakka_db::theme_configs::get(pool, theme, scope, key).await?)
}

fn manifest_default(themes_dir: &Path, theme: &str, key: &str) -> Option<Value> {
    let m = ThemeManifest::load(&themes_dir.join(theme)).ok().flatten()?;
    match key {
        BACKGROUND_KEY => m.background,
        DECORATION_KEY => m.decoration,
        _ => None,
    }
}

/// Resolve effective appearance for `(theme, scope, key)`: nearest of
/// this-scope → default-scope → manifest default. Whole-object replace.
pub(crate) async fn resolve_appearance(
    pool: &sakka_db::Pool,
    themes_dir: &Path,
    theme: &str,
    scope: &str,
    key: &str,
) -> anyhow::Result<Value> {
    if scope != "default" {
        if let Some(v) = load_scope_value(pool, theme, scope, key).await? {
            return Ok(v);
        }
    }
    if let Some(v) = load_scope_value(pool, theme, "default", key).await? {
        return Ok(v);
    }
    Ok(manifest_default(themes_dir, theme, key).unwrap_or(Value::Null))
}

async fn get_appearance(
    state: &Arc<AppState>,
    name: &str,
    scope: &str,
    key: &str,
) -> Result<Json<Value>, ApiError> {
    validate_slug(name)?;
    validate_scope(scope)?;
    let themes_dir = state.project_dir.join("themes");
    if !themes_dir.join(name).exists() {
        return Err(ApiError::not_found(format!("Theme '{name}' not found")));
    }
    let resolved = resolve_appearance(&state.pool, &themes_dir, name, scope, key)
        .await
        .map_err(|e| ApiError::bad_request(format!("resolve failed: {e:#}")))?;
    let own = load_scope_value(&state.pool, name, scope, key)
        .await
        .ok()
        .flatten();
    Ok(Json(json!({ "value": resolved, "override": own })))
}

async fn put_appearance(
    state: &Arc<AppState>,
    auth: &AuthUser,
    name: &str,
    scope: &str,
    key: &str,
    body: Value,
) -> Result<Json<Value>, ApiError> {
    validate_slug(name)?;
    validate_scope(scope)?;
    let themes_dir = state.project_dir.join("themes");
    if !themes_dir.join(name).exists() {
        return Err(ApiError::not_found(format!("Theme '{name}' not found")));
    }
    let cleared = body.is_null()
        || body.as_object().map(|o| o.is_empty()).unwrap_or(false)
        || body.as_array().map(|a| a.is_empty()).unwrap_or(false);
    if !cleared && !appearance_value_is_safe(&body) {
        return Err(ApiError::bad_request(
            "appearance value contains characters unsafe to emit into CSS",
        ));
    }
    if cleared {
        sakka_db::theme_configs::delete(&state.pool, name, scope, key).await?;
    } else {
        sakka_db::theme_configs::set(&state.pool, name, scope, key, &body).await?;
    }

    let pool = state.pool.clone();
    let uid = auth.id;
    let detail = format!("{name} {key} [{scope}]");
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool,
            Some(uid),
            sakka_db::audit::actions::THEME_UPDATE,
            Some("theme"),
            Some(&detail),
            None,
            None,
        )
        .await;
    });

    state.build_queue.build_background();
    Ok(Json(json!({ "saved": !cleared, "scope": scope })))
}

// ── Axum handlers ──────────────────────────────────────────────────────────

/// `GET /api/themes/{name}/background?scope=…` — resolved background value
/// plus this scope's own override (if any). **Public**.
pub async fn get_background(
    State(s): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<ScopeQuery>,
) -> Result<Json<Value>, ApiError> {
    get_appearance(&s, &name, &q.scope, BACKGROUND_KEY).await
}

/// `PUT /api/themes/{name}/background?scope=…` — store or clear a per-scope
/// background override. An empty/null body clears the override. **Admin**.
pub async fn put_background(
    State(s): State<Arc<AppState>>,
    Extension(a): Extension<AuthUser>,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<ScopeQuery>,
    Json(b): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    put_appearance(&s, &a, &name, &q.scope, BACKGROUND_KEY, b).await
}

/// `GET /api/themes/{name}/decoration?scope=…` — resolved decoration value
/// plus this scope's own override (if any). **Public**.
pub async fn get_decoration(
    State(s): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<ScopeQuery>,
) -> Result<Json<Value>, ApiError> {
    get_appearance(&s, &name, &q.scope, DECORATION_KEY).await
}

/// `PUT /api/themes/{name}/decoration?scope=…` — store or clear a per-scope
/// decoration override. An empty/null body clears the override. **Admin**.
pub async fn put_decoration(
    State(s): State<Arc<AppState>>,
    Extension(a): Extension<AuthUser>,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<ScopeQuery>,
    Json(b): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    put_appearance(&s, &a, &name, &q.scope, DECORATION_KEY, b).await
}

/// Build a scope-keyed, theme-aware map for the static build.
///
/// For each renderable scope (`default`, `homepage`, and `space.<slug>` for
/// every space row in the DB), the theme assigned to that scope (falling back to
/// the site default) is looked up, and `resolve_appearance` is called for that
/// theme + scope. Only entries with a real effect (background) or a non-empty
/// array (decoration) are included — `none`/null values are filtered out.
///
/// `key` must be `BACKGROUND_KEY` or `DECORATION_KEY`.
pub(crate) async fn resolve_scope_map(
    pool: &sakka_db::Pool,
    themes_dir: &Path,
    key: &str,
) -> anyhow::Result<serde_json::Map<String, Value>> {
    let assigned: std::collections::HashMap<String, String> =
        sakka_db::theme_assignments::get_all(pool)
            .await
            .unwrap_or_default()
            .into_iter()
            .collect();
    let default_theme = sakka_db::theme_assignments::get_default(pool)
        .await
        .unwrap_or_else(|_| "vanilla-base".to_string());

    let mut scopes = vec!["default".to_string(), "homepage".to_string()];
    for r in sakka_db::spaces::list(pool).await.unwrap_or_default() {
        scopes.push(format!("space.{}", r.slug));
    }

    // Theme assigned to each scope (explicit assignment or the site default).
    let scope_theme: Vec<(String, String)> = scopes
        .iter()
        .map(|scope| {
            let theme = assigned.get(scope).cloned().unwrap_or_else(|| default_theme.clone());
            (scope.clone(), theme)
        })
        .collect();

    // Batch-load every override this resolution can consult — each scope needs
    // its own `(theme, scope)` row plus the theme's `(theme, "default")` row —
    // in one query rather than two `theme_configs::get` calls per scope.
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (scope, theme) in &scope_theme {
        for s in [scope.as_str(), "default"] {
            let pair = (theme.clone(), s.to_string());
            if seen.insert(pair.clone()) {
                pairs.push(pair);
            }
        }
    }
    let overrides = sakka_db::theme_configs::get_many_for_key(pool, key, &pairs)
        .await
        .unwrap_or_default();

    let mut out = serde_json::Map::new();
    for (scope, theme) in scope_theme {
        // Resolve nearest non-empty: this-scope override → default-scope
        // override → manifest default (filesystem). Whole-object replace,
        // mirroring `resolve_appearance` exactly.
        let this_scope = if scope != "default" {
            overrides.get(&(theme.clone(), scope.clone())).cloned()
        } else {
            None
        };
        let v = this_scope
            .or_else(|| overrides.get(&(theme.clone(), "default".to_string())).cloned())
            .unwrap_or_else(|| manifest_default(themes_dir, &theme, key).unwrap_or(Value::Null));

        // Defence in depth: drop a scope whose value carries CSS-unsafe strings
        // (e.g. written through the generic theme-configs endpoint) so the
        // emitted bg/deco config can't smuggle styles into served pages.
        if !appearance_value_is_safe(&v) {
            continue;
        }
        let keep = match key {
            // A background scope is emitted when it carries ANY client-applied
            // payload: a running effect, or a usable backdrop (the top-artwork
            // layer). Filtering on the effect alone silently dropped
            // backdrop-only configs.
            BACKGROUND_KEY => {
                let effect_on = v
                    .get("effect")
                    .and_then(|e| e.as_str())
                    .map(|e| e != "none")
                    .unwrap_or(false);
                effect_on || v.get("backdrop").map(backdrop_is_usable).unwrap_or(false)
            }
            DECORATION_KEY => v.as_array().map(|a| !a.is_empty()).unwrap_or(false),
            _ => false,
        };
        if keep {
            out.insert(scope, v);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write_theme(themes: &std::path::Path) {
        let t = themes.join("cosmos");
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(
            t.join("theme.toml"),
            "name = \"Cosmos\"\n\n[background]\neffect = \"starfield\"\nstars = 600\n",
        )
        .unwrap();
    }

    /// A background config whose only payload is the backdrop (effect "none")
    /// must still be emitted to bg-config.js - the old effect-only keep filter
    /// silently dropped backdrop-only scopes and no backdrop ever reached the
    /// client.
    #[tokio::test]
    async fn backdrop_only_background_is_emitted() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        write_theme(&themes);
        let pool = sakka_db::init_in_memory().await.unwrap();

        sakka_db::theme_configs::set(
            &pool,
            "vanilla-base",
            "default",
            BACKGROUND_KEY,
            &serde_json::json!({
                "effect": "none",
                "backdrop": { "image": "test-mascot.png", "height": "80vh",
                              "fade": "medium", "mode": "scroll", "visible": true }
            }),
        )
        .await
        .unwrap();

        let map = resolve_scope_map(&pool, &themes, BACKGROUND_KEY).await.unwrap();
        let v = map.get("default").expect("backdrop-only scope must be kept");
        assert_eq!(
            v.pointer("/backdrop/image").and_then(|x| x.as_str()),
            Some("test-mascot.png")
        );

        // ...but an invisible or media-less backdrop still emits nothing.
        sakka_db::theme_configs::set(
            &pool,
            "vanilla-base",
            "default",
            BACKGROUND_KEY,
            &serde_json::json!({
                "effect": "none",
                "backdrop": { "image": "x.png", "visible": false }
            }),
        )
        .await
        .unwrap();
        let map = resolve_scope_map(&pool, &themes, BACKGROUND_KEY).await.unwrap();
        assert!(map.get("default").is_none(), "hidden backdrop is not emitted");
    }

    #[tokio::test]
    async fn resolve_background_cascades_default_then_space() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        write_theme(&themes);
        let pool = sakka_db::init_in_memory().await.unwrap();

        // No overrides yet → manifest default surfaces.
        let v = resolve_appearance(&pool, &themes, "cosmos", "space.kernel", BACKGROUND_KEY)
            .await
            .unwrap();
        assert_eq!(
            v.get("effect").and_then(|x| x.as_str()),
            Some("starfield"),
            "manifest default"
        );

        // A site-wide (default-scope) override is inherited by a space scope.
        sakka_db::theme_configs::set(
            &pool,
            "cosmos",
            "default",
            BACKGROUND_KEY,
            &json!({"effect": "lava"}),
        )
        .await
        .unwrap();
        let v = resolve_appearance(&pool, &themes, "cosmos", "space.kernel", BACKGROUND_KEY)
            .await
            .unwrap();
        assert_eq!(
            v.get("effect").and_then(|x| x.as_str()),
            Some("lava"),
            "default inherited by space"
        );

        // The space's own override wins — whole-object replace, not merge.
        sakka_db::theme_configs::set(
            &pool,
            "cosmos",
            "space.kernel",
            BACKGROUND_KEY,
            &json!({"effect": "prism"}),
        )
        .await
        .unwrap();
        let v = resolve_appearance(&pool, &themes, "cosmos", "space.kernel", BACKGROUND_KEY)
            .await
            .unwrap();
        assert_eq!(
            v.get("effect").and_then(|x| x.as_str()),
            Some("prism"),
            "space wins"
        );
        assert!(v.get("stars").is_none(), "whole-object replace, not merge");
    }

    fn write_terminal_theme(themes: &std::path::Path) {
        let t = themes.join("terminal");
        std::fs::create_dir_all(&t).unwrap();
        // terminal ships effect = "none" so its scopes should be excluded
        std::fs::write(
            t.join("theme.toml"),
            "name = \"Terminal\"\n\n[background]\neffect = \"none\"\n",
        )
        .unwrap();
    }

    fn space_row(slug: &str) -> sakka_db::spaces::SpaceRow {
        sakka_db::spaces::SpaceRow {
            slug: slug.to_string(),
            name: slug.to_string(),
            description: None,
            theme: None,
            space_type: "blog".to_string(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: None,
            visibility: "public".to_string(),
            default_visibility: None,
            default_license: None,
            sort_order: 0,
            backend_name: None,
            git_remote: None,
            cover_video: None,
            card_label: None,
            accent_color: None,
            card_source:      None,
            card_animation:   None,
        }
    }

    #[tokio::test]
    async fn resolve_scope_map_theme_aware_filters_none() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        write_theme(&themes);        // cosmos: effect = "starfield"
        write_terminal_theme(&themes); // terminal: effect = "none"
        let pool = sakka_db::init_in_memory().await.unwrap();

        // cosmos is the site default (→ "default" and "homepage" scopes use it).
        sakka_db::theme_assignments::set(&pool, "default", "cosmos").await.unwrap();
        // The "kernel" space is assigned the terminal theme (effect = none → excluded).
        sakka_db::theme_assignments::set(&pool, "space.kernel", "terminal").await.unwrap();
        sakka_db::spaces::insert(&pool, &space_row("kernel")).await.unwrap();

        let map = resolve_scope_map(&pool, &themes, BACKGROUND_KEY).await.unwrap();

        // "default" scope → cosmos → starfield → included
        assert!(map.contains_key("default"), "default (cosmos/starfield) should be included");
        assert_eq!(
            map["default"].get("effect").and_then(|e| e.as_str()),
            Some("starfield"),
        );
        // "space.kernel" → terminal → none → excluded
        assert!(!map.contains_key("space.kernel"), "terminal/none should be excluded");
    }

    #[test]
    fn appearance_value_is_safe_accepts_real_values_rejects_injection() {
        // Realistic background + decoration values pass.
        assert!(appearance_value_is_safe(&json!({
            "effect": "starfield", "stars": 600, "drift": "left", "parallax": true
        })));
        assert!(appearance_value_is_safe(&json!([
            {"url": "/media/clouds.png", "placement": "wallpaper", "size": "cover",
             "position": "top center", "blend": "multiply", "opacity": 80, "visible": true}
        ])));
        // A CSS-breakout in any string field is rejected.
        assert!(!appearance_value_is_safe(&json!({"effect": "x; } body{display:none"})));
        assert!(!appearance_value_is_safe(&json!([{"customSize": "1px;} html{}"}])));
        assert!(!appearance_value_is_safe(&json!({"target": "<script>"})));
    }

    #[tokio::test]
    async fn resolve_scope_map_drops_css_unsafe_values() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        write_theme(&themes); // cosmos
        let pool = sakka_db::init_in_memory().await.unwrap();
        sakka_db::theme_assignments::set(&pool, "default", "cosmos").await.unwrap();

        // A malicious background as if written through the generic config door.
        sakka_db::theme_configs::set(
            &pool,
            "cosmos",
            "default",
            BACKGROUND_KEY,
            &json!({"effect": "starfield", "target": "body{} html{display:none"}),
        )
        .await
        .unwrap();

        let map = resolve_scope_map(&pool, &themes, BACKGROUND_KEY).await.unwrap();
        assert!(
            !map.contains_key("default"),
            "a scope with CSS-unsafe strings must be dropped from the emitted config",
        );
    }
}
