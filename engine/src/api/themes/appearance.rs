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
use serde_json::Value;

use crate::api::auth::AuthUser;
use crate::api::themes::{SavedFlagScope, ScopedValueResponse};
use crate::api::{ApiError, validate_slug};
use crate::serve::AppState;
use sakka_content::render::manifest::ThemeManifest;
use sakka_content::render::tokens::is_safe_css_value;

use super::tokens::{ScopeQuery, validate_scope};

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
fn appearance_value_is_safe(value: &Value) -> bool {
    match value {
        Value::String(s) => is_safe_css_value(s),
        Value::Array(items) => items.iter().all(appearance_value_is_safe),
        Value::Object(map) => map.iter().all(|(k, v)| {
            // `backdrop` gets one field-specific rule: `image`/`video` are DOM
            // <img>/<video src> values, not CSS values (see
            // `backdrop_media_path_is_valid`) — every other field, at any
            // depth, keeps the generic CSS-value walk.
            if k == "backdrop" {
                backdrop_value_is_safe(v)
            } else {
                appearance_value_is_safe(v)
            }
        }),
        _ => true,
    }
}

/// The `backdrop` object's `image`/`video` fields are validated against
/// `backdrop_media_path_is_valid` instead of `is_safe_css_value`; every other
/// backdrop field (height, fade, mode, visible, …) keeps the generic
/// CSS-value walk via `appearance_value_is_safe`. Shared by the write-time
/// reject (`put_appearance`) and the emit-time drop (`resolve_scope_map`),
/// same as `appearance_value_is_safe` itself.
fn backdrop_value_is_safe(value: &Value) -> bool {
    let Value::Object(map) = value else {
        // Not an object shape (null, a stray scalar/array) — fall back to the
        // generic walk so a malformed `backdrop` still gets checked rather
        // than a free pass.
        return appearance_value_is_safe(value);
    };
    map.iter().all(|(k, v)| match (k.as_str(), v) {
        ("image", Value::String(s)) | ("video", Value::String(s)) => {
            s.is_empty() || backdrop_media_path_is_valid(s)
        }
        _ => appearance_value_is_safe(v),
    })
}

/// A backdrop object produces client DOM only when visible with media; used
/// to decide whether a backdrop-only background config is worth emitting.
fn backdrop_is_usable(b: &Value) -> bool {
    if b.get("visible").and_then(Value::as_bool) == Some(false) {
        return false;
    }
    let has = |k: &str| {
        b.get(k)
            .and_then(Value::as_str)
            .map(|s| !s.is_empty())
            .unwrap_or(false)
    };
    has("image") || has("video")
}

/// Serialized-size cap for an accepted background/decoration value.
/// Background/decoration values are small, hand-authored configs (an effect
/// plus a handful of layer fields); 64 KiB is generous headroom while
/// bounding the blob that gets re-serialized into `bg-config.js` /
/// `deco-config.js` on every public page load.
const MAX_APPEARANCE_VALUE_BYTES: usize = 64 * 1024;
/// Cap on total object-key + array-element count across an accepted value,
/// independent of string length — bounds JSON-walk and re-serialization cost.
const MAX_APPEARANCE_VALUE_NODES: usize = 512;
/// Cap on nesting depth for an accepted value. Real configs nest at most 2-3
/// levels (background → backdrop → field); 8 leaves ample headroom.
const MAX_APPEARANCE_VALUE_DEPTH: usize = 8;

/// Bound a background/decoration value's size and structural complexity
/// before it is accepted for storage. `appearance_value_is_safe` bounds each
/// individual string; this bounds the value's shape as a whole — otherwise a
/// write with thousands of individually-"safe" keys, deep nesting, or a
/// multi-megabyte payload would be accepted, stored, and then re-emitted into
/// every public page's `bg-config.js` / `deco-config.js`.
///
/// Traversal is iterative (not recursive): an attacker-controlled nesting
/// depth must not translate into our own call-stack depth, and the
/// node-count cap is enforced per-child as the stack is filled, so a huge
/// flat container is rejected without ever being fully expanded onto it.
fn appearance_value_within_limits(value: &Value) -> bool {
    let mut stack: Vec<(&Value, usize)> = vec![(value, 0)];
    let mut nodes = 0usize;
    while let Some((v, depth)) = stack.pop() {
        if depth > MAX_APPEARANCE_VALUE_DEPTH {
            return false;
        }
        match v {
            Value::Array(items) => {
                for item in items {
                    nodes += 1;
                    if nodes > MAX_APPEARANCE_VALUE_NODES {
                        return false;
                    }
                    stack.push((item, depth + 1));
                }
            }
            Value::Object(map) => {
                for item in map.values() {
                    nodes += 1;
                    if nodes > MAX_APPEARANCE_VALUE_NODES {
                        return false;
                    }
                    stack.push((item, depth + 1));
                }
            }
            _ => {}
        }
    }

    match serde_json::to_string(value) {
        Ok(s) => s.len() <= MAX_APPEARANCE_VALUE_BYTES,
        Err(_) => false,
    }
}

/// Validate a `backdrop.height` string against the grammar the reader
/// actually parses (`scaffold/themes/vanilla-base/static/backgrounds.js`):
/// `^\d{1,4}(\.\d+)?(vh|px|rem)$`, lowercase units only, no surrounding
/// whitespace, anchored start-to-end. A value the reader can't parse
/// silently falls back to its own default (`92vh`) — validating the same
/// grammar here, at the write boundary, means the editor and the served page
/// can no longer disagree about what was actually saved.
///
/// A resolved value of exactly `0` is also rejected: a zero-height backdrop
/// is never a meaningful choice, and unlike `vh` (which the reader clamps to
/// 20-200) a `px`/`rem` zero would silently render nothing.
///
/// Hand-rolled rather than via the `regex` crate: `regex` is a dependency of
/// `sakka-content`, not of this crate, and dependencies don't carry across
/// crates transitively — adding it here would mean touching `Cargo.toml` for
/// one call site, so a small manual parse stays self-contained instead.
fn backdrop_height_is_valid(height: &str) -> bool {
    const UNITS: [&str; 3] = ["vh", "px", "rem"];

    let Some(unit) = UNITS.iter().find(|u| height.ends_with(*u)) else {
        return false;
    };
    let number = &height[..height.len() - unit.len()];
    let (int_part, frac_part) = match number.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (number, None),
    };

    let is_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if int_part.len() > 4 || !is_digits(int_part) {
        return false;
    }
    if let Some(frac) = frac_part {
        if !is_digits(frac) {
            return false;
        }
    }

    let is_zero =
        int_part.bytes().all(|b| b == b'0') && frac_part.unwrap_or("0").bytes().all(|b| b == b'0');
    !is_zero
}

/// Validate a backdrop `image`/`video` value against the sink it actually
/// reaches. `backgrounds.js`'s `initBackdrop` assigns it straight to an
/// `<img>`/`<video>` element's `.src`: its `mediaUrl()` helper treats
/// anything matching `^(https?:|/)` as already a full URL and uses it
/// verbatim, otherwise prefixing `/media/`. So an absolute or
/// protocol-relative value here is fetched cross-origin on every public page
/// load (an off-site beacon/tracking vector) — not a CSS-breakout one.
/// `is_safe_css_value` checks the wrong thing for this field: it happily
/// accepts `https://tracker/x.png` (no CSS metacharacters) and rejects a
/// legitimate `hero@2x.png` (bare `@`).
///
/// Not `validate_media_filename` (`engine/src/api/mod.rs`) either — that
/// helper only rejects a *leading* slash, so `https://tracker/x.png` still
/// passes it (it doesn't start with `/`). Fine for its existing callers
/// (space cover / category icon, populated only from an upload); wrong here,
/// where blocking exactly that absolute form is the point.
///
/// Accepts a bare relative media path: ASCII letters, digits, `._-@()`, and
/// `/` for subdirectories. Rejects everything else — in particular any `:`
/// (rules out every URL scheme), any leading `/` (root- or protocol-relative),
/// and any `..` traversal sequence.
fn backdrop_media_path_is_valid(value: &str) -> bool {
    !value.starts_with('/')
        && !value.contains("..")
        && value.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'@' | b'(' | b')' | b'/')
        })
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
    let m = ThemeManifest::load(&themes_dir.join(theme))
        .ok()
        .flatten()?;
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
) -> Result<Json<ScopedValueResponse>, ApiError> {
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
    Ok(Json(ScopedValueResponse {
        value: resolved,
        value_override: own.unwrap_or(Value::Null),
    }))
}

async fn put_appearance(
    state: &Arc<AppState>,
    auth: &AuthUser,
    name: &str,
    scope: &str,
    key: &str,
    body: Value,
) -> Result<Json<SavedFlagScope>, ApiError> {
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
    if !cleared && !appearance_value_within_limits(&body) {
        return Err(ApiError::bad_request(
            "appearance value is too large or deeply nested",
        ));
    }
    if !cleared && key == BACKGROUND_KEY {
        let invalid_height = body
            .get("backdrop")
            .and_then(Value::as_object)
            .and_then(|b| b.get("height"))
            .and_then(Value::as_str)
            .map(|h| !h.is_empty() && !backdrop_height_is_valid(h))
            .unwrap_or(false);
        if invalid_height {
            return Err(ApiError::bad_request(
                "backdrop height must match \\d{1,4}(.\\d+)?(vh|px|rem) and be non-zero",
            ));
        }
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
    Ok(Json(SavedFlagScope {
        saved: !cleared,
        scope: scope.to_string(),
    }))
}

// ── Axum handlers ──────────────────────────────────────────────────────────

/// `GET /api/themes/{name}/background?scope=…` — resolved background value
/// plus this scope's own override (if any). **Public**.
pub async fn get_background(
    State(s): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<ScopeQuery>,
) -> Result<Json<ScopedValueResponse>, ApiError> {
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
) -> Result<Json<SavedFlagScope>, ApiError> {
    put_appearance(&s, &a, &name, &q.scope, BACKGROUND_KEY, b).await
}

/// `GET /api/themes/{name}/decoration?scope=…` — resolved decoration value
/// plus this scope's own override (if any). **Public**.
pub async fn get_decoration(
    State(s): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<ScopeQuery>,
) -> Result<Json<ScopedValueResponse>, ApiError> {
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
) -> Result<Json<SavedFlagScope>, ApiError> {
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
            .await?
            .into_iter()
            .collect();
    let default_theme = sakka_db::theme_assignments::get_default(pool).await?;

    let mut scopes = vec!["default".to_string(), "homepage".to_string()];
    for r in sakka_db::spaces::list(pool).await? {
        scopes.push(format!("space.{}", r.slug));
    }

    // Theme assigned to each scope (explicit assignment or the site default).
    let scope_theme: Vec<(String, String)> = scopes
        .iter()
        .map(|scope| {
            let theme = assigned
                .get(scope)
                .cloned()
                .unwrap_or_else(|| default_theme.clone());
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
    let overrides = sakka_db::theme_configs::get_many_for_key(pool, key, &pairs).await?;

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
            .or_else(|| {
                overrides
                    .get(&(theme.clone(), "default".to_string()))
                    .cloned()
            })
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
    use serde_json::json;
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
        let pool = sakka_db::test_support::pool().await;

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

        let map = resolve_scope_map(&pool, &themes, BACKGROUND_KEY)
            .await
            .unwrap();
        let v = map
            .get("default")
            .expect("backdrop-only scope must be kept");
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
        let map = resolve_scope_map(&pool, &themes, BACKGROUND_KEY)
            .await
            .unwrap();
        assert!(
            map.get("default").is_none(),
            "hidden backdrop is not emitted"
        );
    }

    #[tokio::test]
    async fn resolve_background_cascades_default_then_space() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        write_theme(&themes);
        let pool = sakka_db::test_support::pool().await;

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
            card_source: None,
            card_animation: None,
        }
    }

    #[tokio::test]
    async fn resolve_scope_map_theme_aware_filters_none() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        write_theme(&themes); // cosmos: effect = "starfield"
        write_terminal_theme(&themes); // terminal: effect = "none"
        let pool = sakka_db::test_support::pool().await;

        // cosmos is the site default (→ "default" and "homepage" scopes use it).
        sakka_db::theme_assignments::set(&pool, "default", "cosmos")
            .await
            .unwrap();
        // The "kernel" space is assigned the terminal theme (effect = none → excluded).
        sakka_db::theme_assignments::set(&pool, "space.kernel", "terminal")
            .await
            .unwrap();
        sakka_db::spaces::insert(&pool, &space_row("kernel"))
            .await
            .unwrap();

        let map = resolve_scope_map(&pool, &themes, BACKGROUND_KEY)
            .await
            .unwrap();

        // "default" scope → cosmos → starfield → included
        assert!(
            map.contains_key("default"),
            "default (cosmos/starfield) should be included"
        );
        assert_eq!(
            map["default"].get("effect").and_then(|e| e.as_str()),
            Some("starfield"),
        );
        // "space.kernel" → terminal → none → excluded
        assert!(
            !map.contains_key("space.kernel"),
            "terminal/none should be excluded"
        );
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
        assert!(!appearance_value_is_safe(
            &json!({"effect": "x; } body{display:none"})
        ));
        assert!(!appearance_value_is_safe(
            &json!([{"customSize": "1px;} html{}"}])
        ));
        assert!(!appearance_value_is_safe(&json!({"target": "<script>"})));
    }

    // ── appearance_value_within_limits (FINDING 8: size/key-count/depth cap) ──

    #[test]
    fn appearance_value_within_limits_rejects_many_keys_accepts_normal_backdrop() {
        // Thousands of individually-valid short keys must still be rejected
        // as a whole — `appearance_value_is_safe` alone would accept this,
        // since every leaf string is short and injection-free.
        let mut huge = serde_json::Map::new();
        for i in 0..5000 {
            huge.insert(format!("k{i}"), json!(1));
        }
        let huge = Value::Object(huge);
        assert!(
            appearance_value_is_safe(&huge),
            "every leaf is individually safe"
        );
        assert!(
            !appearance_value_within_limits(&huge),
            "thousands of keys must be rejected by the size/count cap"
        );

        // A normal backdrop-carrying background blob is unaffected.
        let normal = json!({
            "effect": "none",
            "backdrop": { "image": "test-mascot.png", "height": "80vh",
                          "fade": "medium", "mode": "scroll", "visible": true }
        });
        assert!(
            appearance_value_within_limits(&normal),
            "a normal backdrop blob must pass"
        );
    }

    #[test]
    fn appearance_value_within_limits_rejects_deep_nesting() {
        // 20 levels of nesting exceeds the depth cap even though each level
        // has exactly one key (node count stays tiny).
        let mut v = json!("leaf");
        for _ in 0..20 {
            v = json!({ "n": v });
        }
        assert!(
            !appearance_value_within_limits(&v),
            "excess nesting depth must be rejected"
        );
    }

    #[test]
    fn appearance_value_within_limits_rejects_oversized_bytes() {
        // 400 keys stays under the 512-node cap, isolating the byte-size cap:
        // each ~200-char value is individually well under the 256-char
        // per-string limit, but 400 of them serialize past 64 KiB together.
        let mut big = serde_json::Map::new();
        for i in 0..400 {
            big.insert(format!("k{i}"), json!("x".repeat(200)));
        }
        let big = Value::Object(big);
        assert!(
            appearance_value_is_safe(&big),
            "every leaf string is under the 256-char cap"
        );
        assert!(
            !appearance_value_within_limits(&big),
            "oversized serialized value must be rejected by the byte cap"
        );
    }

    // ── backdrop_height_is_valid (FINDING 5-server: write-boundary height grammar) ──

    #[test]
    fn backdrop_height_is_valid_matches_reader_grammar() {
        for v in ["92vh", "600px", "40rem"] {
            assert!(backdrop_height_is_valid(v), "should accept {v:?}");
        }
        for v in ["100%", "92VH", "0px", "calc(100vh - 4rem)"] {
            assert!(!backdrop_height_is_valid(v), "should reject {v:?}");
        }
    }

    #[test]
    fn backdrop_height_is_valid_rejects_other_zero_and_malformed_forms() {
        for v in [
            "0vh", "0rem", "0.0px", "00vh", ".5vh", "92.vh", "12345px", "",
        ] {
            assert!(!backdrop_height_is_valid(v), "should reject {v:?}");
        }
        // A tiny but genuinely non-zero height is accepted.
        assert!(
            backdrop_height_is_valid("0.5vh"),
            "0.5vh is non-zero, should accept"
        );
    }

    // ── put_appearance write-boundary integration (FINDING 5-server + 8) ──

    async fn put_test_state(tmp: &std::path::Path) -> Arc<AppState> {
        std::fs::create_dir_all(tmp.join("themes").join("cosmos")).unwrap();
        let pool = sakka_db::test_support::pool().await;
        Arc::new(crate::serve::test_app_state(tmp, pool).await)
    }

    fn test_auth() -> AuthUser {
        AuthUser {
            id: 1,
            username: "tester".to_string(),
            role: "admin".to_string(),
        }
    }

    #[tokio::test]
    async fn put_background_rejects_invalid_backdrop_height_at_write_boundary() {
        let tmp = TempDir::new().unwrap();
        let state = put_test_state(tmp.path()).await;
        let auth = test_auth();

        // Grammar-invalid heights are rejected before ever reaching storage.
        for bad_height in ["100%", "92VH", "0px", "calc(100vh - 4rem)"] {
            let body = json!({
                "effect": "none",
                "backdrop": { "image": "mascot.png", "height": bad_height, "visible": true }
            });
            let err = put_appearance(&state, &auth, "cosmos", "default", BACKGROUND_KEY, body)
                .await
                .expect_err(&format!("height {bad_height:?} must be rejected"));
            assert_eq!(err.status(), axum::http::StatusCode::BAD_REQUEST);
        }
        assert!(
            sakka_db::theme_configs::get(&state.pool, "cosmos", "default", BACKGROUND_KEY)
                .await
                .unwrap()
                .is_none(),
            "no rejected write may have reached storage"
        );

        // A grammar-valid height is accepted and actually persisted.
        let good = json!({
            "effect": "none",
            "backdrop": { "image": "mascot.png", "height": "80vh", "visible": true }
        });
        let _ = put_appearance(&state, &auth, "cosmos", "default", BACKGROUND_KEY, good)
            .await
            .expect("valid backdrop height must be accepted");
        let stored = sakka_db::theme_configs::get(&state.pool, "cosmos", "default", BACKGROUND_KEY)
            .await
            .unwrap()
            .expect("value stored");
        assert_eq!(
            stored.pointer("/backdrop/height").and_then(Value::as_str),
            Some("80vh")
        );
    }

    #[tokio::test]
    async fn put_background_ignores_height_when_absent_or_empty() {
        let tmp = TempDir::new().unwrap();
        let state = put_test_state(tmp.path()).await;
        let auth = test_auth();

        // No `backdrop` object at all — untouched by the new check.
        let no_backdrop = json!({ "effect": "starfield" });
        let _ = put_appearance(
            &state,
            &auth,
            "cosmos",
            "default",
            BACKGROUND_KEY,
            no_backdrop,
        )
        .await
        .expect("a background without backdrop must be unaffected");

        // `backdrop.height` present but empty — treated as "unset", not rejected.
        let empty_height = json!({
            "effect": "none",
            "backdrop": { "image": "mascot.png", "height": "", "visible": true }
        });
        let _ = put_appearance(
            &state,
            &auth,
            "cosmos",
            "default",
            BACKGROUND_KEY,
            empty_height,
        )
        .await
        .expect("an empty backdrop height must not be rejected");
    }

    #[tokio::test]
    async fn put_background_rejects_oversized_value_at_write_boundary() {
        let tmp = TempDir::new().unwrap();
        let state = put_test_state(tmp.path()).await;
        let auth = test_auth();

        // Thousands of short, individually-valid keys must be rejected as a whole.
        let mut huge = serde_json::Map::new();
        for i in 0..5000 {
            huge.insert(format!("k{i}"), json!("v"));
        }
        let err = put_appearance(
            &state,
            &auth,
            "cosmos",
            "default",
            BACKGROUND_KEY,
            Value::Object(huge),
        )
        .await
        .expect_err("oversized value must be rejected");
        assert_eq!(err.status(), axum::http::StatusCode::BAD_REQUEST);

        // A normal backdrop-carrying background blob is unaffected.
        let normal = json!({
            "effect": "none",
            "backdrop": { "image": "mascot.png", "height": "80vh", "fade": "medium",
                          "mode": "scroll", "visible": true }
        });
        let _ = put_appearance(&state, &auth, "cosmos", "default", BACKGROUND_KEY, normal)
            .await
            .expect("normal backdrop blob must be accepted");
    }

    // ── backdrop_media_path_is_valid (FINDING 3: backdrop.image/video reach a
    // DOM <img>/<video src>, not a CSS value — is_safe_css_value is the wrong
    // check for them) ──

    #[test]
    fn backdrop_media_path_is_valid_matches_dom_src_sink() {
        // A real retina-suffix filename must be accepted — is_safe_css_value
        // rejected it solely because of the bare '@', which is meaningless in
        // a DOM `.src` sink.
        assert!(backdrop_media_path_is_valid("hero@2x.png"));
        assert!(
            backdrop_media_path_is_valid("bg/hero.png"),
            "subdirectories are allowed"
        );

        // `..` traversal sequences are rejected — even though the browser would
        // normalize `/media/../` off-origin, a media reference has no business
        // climbing out of the media root.
        assert!(
            !backdrop_media_path_is_valid("../../../etc/passwd"),
            "traversal is rejected"
        );
        assert!(
            !backdrop_media_path_is_valid("bg/../secret.png"),
            "embedded traversal is rejected"
        );

        // Protocol-relative and absolute URLs must be rejected — backgrounds.js's
        // mediaUrl() treats anything matching ^(https?:|/) as already a full URL
        // and uses it verbatim, so these are an off-site fetch on every visitor's
        // page load. is_safe_css_value accepted both (no CSS metacharacters).
        assert!(!backdrop_media_path_is_valid("//evil.example/beacon.gif"));
        assert!(!backdrop_media_path_is_valid("https://tracker/x.png"));
        assert!(!backdrop_media_path_is_valid("http://tracker/x.png"));
    }

    #[test]
    fn appearance_value_is_safe_applies_backdrop_media_rule_not_css_rule() {
        // Through the actual write-boundary guard (not just the leaf helper):
        // a background value carrying a retina-suffix backdrop image passes...
        assert!(appearance_value_is_safe(&json!({
            "effect": "none",
            "backdrop": { "image": "hero@2x.png", "visible": true }
        })));
        // ...but the identical '@' in a non-backdrop field is still CSS-unsafe
        // (rejected) — the relaxed rule is scoped to backdrop.image/video only.
        assert!(!appearance_value_is_safe(
            &json!({"effect": "x@import evil"})
        ));
        // An off-site backdrop.video is rejected even though it carries no CSS
        // metacharacter at all.
        assert!(!appearance_value_is_safe(&json!({
            "effect": "none",
            "backdrop": { "video": "https://tracker.example/beacon.mp4", "visible": true }
        })));
    }

    #[tokio::test]
    async fn put_background_accepts_at_sign_rejects_offsite_backdrop_media_at_write_boundary() {
        let tmp = TempDir::new().unwrap();
        let state = put_test_state(tmp.path()).await;
        let auth = test_auth();

        // A legitimate retina-suffix filename — previously rejected by
        // is_safe_css_value solely because of the '@'.
        let good = json!({
            "effect": "none",
            "backdrop": { "image": "hero@2x.png", "visible": true }
        });
        let _ = put_appearance(&state, &auth, "cosmos", "default", BACKGROUND_KEY, good)
            .await
            .expect("a retina-suffix backdrop image must be accepted");
        let stored = sakka_db::theme_configs::get(&state.pool, "cosmos", "default", BACKGROUND_KEY)
            .await
            .unwrap()
            .expect("value stored");
        assert_eq!(
            stored.pointer("/backdrop/image").and_then(Value::as_str),
            Some("hero@2x.png")
        );

        // Off-site / protocol-relative backdrop media — previously ACCEPTED by
        // is_safe_css_value (no CSS metacharacters), an off-site beacon vector
        // fetched on every public visitor's page load.
        for bad_media in ["//evil.example/beacon.gif", "https://tracker.example/x.png"] {
            let body = json!({
                "effect": "none",
                "backdrop": { "image": bad_media, "visible": true }
            });
            let err = put_appearance(&state, &auth, "cosmos", "default", BACKGROUND_KEY, body)
                .await
                .expect_err(&format!(
                    "off-site backdrop image {bad_media:?} must be rejected"
                ));
            assert_eq!(err.status(), axum::http::StatusCode::BAD_REQUEST);
        }

        // A normal relative path with a subdirectory is accepted.
        let good_subdir = json!({
            "effect": "none",
            "backdrop": { "image": "bg/hero.png", "visible": true }
        });
        let _ = put_appearance(
            &state,
            &auth,
            "cosmos",
            "default",
            BACKGROUND_KEY,
            good_subdir,
        )
        .await
        .expect("a plain relative backdrop path must be accepted");
    }

    #[tokio::test]
    async fn resolve_scope_map_drops_css_unsafe_values() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        write_theme(&themes); // cosmos
        let pool = sakka_db::test_support::pool().await;
        sakka_db::theme_assignments::set(&pool, "default", "cosmos")
            .await
            .unwrap();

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

        let map = resolve_scope_map(&pool, &themes, BACKGROUND_KEY)
            .await
            .unwrap();
        assert!(
            !map.contains_key("default"),
            "a scope with CSS-unsafe strings must be dropped from the emitted config",
        );
    }
    #[tokio::test]
    async fn resolve_scope_map_propagates_database_failure() {
        let pool = sakka_db::test_support::pool().await;
        pool.close().await;
        assert!(
            resolve_scope_map(&pool, Path::new("."), BACKGROUND_KEY)
                .await
                .is_err()
        );
    }
}
