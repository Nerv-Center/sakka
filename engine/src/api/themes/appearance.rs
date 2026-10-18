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
mod tests;
