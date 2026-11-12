//! Per-scope theme token customization.
//!
//! A theme ships a DTCG token vocabulary (`tokens.json`) and declares an
//! editable subset in its manifest (`theme.toml`). These endpoints let the
//! editor read that surface plus the current values, and store a per-scope
//! override delta (token-path → value) in the `theme_configs` table under key
//! `"tokens"`. Overrides resolve **base → inheritance → default-scope →
//! this-scope** and are emitted as a small sheet that cascades over the theme's
//! base stylesheet ([`scope_tokens_css`]). Light overrides of tokens with a dark
//! value apply in light mode only; see `emit_overrides_css`.
//!
//! The axum handlers are thin; the resolution and validation live in
//! [`resolve_scope_css`] and [`validate_overrides`] so they can be tested
//! against a real DB pool + theme fixtures without standing up the full app.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, header};
use axum::response::IntoResponse;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::api::themes::SavedCountScope;
use crate::api::{ApiError, validate_slug};
use crate::serve::AppState;
use sakka_content::render::{manifest, tokens as token_emit};

/// `theme_configs` key under which a scope's token-override map is stored.
const TOKENS_KEY: &str = "tokens";

/// `theme_configs` key for a scope's DARK-mode token-override map — parallel to
/// [`TOKENS_KEY`], emitted into the dark-mode rules.
const TOKENS_DARK_KEY: &str = "tokens-dark";

/// Cap on overrides per scope — a stored-config abuse guard, not a UX limit
/// (the vocabulary is ~20 tokens; 200 leaves generous headroom).
const MAX_OVERRIDES: usize = 200;

#[derive(Deserialize)]
pub struct ScopeQuery {
    #[serde(default = "default_scope")]
    pub(crate) scope: String,
}

#[derive(Deserialize)]
pub struct CssQuery {
    theme: String,
    #[serde(default = "default_scope")]
    scope: String,
}

/// PUT body for token overrides: separate light + dark maps, applied in light and
/// dark mode; both default to empty so a caller may send only the mode it
/// changed.
#[derive(Deserialize)]
pub struct TokenOverridesBody {
    #[serde(default)]
    light: BTreeMap<String, String>,
    #[serde(default)]
    dark: BTreeMap<String, String>,
}

/// `GET /themes/{name}/tokens` response: resolved current values (light +
/// dark), this scope's own override set, and the token -> CSS custom property
/// / string-literal maps the editor needs for live preview injection.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ThemeTokens {
    pub values: BTreeMap<String, String>,
    #[serde(rename = "darkValues")]
    pub dark_values: BTreeMap<String, String>,
    pub overrides: BTreeMap<String, String>,
    #[serde(rename = "darkOverrides")]
    pub dark_overrides: BTreeMap<String, String>,
    #[serde(rename = "cssVars")]
    pub css_vars: BTreeMap<String, String>,
    #[serde(rename = "cssStrings")]
    pub css_strings: Vec<String>,
}

/// The kind of scope a token customization belongs to, for the customization
/// map's grouping/iconography. Produced by [`select_theme_scopes`], which
/// always orders site-wide first, then homepage, then spaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ScopeKind {
    Site,
    Homepage,
    Space,
}

/// One scope's stored token deltas, within a [`ThemeOverrides`] listing.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ScopeOverrideEntry {
    pub scope: String,
    pub kind: ScopeKind,
    pub name: String,
    pub overrides: BTreeMap<String, String>,
    #[serde(rename = "overridesDark")]
    pub overrides_dark: BTreeMap<String, String>,
}

/// `GET /themes/{name}/overrides` response: every scope's token-override
/// delta for a theme, plus the theme's resolved base values to diff against.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ThemeOverrides {
    pub base: BTreeMap<String, String>,
    #[serde(rename = "baseDark")]
    pub base_dark: BTreeMap<String, String>,
    pub scopes: Vec<ScopeOverrideEntry>,
}

pub(crate) fn default_scope() -> String {
    "default".to_string()
}

/// Scopes mirror the theme-assignment vocabulary: site-wide, the homepage, or a
/// specific space.
pub(crate) fn is_valid_scope(scope: &str) -> bool {
    scope == "default" || scope == "homepage" || scope.starts_with("space.")
}

pub(crate) fn validate_scope(scope: &str) -> Result<(), ApiError> {
    if is_valid_scope(scope) {
        Ok(())
    } else {
        Err(ApiError::bad_request(format!(
            "Unknown theme target '{scope}'"
        )))
    }
}

// ── Handlers ────────────────────────────────────────────────────────────────

/// `GET /api/themes/{name}/manifest` — the theme's declared editable surface
/// + presets (drives which controls the editor renders).
pub async fn get_manifest(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Result<Json<manifest::ThemeManifest>, ApiError> {
    validate_slug(&name)?;
    let theme_dir = state.project_dir.join("themes").join(&name);
    if !theme_dir.exists() {
        return Err(ApiError::not_found(format!("Theme '{name}' not found")));
    }
    let manifest = crate::blocking::run(move || manifest::ThemeManifest::load(&theme_dir))
        .await
        .map_err(|e| {
            ApiError::bad_request(format!(
                "The theme file theme.toml is invalid: {e:#}. Fix it and reload the theme."
            ))
        })?
        .unwrap_or_default();
    Ok(Json(manifest))
}

/// `GET /api/themes/{name}/tokens?scope=…` — the resolved current values (theme
/// ⊕ default-scope ⊕ this-scope) plus this scope's own override set (so the
/// editor can show which tokens are customized *here*).
pub async fn get_tokens(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<ScopeQuery>,
) -> Result<Json<ThemeTokens>, ApiError> {
    validate_slug(&name)?;
    validate_scope(&q.scope)?;
    let themes_dir = state.project_dir.join("themes");
    if !themes_dir.join(&name).exists() {
        return Err(ApiError::not_found(format!("Theme '{name}' not found")));
    }

    let (base, delta) = token_layers(&themes_dir, &name).await?;
    let mut values = token_emit::token_values(&base, delta.as_deref())?;
    let mut dark_values = token_emit::token_dark_values(&base, delta.as_deref())?;

    let default_delta = load_scope_delta(&state.pool, &name, "default", TOKENS_KEY).await?;
    let default_dark = load_scope_delta(&state.pool, &name, "default", TOKENS_DARK_KEY).await?;
    let (scope_delta, scope_dark) = if q.scope == "default" {
        (default_delta.clone(), default_dark.clone())
    } else {
        (
            load_scope_delta(&state.pool, &name, &q.scope, TOKENS_KEY).await?,
            load_scope_delta(&state.pool, &name, &q.scope, TOKENS_DARK_KEY).await?,
        )
    };

    // Layer default-scope then this-scope overrides onto the resolved values, for
    // both light (`values`) and dark (`dark_values`).
    for (k, v) in &default_delta {
        values.insert(k.clone(), v.clone());
    }
    for (k, v) in &default_dark {
        dark_values.insert(k.clone(), v.clone());
    }
    if q.scope != "default" {
        for (k, v) in &scope_delta {
            values.insert(k.clone(), v.clone());
        }
        for (k, v) in &scope_dark {
            dark_values.insert(k.clone(), v.clone());
        }
    }

    // The token-path -> CSS-var mapping, so the editor can inject a live preview
    // (set the real custom property on the preview iframe as the user edits,
    // instead of round-tripping a save).
    let css_vars = token_emit::token_css_vars(&base, delta.as_deref())?;
    let css_strings = token_emit::token_css_strings(&base, delta.as_deref())?;
    Ok(Json(ThemeTokens {
        values,
        dark_values,
        overrides: scope_delta,
        dark_overrides: scope_dark,
        css_vars,
        css_strings,
    }))
}

/// `PUT /api/themes/{name}/tokens?scope=…` — replace this scope's override set.
/// An empty body clears the override (reverting the scope to inheritance).
pub async fn put_tokens(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<ScopeQuery>,
    Json(body): Json<TokenOverridesBody>,
) -> Result<Json<SavedCountScope>, ApiError> {
    let _sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    validate_slug(&name)?;
    validate_scope(&q.scope)?;

    let themes_dir = state.project_dir.join("themes");
    if !themes_dir.join(&name).exists() {
        return Err(ApiError::not_found(format!("Theme '{name}' not found")));
    }
    let (base, delta) = token_layers(&themes_dir, &name).await?;

    validate_overrides(&base, delta.as_deref(), &body.light).map_err(ApiError::bad_request)?;
    validate_overrides(&base, delta.as_deref(), &body.dark).map_err(ApiError::bad_request)?;

    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &auth_user, &headers, true)
            .await?;
    store_or_clear(&mut writer, &name, &q.scope, TOKENS_KEY, &body.light).await?;
    store_or_clear(&mut writer, &name, &q.scope, TOKENS_DARK_KEY, &body.dark).await?;
    writer.commit().await?;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let detail = format!("{name} tokens [{}]", q.scope);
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

    Ok(Json(SavedCountScope {
        saved: (body.light.len() + body.dark.len()) as i64,
        scope: q.scope,
    }))
}

/// `GET /api/theme-tokens.css?theme=…&scope=…` — the per-scope override sheet,
/// emitted as CSS custom properties. **Public** (it styles public pages) and
/// **graceful**: any bad input or missing override yields empty CSS rather than
/// an error, so a slightly-off link never breaks page rendering.
pub async fn scope_tokens_css(
    State(state): State<Arc<AppState>>,
    Query(q): Query<CssQuery>,
) -> impl IntoResponse {
    let css = if validate_slug(&q.theme).is_ok()
        && is_valid_scope(&q.scope)
        && crate::site_themes::public_scope_theme(&state.pool, &state.project_dir, &q.scope)
            .await
            .ok()
            .flatten()
            .as_deref()
            == Some(q.theme.as_str())
    {
        let themes_dir = state.project_dir.join("themes");
        resolve_scope_css(&state.pool, &themes_dir, &q.theme, &q.scope)
            .await
            .unwrap_or_default()
    } else {
        String::new()
    };
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        css,
    )
}

/// `GET /api/themes/{name}/overrides` — every scope's token-override delta for
/// this theme (site-wide, the homepage when it renders with this theme, and each
/// space that does), plus the theme's resolved base values for diffing. **Admin**:
/// it's the audit surface for the customization map, surfacing all per-space
/// drift in one read.
pub async fn get_overrides(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Result<Json<ThemeOverrides>, ApiError> {
    validate_slug(&name)?;
    let themes_dir = state.project_dir.join("themes");
    if !themes_dir.join(&name).exists() {
        return Err(ApiError::not_found(format!("Theme '{name}' not found")));
    }
    let site = crate::site_themes::resolve(&state.pool, &state.project_dir)
        .await
        .map_err(|e| ApiError::internal(format!("failed to resolve the site themes: {e:#}")))?;
    collect_theme_overrides(&state.pool, &themes_dir, &site, &name)
        .await
        .map(Json)
        .map_err(|e| ApiError::bad_request(format!("failed to collect overrides: {e:#}")))
}

/// Which scopes render with `theme`, in display order: Site-wide, Homepage (when
/// `homepage_theme` is this theme), then each space that resolves to it. Pure so
/// the selection rule is unit-testable without a DB. `assigned` maps an explicit
/// space scope→theme, falling back to `default_theme`; the homepage theme comes
/// from the settings (`crate::site_themes`), never from `assigned`.
pub(crate) fn select_theme_scopes(
    theme: &str,
    default_theme: &str,
    homepage_theme: &str,
    assigned: &std::collections::HashMap<String, String>,
    spaces: &[(String, String)],
) -> Vec<(String, ScopeKind, String)> {
    let mut out = vec![(
        "default".to_string(),
        ScopeKind::Site,
        "Site-wide".to_string(),
    )];

    if homepage_theme == theme {
        out.push((
            "homepage".to_string(),
            ScopeKind::Homepage,
            "Homepage".to_string(),
        ));
    }

    for (slug, name) in spaces {
        let eff = assigned
            .get(&format!("space.{slug}"))
            .map(String::as_str)
            .unwrap_or(default_theme);
        if eff == theme {
            out.push((format!("space.{slug}"), ScopeKind::Space, name.clone()));
        }
    }
    out
}

/// DB-backed core for [`get_overrides`]: resolve the theme's scopes, load each
/// one's stored light + dark deltas, and return them alongside the theme's
/// resolved base values. Separated from the handler so it can be tested against
/// a real pool + theme fixtures.
pub(crate) async fn collect_theme_overrides(
    pool: &sakka_db::Pool,
    themes_dir: &Path,
    site: &crate::site_themes::SiteThemes,
    theme: &str,
) -> anyhow::Result<ThemeOverrides> {
    let (base, delta) = token_layers(themes_dir, theme).await?;
    let base_values = token_emit::token_values(&base, delta.as_deref())?;
    let base_dark = token_emit::token_dark_values(&base, delta.as_deref())?;

    let assigned: std::collections::HashMap<String, String> =
        sakka_db::theme_assignments::get_all(pool)
            .await
            .unwrap_or_default()
            .into_iter()
            .collect();
    let spaces: Vec<(String, String)> = sakka_db::spaces::list(pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| (r.slug, r.name))
        .collect();

    let specs = select_theme_scopes(theme, &site.default, &site.homepage, &assigned, &spaces);
    let mut scopes = Vec::with_capacity(specs.len());
    for (scope, kind, label) in specs {
        let light = load_scope_delta(pool, theme, &scope, TOKENS_KEY).await?;
        let dark = load_scope_delta(pool, theme, &scope, TOKENS_DARK_KEY).await?;
        scopes.push(ScopeOverrideEntry {
            scope,
            kind,
            name: label,
            overrides: light,
            overrides_dark: dark,
        });
    }

    Ok(ThemeOverrides {
        base: base_values,
        base_dark,
        scopes,
    })
}

// ── Testable cores ──────────────────────────────────────────────────────────

/// Load a scope's stored override map; absent / malformed → empty.
async fn load_scope_delta(
    pool: &sakka_db::Pool,
    theme: &str,
    scope: &str,
    key: &str,
) -> anyhow::Result<BTreeMap<String, String>> {
    let value = sakka_db::theme_configs::get(pool, theme, scope, key).await?;
    Ok(value
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default())
}

/// Replace (or clear, when empty) a scope's override map under `key`.
async fn store_or_clear(
    writer: &mut sakka_db::settings::admin_write::AdminWrite,
    theme: &str,
    scope: &str,
    key: &str,
    overrides: &BTreeMap<String, String>,
) -> Result<(), ApiError> {
    if overrides.is_empty() {
        writer.delete_theme_config(theme, scope, key).await?;
    } else {
        let value = serde_json::to_value(overrides).expect("string map always serializes");
        writer.set_theme_config(theme, scope, key, &value).await?;
    }
    Ok(())
}

/// The theme's base and own token sources (see
/// [`manifest::resolve_token_layers`]), read off the runtime.
async fn token_layers(themes_dir: &Path, theme: &str) -> anyhow::Result<(String, Option<String>)> {
    let (themes_dir, theme) = (themes_dir.to_path_buf(), theme.to_owned());
    crate::blocking::run(move || manifest::resolve_token_layers(&themes_dir, &theme)).await
}

/// Resolve a scope's effective override CSS for a theme: `default ⊕ scope`
/// overrides, mapped to CSS custom properties over the theme's vocabulary.
/// Empty when nothing is overridden.
///
/// The sheet sits in the `sakka-settings` layer. It loads after the theme's
/// `style.css`, so within that layer it beats the generated Shape and Layout
/// variables (`--radius`, `--max-width`) by coming later; the reader's
/// settings and the site's custom CSS still apply over it.
pub(crate) async fn resolve_scope_css(
    pool: &sakka_db::Pool,
    themes_dir: &Path,
    theme: &str,
    scope: &str,
) -> anyhow::Result<String> {
    let (base, delta) = token_layers(themes_dir, theme).await?;

    let mut effective = load_scope_delta(pool, theme, "default", TOKENS_KEY).await?;
    let mut effective_dark = load_scope_delta(pool, theme, "default", TOKENS_DARK_KEY).await?;
    if scope != "default" {
        for (k, v) in load_scope_delta(pool, theme, scope, TOKENS_KEY).await? {
            effective.insert(k, v);
        }
        for (k, v) in load_scope_delta(pool, theme, scope, TOKENS_DARK_KEY).await? {
            effective_dark.insert(k, v);
        }
    }
    if effective.is_empty() && effective_dark.is_empty() {
        return Ok(String::new());
    }
    let css = token_emit::emit_overrides_css(&base, delta.as_deref(), &effective, &effective_dark)?;
    if css.is_empty() {
        return Ok(css);
    }
    Ok(format!("@layer sakka-settings {{\n{css}}}\n"))
}

/// Validate an override set against a theme's vocabulary: bounded size, every
/// path is a real token, every value is safe to emit. Returns a human reason on
/// rejection — the write-boundary gate against unknown tokens + CSS injection.
pub(crate) fn validate_overrides(
    base_json: &str,
    delta_json: Option<&str>,
    overrides: &BTreeMap<String, String>,
) -> Result<(), String> {
    if overrides.len() > MAX_OVERRIDES {
        return Err(format!("too many overrides (max {MAX_OVERRIDES})"));
    }
    let allowed = token_emit::token_css_vars(base_json, delta_json)
        .map_err(|e| format!("token resolution failed: {e}"))?;
    let css_strings = token_emit::token_css_strings(base_json, delta_json)
        .map_err(|e| format!("token resolution failed: {e}"))?;
    for (path, value) in overrides {
        let Some(css_var) = allowed.get(path) else {
            return Err(format!("unknown token '{path}'"));
        };
        if !token_emit::is_safe_token_value(css_strings.contains(css_var), value) {
            return Err(format!("unsafe value for token '{path}'"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// Write a minimal two-theme fixture: vanilla-base (root: accent + radius)
    /// and terminal (inherits vanilla-base, overrides accent).
    fn write_theme_fixtures(themes: &Path) {
        let base = themes.join("vanilla-base");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(
            base.join("tokens.json"),
            r##"{
              "color": { "accent": { "$type":"color","$value":"#2563eb","$extensions":{"sakka":{"cssVar":"--accent"}} } },
              "dimension": { "radius": { "$type":"dimension","$value":"0.5rem","$extensions":{"sakka":{"cssVar":"--radius"}} } }
            }"##,
        )
        .unwrap();

        let term = themes.join("terminal");
        std::fs::create_dir_all(&term).unwrap();
        std::fs::write(
            term.join("theme.toml"),
            "name = \"Terminal\"\ninherits = \"vanilla-base\"\n",
        )
        .unwrap();
        std::fs::write(
            term.join("tokens.json"),
            r##"{ "color": { "accent": { "$type":"color","$value":"#7fdc8a","$extensions":{"sakka":{"cssVar":"--accent"}} } } }"##,
        )
        .unwrap();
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
            TOKENS_KEY,
            &serde_json::to_value(&map).unwrap(),
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn resolve_scope_css_reflects_stored_delta() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        write_theme_fixtures(&themes);
        let pool = sakka_db::test_support::pool().await;

        // No delta yet → empty sheet.
        let css = resolve_scope_css(&pool, &themes, "terminal", "space.kernel")
            .await
            .unwrap();
        assert!(css.is_empty(), "no delta → empty css: {css:?}");

        // Store a space-scope override → it appears as the mapped custom property.
        set_delta(
            &pool,
            "terminal",
            "space.kernel",
            &[("color.accent", "#ffb000")],
        )
        .await;
        let css = resolve_scope_css(&pool, &themes, "terminal", "space.kernel")
            .await
            .unwrap();
        assert!(
            css.contains("--accent: #ffb000;"),
            "scope delta emitted: {css}"
        );
    }

    #[tokio::test]
    async fn default_scope_delta_inherited_then_overridden_by_space() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        write_theme_fixtures(&themes);
        let pool = sakka_db::test_support::pool().await;

        // A site-wide (default) override is inherited by a space scope.
        set_delta(&pool, "terminal", "default", &[("dimension.radius", "0px")]).await;
        let css = resolve_scope_css(&pool, &themes, "terminal", "space.kernel")
            .await
            .unwrap();
        assert!(
            css.contains("--radius: 0px;"),
            "default inherited by space: {css}"
        );

        // The space's own override wins for the same token.
        set_delta(
            &pool,
            "terminal",
            "space.kernel",
            &[("dimension.radius", "12px")],
        )
        .await;
        let css = resolve_scope_css(&pool, &themes, "terminal", "space.kernel")
            .await
            .unwrap();
        assert!(
            css.contains("--radius: 12px;"),
            "space overrides default: {css}"
        );
        assert!(!css.contains("0px"), "default value shadowed: {css}");
    }

    #[tokio::test]
    async fn scope_sheet_is_in_the_settings_layer() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        write_theme_fixtures(&themes);
        let pool = sakka_db::test_support::pool().await;
        set_delta(&pool, "terminal", "default", &[("dimension.radius", "3px")]).await;

        let css = resolve_scope_css(&pool, &themes, "terminal", "default")
            .await
            .unwrap();
        // A saved edit beats the generated Shape and Layout settings, which
        // set the same variables earlier in that layer.
        assert!(
            css.starts_with(
                "@layer sakka-settings {
"
            ),
            "{css}"
        );
        assert!(css.trim_end().ends_with('}'), "{css}");
        assert!(css.contains("--radius: 3px;"), "{css}");
    }

    #[tokio::test]
    async fn resolve_scope_css_reflects_dark_delta() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        write_theme_fixtures(&themes);
        let pool = sakka_db::test_support::pool().await;

        // A stored DARK override emits into the `[data-theme="dark"]` block,
        // parallel to the light `:root` overrides.
        let map: BTreeMap<String, String> =
            [("color.accent".to_string(), "#112233".to_string())].into();
        sakka_db::theme_configs::set(
            &pool,
            "terminal",
            "space.kernel",
            TOKENS_DARK_KEY,
            &serde_json::to_value(&map).unwrap(),
        )
        .await
        .unwrap();

        let css = resolve_scope_css(&pool, &themes, "terminal", "space.kernel")
            .await
            .unwrap();
        assert!(
            css.contains("[data-theme=\"dark\"]"),
            "dark block present: {css}"
        );
        assert!(
            css.contains("--accent: #112233;"),
            "dark override emitted: {css}"
        );
    }

    #[test]
    fn validate_overrides_enforces_vocabulary_and_safety() {
        let base = r##"{ "color": { "accent": { "$type":"color","$value":"#2563eb","$extensions":{"sakka":{"cssVar":"--accent"}} } } }"##;

        let ok: BTreeMap<String, String> =
            [("color.accent".to_string(), "#ffb000".to_string())].into();
        assert!(validate_overrides(base, None, &ok).is_ok());

        let unknown: BTreeMap<String, String> =
            [("color.ghost".to_string(), "#000000".to_string())].into();
        assert!(
            validate_overrides(base, None, &unknown).is_err(),
            "unknown path rejected"
        );

        let unsafe_val: BTreeMap<String, String> =
            [("color.accent".to_string(), "red;}x{y:z".to_string())].into();
        assert!(
            validate_overrides(base, None, &unsafe_val).is_err(),
            "unsafe value rejected"
        );
    }

    // ── select_theme_scopes: pure scope selection for the customization map ──

    fn assigned(pairs: &[(&str, &str)]) -> std::collections::HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn select_scopes_always_leads_with_site_wide() {
        let scopes =
            select_theme_scopes("editorial", "editorial", "editorial", &assigned(&[]), &[]);
        assert_eq!(scopes[0].0, "default");
        assert_eq!(scopes[0].1, ScopeKind::Site);
    }

    #[test]
    fn select_scopes_includes_homepage_only_when_it_renders_with_the_theme() {
        let a = assigned(&[("default", "vanilla-base")]);
        let ed = select_theme_scopes("editorial", "vanilla-base", "editorial", &a, &[]);
        assert!(
            ed.iter().any(|(s, _, _)| s == "homepage"),
            "editorial owns the homepage"
        );
        let term = select_theme_scopes("terminal", "vanilla-base", "editorial", &a, &[]);
        assert!(
            !term.iter().any(|(s, _, _)| s == "homepage"),
            "terminal does not"
        );
    }

    #[test]
    fn select_scopes_ignore_a_homepage_assignment() {
        // A homepage row is never read; only the homepage theme counts.
        let a = assigned(&[("default", "editorial"), ("homepage", "editorial")]);
        let ed = select_theme_scopes("editorial", "editorial", "terminal", &a, &[]);
        assert!(!ed.iter().any(|(s, _, _)| s == "homepage"));
        let ed = select_theme_scopes("editorial", "editorial", "editorial", &a, &[]);
        assert!(ed.iter().any(|(s, _, _)| s == "homepage"));
    }

    #[test]
    fn select_scopes_lists_only_spaces_rendering_with_the_theme() {
        // editorial is the default; politics overrides to terminal.
        let a = assigned(&[("default", "editorial"), ("space.politics", "terminal")]);
        let spaces = vec![
            ("news".to_string(), "News".to_string()), // inherits editorial
            ("politics".to_string(), "Politics".to_string()), // explicit terminal
            ("food".to_string(), "Food".to_string()), // inherits editorial
        ];
        let ed: Vec<String> =
            select_theme_scopes("editorial", "editorial", "editorial", &a, &spaces)
                .into_iter()
                .map(|(s, _, _)| s)
                .collect();
        assert!(ed.contains(&"space.news".to_string()));
        assert!(ed.contains(&"space.food".to_string()));
        assert!(!ed.contains(&"space.politics".to_string()));

        let term: Vec<String> =
            select_theme_scopes("terminal", "editorial", "editorial", &a, &spaces)
                .into_iter()
                .map(|(s, _, _)| s)
                .collect();
        assert!(term.contains(&"space.politics".to_string()));
        assert!(!term.contains(&"space.news".to_string()));
    }

    // ── collect_theme_overrides: DB-backed wiring ───────────────────────

    fn space_row(slug: &str, name: &str) -> sakka_db::spaces::SpaceRow {
        sakka_db::spaces::SpaceRow {
            slug: slug.to_string(),
            name: name.to_string(),
            description: None,
            theme: None,
            space_type: "blog".to_string(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: None,
            visibility: "public".parse().unwrap(),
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
        }
    }

    #[tokio::test]
    async fn collect_overrides_groups_deltas_by_scope_and_excludes_other_themes() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        write_theme_fixtures(&themes);
        let pool = sakka_db::test_support::pool().await;

        // terminal is the default theme; "kernel" inherits it, "paper" overrides to vanilla-base.
        sakka_db::theme_assignments::set(&pool, "space.paper", "vanilla-base")
            .await
            .unwrap();
        sakka_db::spaces::insert(&pool, &space_row("kernel", "Kernel"))
            .await
            .unwrap();
        sakka_db::spaces::insert(&pool, &space_row("paper", "Paper"))
            .await
            .unwrap();

        // A site-wide and a per-space override on terminal.
        set_delta(&pool, "terminal", "default", &[("color.accent", "#ffb000")]).await;
        set_delta(
            &pool,
            "terminal",
            "space.kernel",
            &[("color.accent", "#00ff88")],
        )
        .await;

        let site = crate::site_themes::SiteThemes {
            default: "terminal".into(),
            homepage: "terminal".into(),
        };
        let out = collect_theme_overrides(&pool, &themes, &site, "terminal")
            .await
            .unwrap();
        let by_scope: std::collections::HashMap<&str, &ScopeOverrideEntry> =
            out.scopes.iter().map(|s| (s.scope.as_str(), s)).collect();

        // Site-wide + kernel are present; paper (a different theme) is excluded.
        assert!(by_scope.contains_key("default"));
        assert!(by_scope.contains_key("space.kernel"));
        assert!(
            !by_scope.contains_key("space.paper"),
            "paper renders with vanilla-base, not terminal"
        );

        assert_eq!(by_scope["default"].overrides["color.accent"], "#ffb000");
        assert_eq!(
            by_scope["space.kernel"].overrides["color.accent"],
            "#00ff88"
        );
        // Base resolved values are present for diffing against.
        assert!(out.base.contains_key("color.accent"), "base values present");
    }

    /// An ornament glyph is a quoted CSS string, so "(" saves; the same value
    /// for an ordinary token is still refused.
    #[test]
    fn validate_overrides_lets_css_string_tokens_hold_brackets() {
        let base = r#"{
            "ornament": { "glyph": { "$type": "string", "$value": "", "$extensions": { "sakka": { "cssVar": "--ornament", "cssString": true } } } },
            "dimension": { "radius": { "$type": "dimension", "$value": "8px", "$extensions": { "sakka": { "cssVar": "--radius" } } } }
        }"#;
        let set = |path: &str, value: &str| -> BTreeMap<String, String> {
            [(path.to_string(), value.to_string())].into()
        };
        assert!(validate_overrides(base, None, &set("ornament.glyph", "(")).is_ok());
        assert!(validate_overrides(base, None, &set("dimension.radius", "(")).is_err());
    }

    /// The theme editor offers the Homepage scope for the theme the homepage
    /// renders with, which is the `site.homepage_theme` setting; a homepage
    /// row in `theme_assignments` is never read.
    #[tokio::test]
    async fn the_homepage_scope_follows_the_homepage_theme_setting() {
        let tmp = TempDir::new().unwrap();
        write_theme_fixtures(&tmp.path().join("themes"));
        let pool = sakka_db::test_support::pool().await;
        let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);
        sakka_db::theme_assignments::set(&state.pool, "homepage", "vanilla-base")
            .await
            .unwrap();
        sakka_db::settings::set(&state.pool, sakka_db::settings::HOMEPAGE_THEME, "terminal")
            .await
            .unwrap();
        let has_homepage =
            |overrides: &ThemeOverrides| overrides.scopes.iter().any(|s| s.scope == "homepage");

        let Json(terminal) = get_overrides(State(state.clone()), AxumPath("terminal".into()))
            .await
            .unwrap();
        let Json(vanilla) = get_overrides(State(state.clone()), AxumPath("vanilla-base".into()))
            .await
            .unwrap();

        assert!(has_homepage(&terminal), "terminal renders the homepage");
        assert!(!has_homepage(&vanilla), "the assignment row is not read");
    }
}
