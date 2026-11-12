//! Per-scope theme structural-variant customization.
//!
//! A theme declares a set of named structural variants in its manifest
//! (`theme.toml`'s `[structure]` section) — switches the editor may flip but
//! never *author*: window chrome, prompt glyphs, a CRT texture. These endpoints
//! let the editor read that surface plus the current values, and store a
//! per-scope override delta (variant-key → value) in the `theme_configs` table
//! under key `"structure"`. Variants resolve **manifest defaults →
//! default-scope overrides → this-scope overrides**; at render time the resolved
//! values become `data-<key>="<value>"` on `<body>` (that render-bake is a
//! separate concern — these endpoints only read and persist the delta).
//!
//! The axum handlers are thin; resolution and validation live in testable cores
//! ([`get_structure`]'s inline resolve and [`validate_structure_overrides`]) so
//! they can be exercised against a real DB pool + theme fixtures without
//! standing up the full app.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::HeaderMap;
use axum::{Extension, Json};
use serde::Serialize;

use crate::api::auth::AuthUser;
use crate::api::themes::SavedCountScope;
use crate::api::{ApiError, validate_slug};
use crate::serve::AppState;
use sakka_content::render::manifest::{ControlKind, ThemeManifest};

use super::tokens::{ScopeQuery, validate_scope};

/// `theme_configs` key under which a scope's structure-override map is stored.
const STRUCTURE_KEY: &str = "structure";

/// Cap on structural overrides per scope — a stored-config abuse guard, not a
/// UX limit (a theme declares a handful of variants; 64 leaves headroom).
const MAX_OVERRIDES: usize = 64;

/// `GET /themes/{name}/structure` response: resolved current values (manifest
/// defaults + default-scope + this scope) plus this scope's own override set.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ThemeStructure {
    pub values: BTreeMap<String, String>,
    pub overrides: BTreeMap<String, String>,
}

// ── Handlers ────────────────────────────────────────────────────────────────

/// `GET /api/themes/{name}/structure?scope=…` — the resolved current values
/// (manifest defaults ⊕ default-scope ⊕ this-scope) plus this scope's own
/// override set (so the editor can show which variants are customized *here*).
/// Admin-only editor state.
pub async fn get_structure(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<ScopeQuery>,
) -> Result<Json<ThemeStructure>, ApiError> {
    validate_slug(&name)?;
    validate_scope(&q.scope)?;
    let theme_dir = state.project_dir.join("themes").join(&name);
    if !theme_dir.exists() {
        return Err(ApiError::not_found(format!("Theme '{name}' not found")));
    }

    let manifest = crate::blocking::run(move || ThemeManifest::load(&theme_dir))
        .await
        .map_err(|e| {
            ApiError::bad_request(format!(
                "The theme file theme.toml is invalid: {e:#}. Fix it and reload the theme."
            ))
        })?
        .unwrap_or_default();
    let mut values = manifest.structure_defaults();

    let default_delta = load_scope_delta(&state.pool, &name, "default").await?;
    let scope_delta = if q.scope == "default" {
        default_delta.clone()
    } else {
        load_scope_delta(&state.pool, &name, &q.scope).await?
    };

    for (k, v) in &default_delta {
        values.insert(k.clone(), v.clone());
    }
    if q.scope != "default" {
        for (k, v) in &scope_delta {
            values.insert(k.clone(), v.clone());
        }
    }

    Ok(Json(ThemeStructure {
        values,
        overrides: scope_delta,
    }))
}

/// `PUT /api/themes/{name}/structure?scope=…` — replace this scope's structural
/// override set. An empty body clears the override (reverting the scope to
/// inheritance).
pub async fn put_structure(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<ScopeQuery>,
    Json(overrides): Json<BTreeMap<String, String>>,
) -> Result<Json<SavedCountScope>, ApiError> {
    let _sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    validate_slug(&name)?;
    validate_scope(&q.scope)?;

    let theme_dir = state.project_dir.join("themes").join(&name);
    if !theme_dir.exists() {
        return Err(ApiError::not_found(format!("Theme '{name}' not found")));
    }
    let manifest = crate::blocking::run(move || ThemeManifest::load(&theme_dir))
        .await
        .map_err(|e| {
            ApiError::bad_request(format!(
                "The theme file theme.toml is invalid: {e:#}. Fix it and reload the theme."
            ))
        })?
        .unwrap_or_default();

    validate_structure_overrides(&manifest, &overrides).map_err(ApiError::bad_request)?;

    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &auth_user, &headers, true)
            .await?;
    if overrides.is_empty() {
        writer
            .delete_theme_config(&name, &q.scope, STRUCTURE_KEY)
            .await?;
    } else {
        let value = serde_json::to_value(&overrides).expect("string map always serializes");
        writer
            .set_theme_config(&name, &q.scope, STRUCTURE_KEY, &value)
            .await?;
    }
    writer.commit().await?;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let detail = format!("{name} structure [{}]", q.scope);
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

    // Structure overrides bake into `<body data-*>` at render time, so a saved
    // change only reaches the public site after a rebuild — unlike token
    // overrides, which apply live via the dynamic stylesheet.
    state.build_queue.build_background();

    Ok(Json(SavedCountScope {
        saved: overrides.len() as i64,
        scope: q.scope,
    }))
}

// ── Testable cores ──────────────────────────────────────────────────────────

/// Load a scope's stored structure-override map; absent / malformed → empty.
async fn load_scope_delta(
    pool: &sakka_db::Pool,
    theme: &str,
    scope: &str,
) -> anyhow::Result<BTreeMap<String, String>> {
    let value = sakka_db::theme_configs::get(pool, theme, scope, STRUCTURE_KEY).await?;
    Ok(value
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default())
}

/// Validate a structural-override set against a theme's manifest: bounded size,
/// every key is a declared variant, every value is in that variant's allowed
/// set. Returns a human reason on rejection.
///
/// This is a **strict whitelist**: the value lands in a `body` `data-*`
/// attribute, so only known enumerated values are allowed — never arbitrary
/// strings. A `toggle` variant accepts `{"on", "off"}`; a `select` variant
/// accepts its declared `options`; any other control kind is not togglable and
/// is rejected outright.
pub(crate) fn validate_structure_overrides(
    manifest: &ThemeManifest,
    overrides: &BTreeMap<String, String>,
) -> Result<(), String> {
    if overrides.len() > MAX_OVERRIDES {
        return Err(format!("too many overrides (max {MAX_OVERRIDES})"));
    }
    for (key, value) in overrides {
        let variant = manifest
            .structure
            .get(key)
            .ok_or_else(|| format!("unknown structure variant '{key}'"))?;

        let allowed: Vec<&str> = match variant.control {
            ControlKind::Toggle => vec!["on", "off"],
            ControlKind::Select => variant.options.iter().map(String::as_str).collect(),
            _ => return Err(format!("variant '{key}' is not togglable")),
        };

        if !allowed.iter().any(|a| a == value) {
            return Err(format!("invalid value '{value}' for variant '{key}'"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tokens::default_scope;
    use super::*;
    use std::path::Path;
    use tempfile::TempDir;

    /// Write a single-theme fixture whose `[structure]` declares a default-on
    /// `chrome` toggle and a `density` select with two enumerated options.
    fn write_theme_fixture(themes: &Path) {
        let theme = themes.join("terminal");
        std::fs::create_dir_all(&theme).unwrap();
        std::fs::write(
            theme.join("theme.toml"),
            r##"name = "Terminal"

[structure]
"chrome" = { control = "toggle", label = "Window chrome", default = "on" }
"density" = { control = "select", label = "Density", options = ["cozy", "compact"], default = "cozy" }
"##,
        )
        .unwrap();
    }

    fn load_manifest(themes: &Path) -> ThemeManifest {
        ThemeManifest::load(&themes.join("terminal"))
            .unwrap()
            .expect("fixture manifest must exist")
    }

    async fn set_delta(pool: &sakka_db::Pool, theme: &str, scope: &str, pairs: &[(&str, &str)]) {
        let map: BTreeMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        sakka_db::theme_configs::set(
            pool,
            theme,
            scope,
            STRUCTURE_KEY,
            &serde_json::to_value(&map).unwrap(),
        )
        .await
        .unwrap();
    }

    /// Mirror of `get_structure`'s resolution against a pool + fixture manifest,
    /// without the axum extractors.
    async fn resolve_values(
        pool: &sakka_db::Pool,
        manifest: &ThemeManifest,
        theme: &str,
        scope: &str,
    ) -> BTreeMap<String, String> {
        let mut values = manifest.structure_defaults();
        let default_delta = load_scope_delta(pool, theme, "default").await.unwrap();
        for (k, v) in &default_delta {
            values.insert(k.clone(), v.clone());
        }
        if scope != "default" {
            for (k, v) in load_scope_delta(pool, theme, scope).await.unwrap() {
                values.insert(k.clone(), v.clone());
            }
        }
        values
    }

    #[tokio::test]
    async fn resolve_layers_default_then_space_wins() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        write_theme_fixture(&themes);
        let manifest = load_manifest(&themes);
        let pool = sakka_db::test_support::pool().await;

        // No overrides → manifest defaults surface as-is.
        let values = resolve_values(&pool, &manifest, "terminal", "space.kernel").await;
        assert_eq!(values.get("chrome").map(String::as_str), Some("on"));
        assert_eq!(values.get("density").map(String::as_str), Some("cozy"));

        // A site-wide (default) override is inherited by a space scope.
        set_delta(&pool, "terminal", "default", &[("chrome", "off")]).await;
        let values = resolve_values(&pool, &manifest, "terminal", "space.kernel").await;
        assert_eq!(
            values.get("chrome").map(String::as_str),
            Some("off"),
            "default inherited"
        );

        // The space's own override wins over the default for the same variant.
        set_delta(&pool, "terminal", "space.kernel", &[("chrome", "on")]).await;
        let values = resolve_values(&pool, &manifest, "terminal", "space.kernel").await;
        assert_eq!(
            values.get("chrome").map(String::as_str),
            Some("on"),
            "space overrides default"
        );
    }

    #[test]
    fn validate_enforces_whitelist() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        write_theme_fixture(&themes);
        let manifest = load_manifest(&themes);

        // Valid: a declared toggle set to an allowed value, plus a select option.
        let ok: BTreeMap<String, String> = [
            ("chrome".to_string(), "off".to_string()),
            ("density".to_string(), "compact".to_string()),
        ]
        .into();
        assert!(validate_structure_overrides(&manifest, &ok).is_ok());

        // Unknown variant key is rejected.
        let unknown: BTreeMap<String, String> = [("ghost".to_string(), "on".to_string())].into();
        assert!(
            validate_structure_overrides(&manifest, &unknown).is_err(),
            "unknown variant rejected"
        );

        // Out-of-set value for a toggle is rejected (only on/off allowed).
        let bad_toggle: BTreeMap<String, String> =
            [("chrome".to_string(), "maybe".to_string())].into();
        assert!(
            validate_structure_overrides(&manifest, &bad_toggle).is_err(),
            "out-of-set toggle value rejected"
        );

        // Out-of-set value for a select is rejected (not in options).
        let bad_select: BTreeMap<String, String> =
            [("density".to_string(), "roomy".to_string())].into();
        assert!(
            validate_structure_overrides(&manifest, &bad_select).is_err(),
            "out-of-set select value rejected"
        );
    }

    /// `default_scope` is shared from the tokens module; assert it stays the
    /// site-wide root so this endpoint's resolution base matches tokens'.
    #[test]
    fn default_scope_is_site_wide() {
        assert_eq!(default_scope(), "default");
    }
}
