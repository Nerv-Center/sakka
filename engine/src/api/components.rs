use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Serialize;
use std::collections::HashMap;

use serde::Deserialize;

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use super::{require_admin, ApiError};
use serde_json;

#[derive(Deserialize)]
pub struct ThemeQuery {
    /// Theme slug to scope component config. Defaults to the active theme.
    pub theme: Option<String>,
}

/// Resolve the theme slug: explicit param > default assignment > built-in.
async fn resolve_theme(pool: &sakka_db::Pool, query_theme: Option<&str>) -> String {
    if let Some(t) = query_theme {
        if !t.is_empty() {
            return t.to_string();
        }
    }
    sakka_db::theme_assignments::get_default(pool)
        .await
        .unwrap_or_else(|_| sakka_db::theme_assignments::BUILTIN_THEME.to_string())
}

/// Escape HTML special characters in user-supplied text before
/// interpolation into fixture HTML.
fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(c),
        }
    }
    out
}

// ── Value kinds ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy)]
enum ValueKind {
    /// Whole number within an inclusive range.
    Integer { min: i32, max: i32 },
    /// Decimal number within an inclusive range (e.g. blur stdDeviation).
    Float { min: f64, max: f64 },
    /// CSS hex color: `#rgb` or `#rrggbb`, case-insensitive.
    HexColor,
    /// Arbitrary UTF-8 text up to `max_len` bytes.
    Text { max_len: usize },
    /// One of a fixed set of string variants.
    Enum { variants: &'static [&'static str] },
    /// Either empty string or a `data:image/...;base64,...` URL.
    /// Validated to prevent CSS injection via the placeholder-image var.
    DataUrlOrEmpty,
    /// JSON object with string keys and string values, up to `max_len` bytes.
    /// Used for locale maps like `{"en":"Spoiler","ja":"ネタバレ"}`.
    JsonStringMap { max_len: usize },
}

impl ValueKind {
    fn validate(self, value: &str) -> bool {
        match self {
            ValueKind::Integer { min, max } => value
                .trim()
                .parse::<i32>()
                .is_ok_and(|n| n >= min && n <= max),
            ValueKind::Float { min, max } => value
                .trim()
                .parse::<f64>()
                .is_ok_and(|n| n >= min && n <= max),
            ValueKind::HexColor => {
                let v = value.trim();
                v.starts_with('#') && {
                    let hex = &v[1..];
                    (hex.len() == 3 || hex.len() == 6)
                        && hex.chars().all(|c| c.is_ascii_hexdigit())
                }
            }
            ValueKind::Text { max_len } => value.len() <= max_len,
            ValueKind::Enum { variants } => variants.contains(&value.trim()),
            ValueKind::DataUrlOrEmpty => {
                value.is_empty() || {
                    // Must be data:image/...;base64,<base64chars> — no CSS injection possible.
                    value.starts_with("data:image/")
                        && value.contains(";base64,")
                        && value.split(";base64,").nth(1)
                            .is_some_and(|b64| b64.chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '='))
                }
            }
            ValueKind::JsonStringMap { max_len } => {
                value.len() <= max_len && {
                    serde_json::from_str::<HashMap<String, String>>(value).is_ok()
                }
            }
        }
    }

    fn error_msg(self, key: &str) -> String {
        match self {
            ValueKind::Integer { min, max } =>
                format!("'{key}' must be an integer between {min} and {max}"),
            ValueKind::Float { min, max } =>
                format!("'{key}' must be a number between {min} and {max}"),
            ValueKind::HexColor =>
                format!("'{key}' must be a hex color (#rgb or #rrggbb)"),
            ValueKind::Text { max_len } =>
                format!("'{key}' must be at most {max_len} bytes"),
            ValueKind::Enum { variants } =>
                format!("'{key}' must be one of: {}", variants.join(", ")),
            ValueKind::DataUrlOrEmpty =>
                format!("'{key}' must be empty or a base64 data:image/... URL"),
            ValueKind::JsonStringMap { max_len } =>
                format!("'{key}' must be a JSON object with string values, at most {max_len} bytes"),
        }
    }
}

// ── Component registry ────────────────────────────────────────────────────────

struct KeyDef {
    key:     &'static str,
    kind:    ValueKind,
    /// Fallback used when the DB row is missing (shouldn't happen post-migration).
    default: &'static str,
}

struct ComponentDef {
    name:        &'static str,
    label:       &'static str,
    icon:        &'static str,
    description: &'static str,
    keys:        &'static [KeyDef],
}

/// All built-in components. Add new components here — handlers are generic
/// over this slice and require no other changes (except a fixture arm below).
static COMPONENTS: &[ComponentDef] = &[
    ComponentDef {
        name:        "spoiler",
        label:       "Spoiler",
        icon:        "i-carbon-view-off",
        description: "Hides content behind a blur or black-box overlay until the reader reveals it.",
        keys: &[
            KeyDef { key: "blur_amount",          kind: ValueKind::Integer { min: 1,  max: 30 }, default: "10"      },
            KeyDef { key: "mosaic_block_size",    kind: ValueKind::Integer { min: 4,  max: 40 }, default: "10"      },
            KeyDef { key: "censor_blur",          kind: ValueKind::Float   { min: 0.0, max: 8.0 }, default: "1.5"   },
            KeyDef { key: "placeholder_bg",       kind: ValueKind::HexColor,                     default: "#111111"  },
            KeyDef { key: "placeholder_fg",       kind: ValueKind::HexColor,                     default: "#ffffff"  },
            KeyDef { key: "reveal_label",         kind: ValueKind::Text { max_len: 200 },        default: "⚠ Spoiler — click to reveal" },
            KeyDef { key: "reveal_preset",        kind: ValueKind::Enum { variants: &["spoiler", "nsfw", "content_warning", "answer", "hidden", "custom"] }, default: "spoiler" },
            KeyDef { key: "reveal_icon",          kind: ValueKind::Text { max_len: 100 },        default: "⚠️" },
            KeyDef { key: "reveal_translations",  kind: ValueKind::JsonStringMap { max_len: 4000 }, default: "{}" },
            KeyDef { key: "placeholder_pattern",  kind: ValueKind::Enum { variants: &["none", "stripes", "crosshatch", "dots", "image"] }, default: "none" },
            KeyDef { key: "placeholder_image",    kind: ValueKind::DataUrlOrEmpty,               default: ""         },
        ],
    },
    ComponentDef {
        name:        "carousel",
        label:       "Carousel",
        icon:        "i-carbon-carousel-horizontal",
        description: "Swipeable image carousel with navigation arrows, dots, and optional autoplay.",
        keys: &[
            KeyDef { key: "transition_speed", kind: ValueKind::Integer { min: 100, max: 1000 }, default: "300"   },
            KeyDef { key: "show_arrows",      kind: ValueKind::Enum { variants: &["true", "false"] }, default: "true" },
            KeyDef { key: "show_dots",        kind: ValueKind::Enum { variants: &["true", "false"] }, default: "true" },
            KeyDef { key: "max_height",       kind: ValueKind::Integer { min: 200, max: 1000 }, default: "500"   },
            KeyDef { key: "object_fit",       kind: ValueKind::Enum { variants: &["cover", "contain", "fill"] }, default: "contain" },
        ],
    },
    ComponentDef {
        name:        "compare",
        label:       "Compare",
        icon:        "i-carbon-compare",
        description: "Before/after image comparison slider with a draggable handle.",
        keys: &[
            KeyDef { key: "handle_color", kind: ValueKind::HexColor,                                   default: "#ffffff" },
            KeyDef { key: "handle_width", kind: ValueKind::Integer { min: 1, max: 6 },                 default: "3"       },
            KeyDef { key: "show_labels",  kind: ValueKind::Enum { variants: &["true", "false"] },      default: "true"    },
        ],
    },
    ComponentDef {
        name:        "figure",
        label:       "Figure",
        icon:        "i-sakka-figure",
        description: "Visual frame treatment for images with captions.",
        keys: &[
            KeyDef { key: "style",        kind: ValueKind::Enum { variants: &["none", "shadow", "polaroid", "editorial", "vintage"] }, default: "none" },
            KeyDef { key: "caption_align", kind: ValueKind::Enum { variants: &["center", "left", "right"] }, default: "center" },
        ],
    },
    ComponentDef {
        name:        "cards",
        label:       "Cards",
        icon:        "i-carbon-tile",
        description: "Depth, border, and image treatment for post cards, space cards, and other card-style elements. Shape comes from the global Shape preset.",
        keys: &[
            KeyDef { key: "depth",        kind: ValueKind::Enum { variants: &["flat", "subtle", "elevated"] }, default: "subtle"  },
            KeyDef { key: "borders",      kind: ValueKind::Enum { variants: &["none", "hairline", "visible"] }, default: "hairline" },
            KeyDef { key: "image_style",  kind: ValueKind::Enum { variants: &["none", "glass", "dominant", "banner", "tint", "cutout"] }, default: "dominant" },
        ],
    },
    ComponentDef {
        name:        "shape",
        label:       "Shape",
        icon:        "i-carbon-shape-join",
        description: "Global border radius preset. Applies to cards, buttons, inputs, tags, and other UI elements.",
        keys: &[
            KeyDef { key: "preset", kind: ValueKind::Enum { variants: &["sharp", "soft", "rounded"] }, default: "soft" },
        ],
    },
    ComponentDef {
        name:        "buttons",
        label:       "Buttons",
        icon:        "i-carbon-touch-1",
        description: "Depth and border treatment for buttons. Shape comes from the global Shape preset.",
        keys: &[
            KeyDef { key: "depth",   kind: ValueKind::Enum { variants: &["flat", "subtle", "raised"] }, default: "subtle" },
            KeyDef { key: "borders", kind: ValueKind::Enum { variants: &["none", "hairline", "visible"] }, default: "hairline" },
        ],
    },
];

fn find_component(name: &str) -> Option<&'static ComponentDef> {
    COMPONENTS.iter().find(|c| c.name == name)
}

/// Load a theme's manifest `[components]` defaults (empty when the theme has
/// no manifest or declares none).
async fn manifest_components(
    project_dir: &std::path::Path,
    theme: &str,
) -> std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>> {
    sakka_content::render::manifest::ThemeManifest::load(&project_dir.join("themes").join(theme))
        .ok()
        .flatten()
        .map(|m| m.components)
        .unwrap_or_default()
}

/// Effective value for one key — the chrome cascade: DB per-theme override →
/// theme-manifest default (only when it validates against the registry) →
/// registry builtin.
fn resolve_key(
    kd: &KeyDef,
    db: &serde_json::Value,
    manifest: Option<&std::collections::BTreeMap<String, String>>,
) -> String {
    if let Some(v) = db.get(kd.key).and_then(|v| v.as_str()) {
        return v.to_string();
    }
    if let Some(mv) = manifest.and_then(|m| m.get(kd.key)) {
        if kd.kind.validate(mv) {
            return mv.clone();
        }
    }
    kd.default.to_string()
}

/// Where [`resolve_key`]'s answer came from — the visible-source leg.
fn resolve_source(
    kd: &KeyDef,
    db: &serde_json::Value,
    manifest: Option<&std::collections::BTreeMap<String, String>>,
) -> &'static str {
    if db.get(kd.key).and_then(|v| v.as_str()).is_some() {
        return "instance";
    }
    if let Some(mv) = manifest.and_then(|m| m.get(kd.key)) {
        if kd.kind.validate(mv) {
            return "theme";
        }
    }
    "builtin"
}

/// GET/PUT response: effective values, each value's provenance, and what each
/// key becomes on reset (the no-override resolution).
#[derive(Debug, Serialize)]
pub struct ComponentConfigState {
    pub values: HashMap<String, String>,
    pub sources: HashMap<String, &'static str>,
    pub inherited: HashMap<String, String>,
}

fn config_state(
    def: &'static ComponentDef,
    db: &serde_json::Value,
    manifest: Option<&std::collections::BTreeMap<String, String>>,
) -> ComponentConfigState {
    let empty = serde_json::Value::Object(serde_json::Map::new());
    let mut values = HashMap::new();
    let mut sources = HashMap::new();
    let mut inherited = HashMap::new();
    for kd in def.keys {
        values.insert(kd.key.to_string(), resolve_key(kd, db, manifest));
        sources.insert(kd.key.to_string(), resolve_source(kd, db, manifest));
        inherited.insert(kd.key.to_string(), resolve_key(kd, &empty, manifest));
    }
    ComponentConfigState { values, sources, inherited }
}

// ── API response type ─────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Clone)]
pub struct ComponentInfo {
    pub name:        String,
    pub label:       String,
    pub icon:        String,
    pub description: String,
}

// ── Handlers ─────────────────────────────────────────────────────────────────

/// `GET /api/components` — list all registered UI components.
pub async fn list_components() -> Json<Vec<ComponentInfo>> {
    Json(COMPONENTS.iter().map(|c| ComponentInfo {
        name:        c.name.to_string(),
        label:       c.label.to_string(),
        icon:        c.icon.to_string(),
        description: c.description.to_string(),
    }).collect())
}

/// `GET /api/components/:name/config?theme=<slug>` — read config for a component.
///
/// Returns the effective values plus each value's provenance
/// (instance / theme / builtin) and the value a reset would restore.
pub async fn get_config(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    axum::extract::Query(query): axum::extract::Query<ThemeQuery>,
) -> Result<Json<ComponentConfigState>, ApiError> {
    let Some(def) = find_component(&name) else {
        return Err(ApiError::not_found(format!("unknown component: {name}")));
    };

    let theme = resolve_theme(&state.pool, query.theme.as_deref()).await;
    let overrides = sakka_db::theme_configs::get(&state.pool, &theme, "component", &name)
        .await?
        .unwrap_or_default();
    let mc = manifest_components(&state.project_dir, &theme).await;

    Ok(Json(config_state(def, &overrides, mc.get(&name))))
}

/// `PUT /api/components/:name/config?theme=<slug>` body — partial: `set`
/// entries become per-theme overrides; `reset` names revert keys to
/// inheritance (theme manifest else builtin).
#[derive(Deserialize)]
pub struct ComponentConfigPatch {
    #[serde(default)]
    pub set: HashMap<String, String>,
    #[serde(default)]
    pub reset: Vec<String>,
}

/// `PUT /api/components/:name/config?theme=<slug>` — validate and write config.
///
/// All keys and values are validated against the registry before any write
/// is performed — the operation is all-or-nothing.
pub async fn update_config(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(name): Path<String>,
    axum::extract::Query(query): axum::extract::Query<ThemeQuery>,
    Json(body): Json<ComponentConfigPatch>,
) -> Result<Json<ComponentConfigState>, ApiError> {
    require_admin(&user)?;

    let Some(def) = find_component(&name) else {
        return Err(ApiError::not_found(format!("unknown component: {name}")));
    };

    // Validate everything before writing anything.
    for (key, val) in &body.set {
        let Some(kd) = def.keys.iter().find(|k| k.key == key.as_str()) else {
            return Err(ApiError::bad_request(format!(
                "unknown config key for component '{name}': {key}"
            )));
        };
        if !kd.kind.validate(val) {
            return Err(ApiError::bad_request(kd.kind.error_msg(key)));
        }
    }
    for key in &body.reset {
        if !def.keys.iter().any(|k| k.key == key.as_str()) {
            return Err(ApiError::bad_request(format!(
                "unknown config key for component '{name}': {key}"
            )));
        }
    }

    let theme = resolve_theme(&state.pool, query.theme.as_deref()).await;

    // Existing overrides → apply set → drop reset keys.
    let mut config_obj = serde_json::Map::new();
    if let Some(existing) = sakka_db::theme_configs::get(&state.pool, &theme, "component", &name).await? {
        if let serde_json::Value::Object(map) = existing {
            config_obj = map;
        }
    }
    for (key, val) in &body.set {
        config_obj.insert(key.clone(), serde_json::Value::String(val.clone()));
    }
    for key in &body.reset {
        config_obj.remove(key.as_str());
    }

    if config_obj.is_empty() {
        // No overrides left — the row itself means "overridden", so drop it.
        sakka_db::theme_configs::delete(&state.pool, &theme, "component", &name).await?;
    } else {
        sakka_db::theme_configs::set(
            &state.pool, &theme, "component", &name,
            &serde_json::Value::Object(config_obj),
        ).await?;
    }

    // Re-read and return current state (same cascade as get_config).
    let overrides = sakka_db::theme_configs::get(&state.pool, &theme, "component", &name)
        .await?
        .unwrap_or_default();
    let mc = manifest_components(&state.project_dir, &theme).await;
    Ok(Json(config_state(def, &overrides, mc.get(&name))))
}

/// `GET /api/components/:name/fixture` — minimal HTML preview page.
///
/// Served public (no auth) so it can load in an iframe.
/// Inlines current DB values so the preview reflects live config without a build.
///
/// Adding component #2: add a match arm here pointing to its fixture function.
pub async fn fixture(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<Response, ApiError> {
    match name.as_str() {
        "spoiler"  => spoiler_fixture(&state).await,
        "carousel" => carousel_fixture(&state).await,
        "compare"  => compare_fixture(&state).await,
        "figure"   => figure_fixture(&state).await,
        "cards"    => cards_fixture(&state).await,
        _ => Err(ApiError::not_found(format!("unknown component: {name}"))),
    }
}

// ── Preview asset helpers ────────────────────────────────────────────────────

/// Base directory for preview assets (relative to server working directory).
const PREVIEW_DIR: &str = "public/static/preview";

/// Returns an `<img>` tag if the file exists, otherwise a gradient placeholder.
fn preview_img(filename: &str, alt: &str, gradient: &str, label: &str) -> String {
    let path = std::path::Path::new(PREVIEW_DIR).join(filename);
    if path.exists() {
        format!(r#"<img src="/static/preview/{filename}" alt="{alt}">"#)
    } else {
        format!(
            r#"<div style="width:100%;aspect-ratio:16/9;background:{gradient};display:flex;align-items:center;justify-content:center;color:#fff;font-size:1.5rem;border-radius:6px;">{label}</div>"#
        )
    }
}

/// Returns a `<video>` tag if the file exists, otherwise a placeholder div.
fn preview_video(filename: &str) -> String {
    let path = std::path::Path::new(PREVIEW_DIR).join(filename);
    if path.exists() {
        format!(
            r#"<video src="/static/preview/{filename}" muted playsinline controls></video>"#
        )
    } else {
        format!(
            r#"<div style="width:100%;aspect-ratio:16/9;background:#1a1a2e;display:flex;align-items:center;justify-content:center;color:#555;font-size:0.85rem;border-radius:6px;">&#9654; {filename} not found</div>"#
        )
    }
}

/// Map `placeholder_pattern` + optional data URL to a CSS `background-image` value.
pub(crate) fn pattern_to_css(pattern: &str, image: &str) -> String {
    match pattern {
        "stripes" => concat!(
            "repeating-linear-gradient(-45deg,",
            " transparent 0, transparent 6px,",
            " rgba(255,255,255,.2) 6px, rgba(255,255,255,.2) 8px)"
        ).to_string(),
        "crosshatch" => concat!(
            "repeating-linear-gradient(0deg,",
            " transparent 0, transparent 8px,",
            " rgba(255,255,255,.15) 8px, rgba(255,255,255,.15) 9px),",
            " repeating-linear-gradient(90deg,",
            " transparent 0, transparent 8px,",
            " rgba(255,255,255,.15) 8px, rgba(255,255,255,.15) 9px)"
        ).to_string(),
        "dots" => concat!(
            "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg'",
            " width='12' height='12'%3E",
            "%3Ccircle cx='6' cy='6' r='2.5' fill='rgba(255,255,255,.25)'/%3E",
            "%3C/svg%3E\")"
        ).to_string(),
        "image" if !image.is_empty() => format!("url(\"{}\")", image),
        _ => "none".to_string(),
    }
}

/// Load all config values for a component, using theme-scoped overrides
/// with code defaults as fallback.
async fn load_component_config<'a>(
    pool: &sakka_db::Pool,
    theme: &str,
    def: &'a ComponentDef,
) -> Result<HashMap<&'a str, String>, ApiError> {
    let overrides = sakka_db::theme_configs::get(pool, theme, "component", def.name)
        .await?
        .unwrap_or_default();

    let mut cfg = HashMap::new();
    for kd in def.keys {
        let val = overrides.get(kd.key)
            .and_then(|v| v.as_str())
            .unwrap_or(kd.default)
            .to_string();
        cfg.insert(kd.key, val);
    }
    Ok(cfg)
}

async fn spoiler_fixture(state: &AppState) -> Result<Response, ApiError> {
    let def = find_component("spoiler").expect("spoiler is always in COMPONENTS");
    let theme = resolve_theme(&state.pool, None).await;
    let cfg = load_component_config(&state.pool, &theme, def).await?;

    // HexColor / Integer / Float values are validated on write, so direct
    // interpolation into CSS/SVG attributes is safe.  Text values are
    // HTML-escaped to prevent stored XSS via the admin config API.
    let blur         = cfg.get("blur_amount").map(|s| s.as_str()).unwrap_or("10");
    let bg           = cfg.get("placeholder_bg").map(|s| s.as_str()).unwrap_or("#111111");
    let fg           = cfg.get("placeholder_fg").map(|s| s.as_str()).unwrap_or("#ffffff");
    let reveal_label_raw = cfg.get("reveal_label").map(|s| s.as_str()).unwrap_or("⚠ Spoiler — click to reveal");
    let reveal_label = html_escape(reveal_label_raw);
    let pattern      = cfg.get("placeholder_pattern").map(|s| s.as_str()).unwrap_or("none");
    let image        = cfg.get("placeholder_image").map(|s| s.as_str()).unwrap_or("");
    let placeholder_image_css = pattern_to_css(pattern, image);

    let mosaic_v: i32 = cfg.get("mosaic_block_size")
        .and_then(|s| s.parse().ok()).unwrap_or(10);
    let mosaic_half = (mosaic_v / 2).max(1);
    let mosaic_xy   = mosaic_half - 1;
    let censor_blur = cfg.get("censor_blur").map(|s| s.as_str()).unwrap_or("1.5");

    let img_venus = preview_img(
        "venus.jpg", "The Birth of Venus (Botticelli)",
        "linear-gradient(135deg,#667eea,#764ba2)", "Image preview",
    );
    let vid_bbb = preview_video("bbb.mp4");

    let html = format!(r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Spoiler preview</title>
  <link rel="stylesheet" href="/static/style.css">
  <style>
    :root {{
      --spoiler-blur: {blur}px;
      --spoiler-placeholder-bg: {bg};
      --spoiler-placeholder-fg: {fg};
      --spoiler-placeholder-image: {placeholder_image_css};
    }}
    body {{ padding: 2rem; font-family: system-ui, sans-serif; }}
    .preview-section {{ margin-bottom: 2rem; }}
    .preview-section h2 {{
      font-size: 0.72rem; text-transform: uppercase; letter-spacing: 0.08em;
      color: #999; margin-bottom: 0.75rem;
    }}
    .demo-text {{
      padding: 1rem; border: 1px solid #e0e0e0; border-radius: 6px;
      font-size: 0.95rem; line-height: 1.6; background: #fff;
    }}
    .sp-body img, .sp-body video {{
      width: 100%; display: block; border-radius: 6px;
    }}
    /* Revealed body is clickable — cursor signals re-hide affordance.
       Video elements are excluded (their controls should work normally). */
    .sakka-spoiler .sp-toggle:checked ~ .sp-wrap .sp-body {{ cursor: pointer; }}
    .sakka-spoiler .sp-toggle:checked ~ .sp-wrap .sp-body video {{ cursor: auto; }}
  </style>
</head>
<body>

<svg xmlns="http://www.w3.org/2000/svg"
     style="position:absolute;width:0;height:0;overflow:hidden" aria-hidden="true">
  <filter id="sp-pixelate" x="0%" y="0%" width="100%" height="100%"
          color-interpolation-filters="sRGB">
    <feFlood id="pf-flood" x="{mosaic_xy}" y="{mosaic_xy}" height="2" width="2"/>
    <feComposite id="pf-tile" width="{mosaic_v}" height="{mosaic_v}"/>
    <feTile result="a"/>
    <feComposite in="SourceGraphic" in2="a" operator="in"/>
    <feMorphology id="pf-dilate" operator="dilate" radius="{mosaic_half}"/>
  </filter>
  <filter id="sp-pixelate-censored" x="0%" y="0%" width="100%" height="100%"
          color-interpolation-filters="sRGB">
    <feGaussianBlur id="pfc-blur" in="SourceGraphic" stdDeviation="{censor_blur}" result="blurred"/>
    <feFlood id="pfc-flood" x="{mosaic_xy}" y="{mosaic_xy}" height="2" width="2"/>
    <feComposite id="pfc-tile" width="{mosaic_v}" height="{mosaic_v}"/>
    <feTile result="a"/>
    <feComposite in="blurred" in2="a" operator="in"/>
    <feMorphology id="pfc-dilate" operator="dilate" radius="{mosaic_half}"/>
  </filter>
</svg>

<div class="preview-section" data-mode="blur">
  <h2>Blur — text</h2>
  <div class="sakka-spoiler">
    <input type="checkbox" id="s1" class="sp-toggle">
    <div class="sp-wrap">
      <div class="sp-blur">
        <div class="sp-body demo-text">
          Snape kills Dumbledore. The Red Wedding happens in season 3.
          Darth Vader is Luke's father.
        </div>
      </div>
      <label for="s1" class="sp-btn"><span class="sp-btn-label">{reveal_label}</span></label>
    </div>
  </div>
</div>

<div class="preview-section" data-mode="blur">
  <h2>Blur — image</h2>
  <div class="sakka-spoiler">
    <input type="checkbox" id="s2" class="sp-toggle">
    <div class="sp-wrap">
      <div class="sp-blur">
        <div class="sp-body">
          {img_venus}
        </div>
      </div>
      <label for="s2" class="sp-btn"><span class="sp-btn-label">{reveal_label}</span></label>
    </div>
  </div>
</div>

<div class="preview-section" data-mode="blur">
  <h2>Blur — video</h2>
  <div class="sakka-spoiler">
    <input type="checkbox" id="s3" class="sp-toggle">
    <div class="sp-wrap">
      <div class="sp-blur">
        <div class="sp-body">
          {vid_bbb}
        </div>
      </div>
      <label for="s3" class="sp-btn"><span class="sp-btn-label">{reveal_label}</span></label>
    </div>
  </div>
</div>

<div class="preview-section" data-mode="box">
  <h2>Box — text</h2>
  <div class="sakka-spoiler">
    <input type="checkbox" id="s4" class="sp-toggle">
    <div class="sp-wrap">
      <div class="sp-body demo-text">
        Snape kills Dumbledore. The Red Wedding happens in season 3.
        Darth Vader is Luke's father.
      </div>
      <label for="s4" class="sp-btn sp-btn-dark"><span class="sp-btn-label">{reveal_label}</span></label>
    </div>
  </div>
</div>

<div class="preview-section" data-mode="box">
  <h2>Box — image</h2>
  <div class="sakka-spoiler">
    <input type="checkbox" id="s5" class="sp-toggle">
    <div class="sp-wrap">
      <div class="sp-body">
        <img src="/static/preview/venus.jpg" alt="The Birth of Venus (Botticelli)">
      </div>
      <label for="s5" class="sp-btn sp-btn-dark"><span class="sp-btn-label">{reveal_label}</span></label>
    </div>
  </div>
</div>

<div class="preview-section" data-mode="mosaic">
  <h2>Mosaic — image</h2>
  <div class="sakka-spoiler">
    <input type="checkbox" id="s6" class="sp-toggle">
    <div class="sp-wrap">
      <div class="sp-censored">
        <div class="sp-body">
          {img_venus}
        </div>
      </div>
      <label for="s6" class="sp-btn"><span class="sp-btn-label">{reveal_label}</span></label>
    </div>
  </div>
</div>

<div class="preview-section" data-mode="mosaic">
  <h2>Mosaic — video</h2>
  <div class="sakka-spoiler">
    <input type="checkbox" id="s7" class="sp-toggle">
    <div class="sp-wrap">
      <div class="sp-censored">
        <div class="sp-body">
          {vid_bbb}
        </div>
      </div>
      <label for="s7" class="sp-btn"><span class="sp-btn-label">{reveal_label}</span></label>
    </div>
  </div>
</div>

<script src="/static/components.js?v=5" defer></script>
</body>
</html>"#);

    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response())
}

async fn carousel_fixture(state: &AppState) -> Result<Response, ApiError> {
    let def = find_component("carousel").expect("carousel is always in COMPONENTS");
    let theme = resolve_theme(&state.pool, None).await;
    let cfg = load_component_config(&state.pool, &theme, def).await?;

    let speed      = cfg.get("transition_speed").map(|s| s.as_str()).unwrap_or("300");
    let arrows     = cfg.get("show_arrows").map(|s| s.as_str()).unwrap_or("true");
    let dots       = cfg.get("show_dots").map(|s| s.as_str()).unwrap_or("true");
    let max_height = cfg.get("max_height").map(|s| s.as_str()).unwrap_or("500");
    let object_fit = cfg.get("object_fit").map(|s| s.as_str()).unwrap_or("contain");

    let slide1 = preview_img(
        "venus.jpg", "Slide 1",
        "linear-gradient(135deg,#43e97b,#38f9d7)", "Slide 1",
    );
    let slide2 = preview_img(
        "goyo.jpg", "Slide 2",
        "linear-gradient(135deg,#667eea,#764ba2)", "Slide 2",
    );

    let html = format!(r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Carousel preview</title>
  <link rel="stylesheet" href="/static/style.css">
  <style>
    :root {{
      --carousel-transition: {speed}ms;
      --carousel-max-height: {max_height}px;
      --carousel-object-fit: {object_fit};
    }}
    body {{ padding: 2rem; font-family: system-ui, sans-serif; }}
    .preview-label {{
      font-size: 0.72rem; text-transform: uppercase; letter-spacing: 0.08em;
      color: #999; margin-bottom: 0.75rem;
    }}
  </style>
</head>
<body>

<p class="preview-label">Carousel — images</p>

<div class="sakka-carousel" data-autoplay="false" data-interval="5000" data-loop="true">
  <div class="carousel-track">
    <div class="carousel-slide">
      {slide1}
    </div>
    <div class="carousel-slide">
      {slide2}
    </div>
    <div class="carousel-slide">
      <div style="width:100%;aspect-ratio:16/9;background:linear-gradient(135deg,#667eea,#764ba2);display:flex;align-items:center;justify-content:center;color:#fff;font-size:1.5rem;border-radius:6px;">
        Slide 3
      </div>
    </div>
    <div class="carousel-slide">
      <div style="width:100%;aspect-ratio:16/9;background:linear-gradient(135deg,#f093fb,#f5576c);display:flex;align-items:center;justify-content:center;color:#fff;font-size:1.5rem;border-radius:6px;">
        Slide 4
      </div>
    </div>
  </div>
  <button class="carousel-prev {arrows_hide}" aria-label="Previous slide">&#8249;</button>
  <button class="carousel-next {arrows_hide}" aria-label="Next slide">&#8250;</button>
  <div class="carousel-dots {dots_hide}"></div>
</div>

<script src="/static/components.js?v=5" defer></script>
</body>
</html>"#,
        arrows_hide = if arrows == "false" { "carousel-hidden" } else { "" },
        dots_hide   = if dots == "false" { "carousel-hidden" } else { "" },
    );

    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response())
}

async fn compare_fixture(state: &AppState) -> Result<Response, ApiError> {
    let def = find_component("compare").expect("compare is always in COMPONENTS");
    let theme = resolve_theme(&state.pool, None).await;
    let cfg = load_component_config(&state.pool, &theme, def).await?;

    let color  = cfg.get("handle_color").map(|s| s.as_str()).unwrap_or("#ffffff");
    let width  = cfg.get("handle_width").map(|s| s.as_str()).unwrap_or("3");
    let labels = cfg.get("show_labels").map(|s| s.as_str()).unwrap_or("true");

    let before = preview_img(
        "venus.jpg", "Before",
        "linear-gradient(135deg,#667eea,#764ba2)", "Before",
    );
    let after = preview_img(
        "goyo.jpg", "After",
        "linear-gradient(135deg,#43e97b,#38f9d7)", "After",
    );

    let label_display = if labels == "false" { "none" } else { "" };

    let html = format!(r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Compare preview</title>
  <link rel="stylesheet" href="/static/style.css">
  <style>
    :root {{
      --compare-handle-color: {color};
      --compare-handle-width: {width}px;
    }}
    body {{ padding: 2rem; font-family: system-ui, sans-serif; }}
    .preview-label {{
      font-size: 0.72rem; text-transform: uppercase; letter-spacing: 0.08em;
      color: #999; margin-bottom: 0.75rem;
    }}
  </style>
</head>
<body>

<p class="preview-label">Compare — images</p>

<div class="sakka-compare" data-position="50">
  {before_tag}
  <div class="compare-after">
    {after_tag}
  </div>
  <span class="compare-label compare-label-before" style="display:{label_display}">Before</span>
  <span class="compare-label compare-label-after" style="display:{label_display}">After</span>
  <div class="compare-handle" role="slider" tabindex="0"
       aria-label="Image comparison" aria-valuenow="50"
       aria-valuemin="0" aria-valuemax="100">
    <div class="compare-handle-line"></div>
    <div class="compare-handle-thumb">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" width="20" height="20"><polyline points="9,6 3,12 9,18"/><polyline points="15,6 21,12 15,18"/></svg>
    </div>
    <div class="compare-handle-line"></div>
  </div>
</div>

<script src="/static/components.js?v=6" defer></script>
</body>
</html>"#,
        before_tag = before.replacen(">", " class=\"compare-before\">", 1),
        after_tag = after,
    );

    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response())
}

// ── Figure fixture ───────────────────────────────────────────────────────────

async fn figure_fixture(state: &AppState) -> Result<Response, ApiError> {
    let def = find_component("figure").expect("figure is always in COMPONENTS");
    let theme = resolve_theme(&state.pool, None).await;
    let cfg = load_component_config(&state.pool, &theme, def).await?;

    let style        = cfg.get("style").map(|s| s.as_str()).unwrap_or("none");
    let caption_align = cfg.get("caption_align").map(|s| s.as_str()).unwrap_or("center");

    let img1 = preview_img(
        "venus.jpg", "A landscape photo",
        "linear-gradient(135deg,#43e97b,#38f9d7)", "Image 1",
    );
    let img2 = preview_img(
        "goyo.jpg", "A portrait photo",
        "linear-gradient(135deg,#667eea,#764ba2)", "Image 2",
    );

    let style_class = if style == "none" { String::new() } else { format!(" figure-{style}") };

    let html = format!(r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Figure preview</title>
  <link rel="stylesheet" href="/static/style.css">
  <style>
    body {{ padding: 2rem; font-family: system-ui, sans-serif; max-width: 40rem; margin: 0 auto; }}
    .preview-label {{
      font-size: 0.72rem; text-transform: uppercase; letter-spacing: 0.08em;
      color: #999; margin-bottom: 0.75rem;
    }}
    figure img, figure > div {{ width: 100%; height: auto; display: block; }}
    figure {{ margin: 1.5rem 0; }}
    figcaption {{ text-align: center; font-size: 0.875rem; color: #999; margin-top: 0.5rem; }}
    .figure-shadow {{ box-shadow: 0 4px 16px rgba(0,0,0,0.12), 0 1px 4px rgba(0,0,0,0.08); border-radius: 0.5rem; overflow: hidden; background: #fff; }}
    .figure-shadow figcaption {{ padding: 0.5rem 0.75rem; }}
    .figure-polaroid {{ background: #fff; padding: 0.75rem 0.75rem 0; box-shadow: 0 2px 12px rgba(0,0,0,0.1); transform: rotate(-1deg); }}
    .figure-polaroid img {{ border-radius: 0; }}
    .figure-polaroid figcaption {{ padding: 0.75rem 0 1rem; font-family: Georgia, serif; font-style: italic; color: #555; }}
    .figure-editorial {{ border: 1px solid #e5e5e5; padding: 1rem; }}
    .figure-editorial figcaption {{ margin-top: 0.75rem; padding-top: 0.5rem; border-top: 1px solid #e5e5e5; font-family: Georgia, serif; font-size: 0.8rem; }}
    .figure-vintage {{ padding: 0.6rem; background: linear-gradient(145deg, #f5f0e8, #e8e0d0, #f2ece2); border: 2px solid #c4b89c; box-shadow: inset 0 0 40px rgba(0,0,0,0.08), inset 0 0 4px rgba(0,0,0,0.04), 0 2px 8px rgba(0,0,0,0.1); position: relative; }}
    .figure-vintage::before {{ content: ''; position: absolute; inset: 0; pointer-events: none; background: radial-gradient(ellipse at center, transparent 50%, rgba(0,0,0,0.08) 100%); z-index: 1; }}
    .figure-vintage img {{ filter: sepia(0.25) contrast(0.9) brightness(0.95) saturate(0.85); border-radius: 0; border: 1px solid rgba(0,0,0,0.1); }}
    .figure-vintage figcaption {{ color: #7a6e5a; font-family: Georgia, serif; font-style: italic; letter-spacing: 0.01em; }}
  </style>
</head>
<body>

<p class="preview-label">Figure — with caption</p>
<figure class="{style_class}">
  {img1}
  <figcaption style="text-align:{caption_align}">Sandro Botticelli, The Birth of Venus (detail), c. 1485</figcaption>
</figure>

<p class="preview-label" style="margin-top:2rem">Figure — without caption</p>
<figure class="{style_class}">
  {img2}
</figure>

<script src="/static/components.js?v=7" defer></script>
</body>
</html>"#);

    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response())
}

// ── Cards fixture ────────────────────────────────────────────────────────────

async fn cards_fixture(state: &AppState) -> Result<Response, ApiError> {
    let def = find_component("cards").expect("cards is always in COMPONENTS");
    let theme = resolve_theme(&state.pool, None).await;
    let cfg = load_component_config(&state.pool, &theme, def).await?;

    let shape   = cfg.get("shape").map(|s| s.as_str()).unwrap_or("soft");
    let depth   = cfg.get("depth").map(|s| s.as_str()).unwrap_or("subtle");
    let borders = cfg.get("borders").map(|s| s.as_str()).unwrap_or("hairline");

    let radius = match shape {
        "sharp"   => "0",
        "rounded" => "0.75rem",
        _         => "0.5rem",
    };
    let shadow = match depth {
        "flat"     => "none",
        "elevated" => "0 2px 8px rgb(0 0 0 / 12%)",
        _          => "0 1px 3px rgb(0 0 0 / 8%)",
    };
    let shadow_lg = match depth {
        "flat"     => "none",
        "elevated" => "0 8px 24px rgb(0 0 0 / 18%)",
        _          => "0 4px 12px rgb(0 0 0 / 12%)",
    };
    let border = match borders {
        "none"    => "none",
        "visible" => "1px solid #e5e5e5",
        _         => "1px solid rgba(0,0,0,0.06)",
    };

    let html = format!(r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Cards preview</title>
  <style>
    :root {{
      --radius: {radius}; --shadow: {shadow}; --shadow-lg: {shadow_lg};
      --card-border: {border}; --accent: #2563eb; --fg: #222; --muted: #666;
      --card-bg: #fff; --bg: #f5f5f5; --transition-fast: 0.15s ease;
    }}
    body {{ padding: 2rem; font-family: system-ui, sans-serif; background: var(--bg); margin: 0; }}
    .preview-label {{
      font-size: 0.72rem; text-transform: uppercase; letter-spacing: 0.08em;
      color: #999; margin-bottom: 0.75rem;
    }}
    .grid {{ display: grid; grid-template-columns: repeat(auto-fill, minmax(14rem, 1fr)); gap: 1rem; margin-bottom: 2rem; }}
    .card {{
      background: var(--card-bg); border: var(--card-border); border-radius: var(--radius);
      box-shadow: var(--shadow); overflow: hidden;
      transition: box-shadow var(--transition-fast), transform var(--transition-fast);
    }}
    .card:hover {{ box-shadow: var(--shadow-lg); transform: translateY(-2px); }}
    .card-cover {{ height: 8rem; display: flex; align-items: center; justify-content: center; color: #fff; font-weight: 600; }}
    .card-body {{ padding: 1rem; }}
    .card-body h3 {{ font-size: 0.95rem; margin: 0 0 0.25rem; color: var(--fg); }}
    .card-body p {{ font-size: 0.82rem; color: var(--muted); margin: 0; line-height: 1.5; }}
    .card-meta {{ font-size: 0.72rem; color: var(--muted); margin-top: 0.5rem; }}
    .tag {{ display: inline-block; font-size: 0.7rem; padding: 0.1rem 0.4rem;
            background: rgba(0,0,0,0.05); border-radius: 2px; margin-right: 0.25rem; }}
    .info {{ margin-top: 1.5rem; padding: 1rem; background: #fff; border-radius: var(--radius);
             border: var(--card-border); font-size: 0.82rem; color: #666; }}
    .info strong {{ color: #333; }}
  </style>
</head>
<body>
  <p class="preview-label">Post cards</p>
  <div class="grid">
    <div class="card">
      <div class="card-cover" style="background:linear-gradient(135deg,#667eea,#764ba2);">Post</div>
      <div class="card-body">
        <h3>Getting Started with Typst</h3>
        <p>An introduction to the modern typesetting system.</p>
        <div class="card-meta">Mar 28 &middot; 5 min &middot; <span class="tag">tutorial</span></div>
      </div>
    </div>
    <div class="card">
      <div class="card-cover" style="background:linear-gradient(135deg,#43e97b,#38f9d7);">Post</div>
      <div class="card-body">
        <h3>Building a Knowledge Base</h3>
        <p>How to organize wiki content into spaces and categories.</p>
        <div class="card-meta">Mar 21 &middot; 8 min &middot; <span class="tag">wiki</span></div>
      </div>
    </div>
    <div class="card">
      <div class="card-cover" style="background:linear-gradient(135deg,#f093fb,#f5576c);">Post</div>
      <div class="card-body">
        <h3>Theme Customization Guide</h3>
        <p>CSS variables, fonts, and visual overrides explained.</p>
        <div class="card-meta">Mar 14 &middot; 6 min &middot; <span class="tag">theming</span></div>
      </div>
    </div>
  </div>
  <div class="info">
    <strong>Shape:</strong> {shape} &middot;
    <strong>Depth:</strong> {depth} &middot;
    <strong>Borders:</strong> {borders}
  </div>
<script src="/static/components.js" defer></script>
</body>
</html>"#);

    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    ).into_response())
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── resolve_key: the chrome cascade ─────────────────────────────────────

    fn cards_depth_kd() -> &'static KeyDef {
        find_component("cards").unwrap().keys.iter().find(|k| k.key == "depth").unwrap()
    }

    #[test]
    fn resolve_key_db_wins_over_manifest() {
        let db = serde_json::json!({ "depth": "elevated" });
        let mut m = std::collections::BTreeMap::new();
        m.insert("depth".to_string(), "flat".to_string());
        assert_eq!(resolve_key(cards_depth_kd(), &db, Some(&m)), "elevated");
    }

    #[test]
    fn resolve_key_manifest_fills_gap() {
        let db = serde_json::json!({});
        let mut m = std::collections::BTreeMap::new();
        m.insert("depth".to_string(), "flat".to_string());
        assert_eq!(resolve_key(cards_depth_kd(), &db, Some(&m)), "flat");
    }

    #[test]
    fn resolve_key_invalid_manifest_value_falls_to_builtin() {
        let db = serde_json::json!({});
        let mut m = std::collections::BTreeMap::new();
        m.insert("depth".to_string(), "bogus".to_string());
        assert_eq!(resolve_key(cards_depth_kd(), &db, Some(&m)), "subtle");
    }

    #[test]
    fn resolve_key_builtin_when_nothing_set() {
        assert_eq!(resolve_key(cards_depth_kd(), &serde_json::json!({}), None), "subtle");
    }

    // ── handler-level: sources + partial writes + reset ─────────────────────
    // (Harness — make_state / admin_user / no_theme — lives further down with
    // the original round-trip tests.)

    fn theme_q(theme: &str) -> axum::extract::Query<ThemeQuery> {
        axum::extract::Query(ThemeQuery { theme: Some(theme.to_string()) })
    }

    fn admin() -> Extension<crate::api::auth::AuthUser> {
        Extension(admin_user(1))
    }

    #[tokio::test]
    async fn config_state_layers_and_resets() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // The theme ships cards depth=flat in its manifest.
        let dir = state.project_dir.join("themes").join("zine");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("theme.toml"), "[components.cards]\ndepth = \"flat\"\n").unwrap();

        // Theme + builtin legs visible.
        let Json(st) = get_config(State(state.clone()), Path("cards".into()), theme_q("zine"))
            .await.unwrap();
        assert_eq!(st.values["depth"], "flat");
        assert_eq!(st.sources["depth"], "theme");
        assert_eq!(st.sources["borders"], "builtin");
        assert_eq!(st.inherited["depth"], "flat");

        // Instance override wins; inherited still shows the reset target.
        let Json(st) = update_config(
            State(state.clone()), admin(), Path("cards".into()), theme_q("zine"),
            Json(ComponentConfigPatch {
                set: HashMap::from([("depth".to_string(), "elevated".to_string())]),
                reset: vec![],
            }),
        ).await.unwrap();
        assert_eq!(st.values["depth"], "elevated");
        assert_eq!(st.sources["depth"], "instance");
        assert_eq!(st.inherited["depth"], "flat");

        // Reset returns the key to the theme leg and deletes the empty row.
        let Json(st) = update_config(
            State(state.clone()), admin(), Path("cards".into()), theme_q("zine"),
            Json(ComponentConfigPatch { set: HashMap::new(), reset: vec!["depth".into()] }),
        ).await.unwrap();
        assert_eq!(st.values["depth"], "flat");
        assert_eq!(st.sources["depth"], "theme");
        let row = sakka_db::theme_configs::get(&state.pool, "zine", "component", "cards")
            .await.unwrap();
        assert!(row.is_none(), "an override row with no keys left is deleted");
    }

    #[tokio::test]
    async fn update_config_rejects_unknown_and_invalid() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = update_config(
            State(state.clone()), admin(), Path("cards".into()), theme_q("vanilla-base"),
            Json(ComponentConfigPatch {
                set: HashMap::from([("bogus".to_string(), "x".to_string())]),
                reset: vec![],
            }),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);

        let err = update_config(
            State(state.clone()), admin(), Path("cards".into()), theme_q("vanilla-base"),
            Json(ComponentConfigPatch {
                set: HashMap::from([("depth".to_string(), "nonsense".to_string())]),
                reset: vec![],
            }),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);

        let err = update_config(
            State(state), admin(), Path("cards".into()), theme_q("vanilla-base"),
            Json(ComponentConfigPatch { set: HashMap::new(), reset: vec!["bogus".into()] }),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    #[test]
    fn test_registry_contains_spoiler() {
        assert!(find_component("spoiler").is_some());
    }

    #[test]
    fn test_registry_contains_carousel() {
        assert!(find_component("carousel").is_some());
    }

    #[test]
    fn test_registry_contains_compare() {
        assert!(find_component("compare").is_some());
    }

    #[test]
    fn test_compare_keys_complete() {
        let def = find_component("compare").unwrap();
        let keys: Vec<_> = def.keys.iter().map(|k| k.key).collect();
        assert!(keys.contains(&"handle_color"));
        assert!(keys.contains(&"handle_width"));
        assert!(keys.contains(&"show_labels"));
    }

    #[test]
    fn test_registry_unknown_returns_none() {
        assert!(find_component("nonexistent").is_none());
    }

    #[test]
    fn test_spoiler_keys_complete() {
        let def = find_component("spoiler").unwrap();
        let keys: Vec<_> = def.keys.iter().map(|k| k.key).collect();
        assert!(keys.contains(&"blur_amount"));
        assert!(keys.contains(&"mosaic_block_size"));
        assert!(keys.contains(&"censor_blur"));
        assert!(keys.contains(&"placeholder_bg"));
        assert!(keys.contains(&"placeholder_fg"));
        assert!(keys.contains(&"reveal_label"));
        assert!(keys.contains(&"placeholder_pattern"));
        assert!(keys.contains(&"placeholder_image"));
    }

    #[test]
    fn test_text_validation() {
        let kind = ValueKind::Text { max_len: 200 };
        assert!(kind.validate("⚠ Spoiler — click to reveal"));
        assert!(kind.validate(""));
        assert!(kind.validate(&"x".repeat(200)));
        assert!(!kind.validate(&"x".repeat(201)));
    }

    #[test]
    fn test_enum_validation() {
        let kind = ValueKind::Enum { variants: &["none", "stripes", "crosshatch", "dots", "image"] };
        assert!(kind.validate("none"));
        assert!(kind.validate("stripes"));
        assert!(kind.validate("image"));
        assert!(!kind.validate("invalid"));
        assert!(!kind.validate(""));
        assert!(!kind.validate("NONE"));
    }

    #[test]
    fn test_data_url_or_empty_validation() {
        let kind = ValueKind::DataUrlOrEmpty;
        assert!(kind.validate(""));
        assert!(kind.validate("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="));
        assert!(!kind.validate("data:text/plain;base64,aGVsbG8="));  // not image
        assert!(!kind.validate("javascript:alert(1)"));
        assert!(!kind.validate("url(evil)"));
    }

    #[test]
    fn test_pattern_to_css_none() {
        assert_eq!(pattern_to_css("none", ""), "none");
    }

    #[test]
    fn test_pattern_to_css_stripes() {
        let css = pattern_to_css("stripes", "");
        assert!(css.contains("repeating-linear-gradient"));
    }

    #[test]
    fn test_pattern_to_css_image_empty_falls_back_to_none() {
        assert_eq!(pattern_to_css("image", ""), "none");
    }

    #[test]
    fn test_integer_validation() {
        let kind = ValueKind::Integer { min: 1, max: 30 };
        assert!(kind.validate("10"));
        assert!(kind.validate("1"));
        assert!(kind.validate("30"));
        assert!(!kind.validate("0"));
        assert!(!kind.validate("31"));
        assert!(!kind.validate("abc"));
        assert!(!kind.validate("10px"));
        assert!(!kind.validate("10; } </style><script>alert(1)</script>"));
    }

    #[test]
    fn test_hex_color_validation() {
        let kind = ValueKind::HexColor;
        assert!(kind.validate("#111"));
        assert!(kind.validate("#111111"));
        assert!(kind.validate("#fff"));
        assert!(kind.validate("#FFFFFF"));
        assert!(!kind.validate("red"));
        assert!(!kind.validate("#gg0000"));
        assert!(!kind.validate("#11111"));   // 5 hex digits — invalid
        assert!(!kind.validate("111111"));   // missing #
        assert!(!kind.validate("#111111; background: url(evil)"));
    }

    #[test]
    fn test_every_registry_key_has_a_valid_default() {
        // Ensures no key was added to the registry with a default that
        // fails its own validation — would be caught immediately here.
        for comp in COMPONENTS {
            for kd in comp.keys {
                assert!(
                    kd.kind.validate(kd.default),
                    "component '{}' key '{}' has invalid default '{}'",
                    comp.name, kd.key, kd.default
                );
            }
        }
    }

    #[test]
    fn test_json_string_map_validation() {
        let kind = ValueKind::JsonStringMap { max_len: 4000 };
        assert!(kind.validate(r#"{"en":"Spoiler","ja":"ネタバレ"}"#));
        assert!(kind.validate("{}"));
        assert!(!kind.validate("not-json"));
        assert!(!kind.validate(r#"{"en": 42}"#)); // value not a string
        assert!(!kind.validate(r#"["array"]"#));   // not an object
    }

    #[test]
    fn test_float_validation() {
        let kind = ValueKind::Float { min: 0.0, max: 8.0 };
        assert!(kind.validate("0"));
        assert!(kind.validate("1.5"));
        assert!(kind.validate("8.0"));
        assert!(!kind.validate("-0.1"));
        assert!(!kind.validate("8.1"));
        assert!(!kind.validate("abc"));
    }

    #[test]
    fn test_list_components_includes_all() {
        let Json(list) = tokio::runtime::Runtime::new().unwrap().block_on(list_components());
        let names: Vec<_> = list.iter().map(|c| c.name.as_str()).collect();
        assert!(names.contains(&"spoiler"), "must list spoiler");
        assert!(names.contains(&"compare"), "must list compare");
        assert!(names.contains(&"carousel"), "must list carousel");
        assert!(names.contains(&"figure"), "must list figure");
    }

    // ── Handler-level round-trip tests ──────────────────────────────

    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    fn admin_user(id: i64) -> crate::api::auth::AuthUser {
        crate::api::auth::AuthUser { id, username: "admin".into(), role: "admin".into() }
    }

    /// Wrap an old-style flat body as a set-only patch.
    fn set_patch(body: HashMap<String, String>) -> Json<ComponentConfigPatch> {
        Json(ComponentConfigPatch { set: body, reset: vec![] })
    }

    fn no_theme() -> axum::extract::Query<ThemeQuery> {
        axum::extract::Query(ThemeQuery { theme: None })
    }

    #[tokio::test]
    async fn get_config_returns_defaults_for_compare() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let Json(config) = get_config(State(state), Path("compare".into()), no_theme())
            .await
            .expect("get compare config");

        assert_eq!(config.values.get("handle_color").unwrap(), "#ffffff");
        assert_eq!(config.values.get("handle_width").unwrap(), "3");
        assert_eq!(config.values.get("show_labels").unwrap(), "true");
    }

    #[tokio::test]
    async fn get_config_returns_defaults_for_spoiler() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let Json(config) = get_config(State(state), Path("spoiler".into()), no_theme())
            .await
            .expect("get spoiler config");

        assert_eq!(config.values.get("blur_amount").unwrap(), "10");
        assert!(config.values.contains_key("reveal_preset"));
        assert!(config.values.contains_key("reveal_icon"));
        assert!(config.values.contains_key("reveal_translations"));
    }

    #[tokio::test]
    async fn get_config_unknown_component_returns_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = get_config(State(state), Path("nonexistent".into()), no_theme())
            .await
            .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn update_config_persists_and_returns_new_values() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = sakka_db::users::create(
            &state.pool, "admin", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();

        let mut body = HashMap::new();
        body.insert("handle_width".into(), "5".into());

        let Json(result) = update_config(
            State(state.clone()),
            Extension(admin_user(user_id)),
            Path("compare".into()),
            no_theme(),
            set_patch(body),
        ).await.expect("update compare config");

        assert_eq!(result.values.get("handle_width").unwrap(), "5");

        // Re-read to confirm persistence
        let Json(config) = get_config(State(state), Path("compare".into()), no_theme())
            .await
            .expect("re-read compare config");
        assert_eq!(config.values.get("handle_width").unwrap(), "5");
    }

    #[tokio::test]
    async fn update_config_rejects_invalid_hex_color() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = sakka_db::users::create(
            &state.pool, "admin", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();

        let mut body = HashMap::new();
        body.insert("handle_color".into(), "not-a-color".into());

        let err = update_config(
            State(state), Extension(admin_user(user_id)),
            Path("compare".into()), no_theme(), set_patch(body),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn update_config_rejects_out_of_range_integer() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = sakka_db::users::create(
            &state.pool, "admin", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();

        let mut body = HashMap::new();
        body.insert("handle_width".into(), "99".into());

        let err = update_config(
            State(state), Extension(admin_user(user_id)),
            Path("compare".into()), no_theme(), set_patch(body),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn update_config_rejects_unknown_key() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = sakka_db::users::create(
            &state.pool, "admin", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();

        let mut body = HashMap::new();
        body.insert("nonexistent_key".into(), "value".into());

        let err = update_config(
            State(state), Extension(admin_user(user_id)),
            Path("compare".into()), no_theme(), set_patch(body),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn update_spoiler_preset_and_translations_persist() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = sakka_db::users::create(
            &state.pool, "admin", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();

        let translations = r#"{"en":"Custom label","fr":"Etiquette"}"#;
        let mut body = HashMap::new();
        body.insert("reveal_preset".into(), "custom".into());
        body.insert("reveal_translations".into(), translations.into());

        let Json(result) = update_config(
            State(state.clone()),
            Extension(admin_user(user_id)),
            Path("spoiler".into()),
            no_theme(),
            set_patch(body),
        ).await.expect("update spoiler config");

        assert_eq!(result.values.get("reveal_preset").unwrap(), "custom");
        assert_eq!(result.values.get("reveal_translations").unwrap(), translations);

        // Re-read
        let Json(config) = get_config(State(state), Path("spoiler".into()), no_theme())
            .await
            .expect("re-read spoiler config");
        assert_eq!(config.values.get("reveal_preset").unwrap(), "custom");
        assert_eq!(config.values.get("reveal_translations").unwrap(), translations);
    }

    #[tokio::test]
    async fn update_spoiler_rejects_invalid_preset() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = sakka_db::users::create(
            &state.pool, "admin", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();

        let mut body = HashMap::new();
        body.insert("reveal_preset".into(), "nonexistent".into());

        let err = update_config(
            State(state), Extension(admin_user(user_id)),
            Path("spoiler".into()), no_theme(), set_patch(body),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    // Regression: fix(engine) XSS — reveal_label must be HTML-escaped in fixture
    #[tokio::test]
    async fn regression_spoiler_fixture_escapes_reveal_label() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // Store a malicious reveal_label directly in the DB
        // (bypassing validation — simulates a compromised admin)
        // Store a JSON blob with a malicious reveal_label
        sakka_db::theme_configs::set(
            &state.pool,
            "vanilla-base",
            "component",
            "spoiler",
            &serde_json::json!({"reveal_label": r#"<img src=x onerror=alert(1)>"#}),
        ).await.unwrap();

        let resp = spoiler_fixture(&state).await.unwrap();
        let body_bytes = axum::body::to_bytes(resp.into_body(), 1_000_000).await.unwrap();
        let html = String::from_utf8_lossy(&body_bytes);

        // The raw <img> tag must NOT appear unescaped
        assert!(
            !html.contains(r#"<img src=x onerror=alert(1)>"#),
            "spoiler fixture must HTML-escape reveal_label — raw <img> found in output"
        );
        // Escaped form must appear instead
        assert!(
            html.contains("&lt;img") || html.contains("&lt;"),
            "spoiler fixture must contain HTML-escaped entities"
        );
    }

    #[tokio::test]
    async fn update_spoiler_rejects_invalid_translations_json() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = sakka_db::users::create(
            &state.pool, "admin", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();

        let mut body = HashMap::new();
        body.insert("reveal_translations".into(), "not-json".into());

        let err = update_config(
            State(state), Extension(admin_user(user_id)),
            Path("spoiler".into()), no_theme(), set_patch(body),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    // ── Shape + Button component registry tests ──────────────────────

    #[test]
    fn test_registry_contains_shape() {
        let def = find_component("shape").unwrap();
        let keys: Vec<_> = def.keys.iter().map(|k| k.key).collect();
        assert_eq!(keys, vec!["preset"]);
    }

    #[test]
    fn test_shape_preset_validates() {
        let def = find_component("shape").unwrap();
        let preset = def.keys.iter().find(|k| k.key == "preset").unwrap();
        assert!(preset.kind.validate("sharp"));
        assert!(preset.kind.validate("soft"));
        assert!(preset.kind.validate("rounded"));
        assert!(!preset.kind.validate("pill"));
        assert!(!preset.kind.validate(""));
    }

    #[test]
    fn test_registry_contains_buttons() {
        let def = find_component("buttons").unwrap();
        let keys: Vec<_> = def.keys.iter().map(|k| k.key).collect();
        assert!(keys.contains(&"depth"));
        assert!(keys.contains(&"borders"));
        assert_eq!(keys.len(), 2);
    }

    #[test]
    fn test_buttons_depth_validates() {
        let def = find_component("buttons").unwrap();
        let depth = def.keys.iter().find(|k| k.key == "depth").unwrap();
        assert!(depth.kind.validate("flat"));
        assert!(depth.kind.validate("subtle"));
        assert!(depth.kind.validate("raised"));
        assert!(!depth.kind.validate("elevated")); // cards uses elevated, buttons uses raised
    }

    #[test]
    fn test_cards_no_longer_has_shape() {
        let def = find_component("cards").unwrap();
        let keys: Vec<_> = def.keys.iter().map(|k| k.key).collect();
        assert!(!keys.contains(&"shape"), "cards.shape should be removed — use global shape component");
        assert!(keys.contains(&"depth"));
        assert!(keys.contains(&"borders"));
        assert!(keys.contains(&"image_style"));
    }
}
