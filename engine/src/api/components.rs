use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use serde::Serialize;
use std::collections::HashMap;

use serde::Deserialize;

use super::ApiError;
use crate::serve::AppState;
use serde_json;

mod fixtures;
pub use fixtures::fixture;
pub(crate) use fixtures::pattern_to_css;

#[derive(Deserialize)]
pub struct ThemeQuery {
    /// Theme slug to scope component config. Defaults to the active theme.
    pub theme: Option<String>,
}

/// Resolve the theme slug: explicit param > default assignment > built-in.
async fn resolve_theme(pool: &sakka_db::Pool, query_theme: Option<&str>) -> String {
    if let Some(t) = query_theme
        && !t.is_empty()
    {
        return t.to_string();
    }
    sakka_db::theme_assignments::get_default(pool)
        .await
        .unwrap_or_else(|_| sakka_db::theme_assignments::BUILTIN_THEME.to_string())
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
                    (hex.len() == 3 || hex.len() == 6) && hex.chars().all(|c| c.is_ascii_hexdigit())
                }
            }
            ValueKind::Text { max_len } => value.len() <= max_len,
            ValueKind::Enum { variants } => variants.contains(&value.trim()),
            ValueKind::DataUrlOrEmpty => {
                value.is_empty() || {
                    // Must be data:image/...;base64,<base64chars> — no CSS injection possible.
                    value.starts_with("data:image/")
                        && value.contains(";base64,")
                        && value.split(";base64,").nth(1).is_some_and(|b64| {
                            b64.chars().all(|c| {
                                c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '='
                            })
                        })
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
            ValueKind::Integer { min, max } => {
                format!("'{key}' must be an integer between {min} and {max}")
            }
            ValueKind::Float { min, max } => {
                format!("'{key}' must be a number between {min} and {max}")
            }
            ValueKind::HexColor => format!("'{key}' must be a hex color (#rgb or #rrggbb)"),
            ValueKind::Text { max_len } => format!("'{key}' must be at most {max_len} bytes"),
            ValueKind::Enum { variants } => {
                format!("'{key}' must be one of: {}", variants.join(", "))
            }
            ValueKind::DataUrlOrEmpty => {
                format!("'{key}' must be empty or a base64 data:image/... URL")
            }
            ValueKind::JsonStringMap { max_len } => {
                format!("'{key}' must be a JSON object with string values, at most {max_len} bytes")
            }
        }
    }
}

// ── Component registry ────────────────────────────────────────────────────────

struct KeyDef {
    key: &'static str,
    kind: ValueKind,
    /// Fallback used when the DB row is missing (shouldn't happen post-migration).
    default: &'static str,
}

struct ComponentDef {
    name: &'static str,
    label: &'static str,
    icon: &'static str,
    description: &'static str,
    keys: &'static [KeyDef],
}

/// All built-in components. Add new components here — handlers are generic
/// over this slice and require no other changes (except a fixture arm below).
static COMPONENTS: &[ComponentDef] = &[
    ComponentDef {
        name: "spoiler",
        label: "Spoiler",
        icon: "i-carbon-view-off",
        description: "Hides content behind a blur or black-box overlay until the reader reveals it.",
        keys: &[
            KeyDef {
                key: "blur_amount",
                kind: ValueKind::Integer { min: 1, max: 30 },
                default: "10",
            },
            KeyDef {
                key: "mosaic_block_size",
                kind: ValueKind::Integer { min: 4, max: 40 },
                default: "10",
            },
            KeyDef {
                key: "censor_blur",
                kind: ValueKind::Float { min: 0.0, max: 8.0 },
                default: "1.5",
            },
            KeyDef {
                key: "placeholder_bg",
                kind: ValueKind::HexColor,
                default: "#111111",
            },
            KeyDef {
                key: "placeholder_fg",
                kind: ValueKind::HexColor,
                default: "#ffffff",
            },
            KeyDef {
                key: "reveal_label",
                kind: ValueKind::Text { max_len: 200 },
                default: "⚠ Spoiler — click to reveal",
            },
            KeyDef {
                key: "reveal_preset",
                kind: ValueKind::Enum {
                    variants: &[
                        "spoiler",
                        "nsfw",
                        "content_warning",
                        "answer",
                        "hidden",
                        "custom",
                    ],
                },
                default: "spoiler",
            },
            KeyDef {
                key: "reveal_icon",
                kind: ValueKind::Text { max_len: 100 },
                default: "⚠️",
            },
            KeyDef {
                key: "reveal_translations",
                kind: ValueKind::JsonStringMap { max_len: 4000 },
                default: "{}",
            },
            KeyDef {
                key: "placeholder_pattern",
                kind: ValueKind::Enum {
                    variants: &["none", "stripes", "crosshatch", "dots", "image"],
                },
                default: "none",
            },
            KeyDef {
                key: "placeholder_image",
                kind: ValueKind::DataUrlOrEmpty,
                default: "",
            },
        ],
    },
    ComponentDef {
        name: "carousel",
        label: "Carousel",
        icon: "i-carbon-carousel-horizontal",
        description: "Swipeable image carousel with navigation arrows, dots, and optional autoplay.",
        keys: &[
            KeyDef {
                key: "transition_speed",
                kind: ValueKind::Integer {
                    min: 100,
                    max: 1000,
                },
                default: "300",
            },
            KeyDef {
                key: "show_arrows",
                kind: ValueKind::Enum {
                    variants: &["true", "false"],
                },
                default: "true",
            },
            KeyDef {
                key: "show_dots",
                kind: ValueKind::Enum {
                    variants: &["true", "false"],
                },
                default: "true",
            },
            KeyDef {
                key: "max_height",
                kind: ValueKind::Integer {
                    min: 200,
                    max: 1000,
                },
                default: "500",
            },
            KeyDef {
                key: "object_fit",
                kind: ValueKind::Enum {
                    variants: &["cover", "contain", "fill"],
                },
                default: "contain",
            },
        ],
    },
    ComponentDef {
        name: "compare",
        label: "Compare",
        icon: "i-carbon-compare",
        description: "Before/after image comparison slider with a draggable handle.",
        keys: &[
            KeyDef {
                key: "handle_color",
                kind: ValueKind::HexColor,
                default: "#ffffff",
            },
            KeyDef {
                key: "handle_width",
                kind: ValueKind::Integer { min: 1, max: 6 },
                default: "3",
            },
            KeyDef {
                key: "show_labels",
                kind: ValueKind::Enum {
                    variants: &["true", "false"],
                },
                default: "true",
            },
        ],
    },
    ComponentDef {
        name: "figure",
        label: "Figure",
        icon: "i-sakka-figure",
        description: "Visual frame treatment for images with captions.",
        keys: &[
            KeyDef {
                key: "style",
                kind: ValueKind::Enum {
                    variants: &["none", "shadow", "polaroid", "editorial", "vintage"],
                },
                default: "none",
            },
            KeyDef {
                key: "caption_align",
                kind: ValueKind::Enum {
                    variants: &["center", "left", "right"],
                },
                default: "center",
            },
        ],
    },
    ComponentDef {
        name: "cards",
        label: "Cards",
        icon: "i-carbon-show-data-cards",
        description: "Depth, border, and image treatment for post cards, space cards, and other card-style elements. Shape comes from the global Shape preset.",
        keys: &[
            KeyDef {
                key: "depth",
                kind: ValueKind::Enum {
                    variants: &["flat", "subtle", "elevated"],
                },
                default: "subtle",
            },
            KeyDef {
                key: "borders",
                kind: ValueKind::Enum {
                    variants: &["none", "hairline", "visible"],
                },
                default: "hairline",
            },
            KeyDef {
                key: "image_style",
                kind: ValueKind::Enum {
                    variants: &["none", "glass", "dominant", "banner", "tint", "cutout"],
                },
                default: "dominant",
            },
        ],
    },
    ComponentDef {
        name: "shape",
        label: "Shape",
        icon: "i-carbon-shape-join",
        description: "Global border radius preset. Applies to cards, buttons, inputs, tags, and other UI elements.",
        keys: &[KeyDef {
            key: "preset",
            kind: ValueKind::Enum {
                variants: &["sharp", "soft", "rounded"],
            },
            default: "soft",
        }],
    },
    ComponentDef {
        name: "buttons",
        label: "Buttons",
        icon: "i-carbon-touch-1",
        description: "Depth and border treatment for buttons. Shape comes from the global Shape preset.",
        keys: &[
            KeyDef {
                key: "depth",
                kind: ValueKind::Enum {
                    variants: &["flat", "subtle", "raised"],
                },
                default: "subtle",
            },
            KeyDef {
                key: "borders",
                kind: ValueKind::Enum {
                    variants: &["none", "hairline", "visible"],
                },
                default: "hairline",
            },
        ],
    },
];

/// The `--radius`, `--radius-sm` and `--radius-lg` values of a Shape preset.
/// Unknown presets get the `soft` values, the default.
pub(crate) fn shape_radii(preset: &str) -> (&'static str, &'static str, &'static str) {
    match preset {
        "sharp" => ("0", "0", "0"),
        "rounded" => ("0.75rem", "0.375rem", "1rem"),
        _ => ("0.5rem", "0.25rem", "0.75rem"),
    }
}

/// The `--btn-shadow` value of a Buttons depth. Unknown depths get `subtle`.
pub(crate) fn button_shadow(depth: &str) -> &'static str {
    match depth {
        "flat" => "none",
        "raised" => "0 2px 4px rgb(0 0 0 / 12%)",
        _ => "0 1px 2px rgb(0 0 0 / 8%)",
    }
}

/// The border value of a Cards or Buttons `borders` setting. Unknown values
/// get `hairline`.
pub(crate) fn chrome_border(borders: &str) -> &'static str {
    match borders {
        "none" => "none",
        "visible" => "1px solid var(--border)",
        _ => "1px solid color-mix(in srgb, var(--border) 50%, transparent)",
    }
}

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
    if let Some(mv) = manifest.and_then(|m| m.get(kd.key))
        && kd.kind.validate(mv)
    {
        return mv.clone();
    }
    kd.default.to_string()
}

/// Where a component-chrome value comes from in the cascade — the visible
/// leg [`resolve_source`] reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ComponentSource {
    Instance,
    Theme,
    Builtin,
}

/// Where [`resolve_key`]'s answer came from — the visible-source leg.
fn resolve_source(
    kd: &KeyDef,
    db: &serde_json::Value,
    manifest: Option<&std::collections::BTreeMap<String, String>>,
) -> ComponentSource {
    if db.get(kd.key).and_then(|v| v.as_str()).is_some() {
        return ComponentSource::Instance;
    }
    if let Some(mv) = manifest.and_then(|m| m.get(kd.key))
        && kd.kind.validate(mv)
    {
        return ComponentSource::Theme;
    }
    ComponentSource::Builtin
}

/// GET/PUT response: effective values, each value's provenance, and what each
/// key becomes on reset (the no-override resolution).
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ComponentConfigState {
    pub values: HashMap<String, String>,
    pub sources: HashMap<String, ComponentSource>,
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
    ComponentConfigState {
        values,
        sources,
        inherited,
    }
}

// ── API response type ─────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Clone, schemars::JsonSchema)]
pub struct ComponentInfo {
    pub name: String,
    pub label: String,
    pub icon: String,
    pub description: String,
}

// ── Handlers ─────────────────────────────────────────────────────────────────

/// `GET /api/components` — list all registered UI components.
pub async fn list_components() -> Json<Vec<ComponentInfo>> {
    Json(
        COMPONENTS
            .iter()
            .map(|c| ComponentInfo {
                name: c.name.to_string(),
                label: c.label.to_string(),
                icon: c.icon.to_string(),
                description: c.description.to_string(),
            })
            .collect(),
    )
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
/// is performed — the operation is all-or-nothing. A save requests a site
/// rebuild, which publishes it.
pub async fn update_config(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    axum::extract::Query(query): axum::extract::Query<ThemeQuery>,
    Json(body): Json<ComponentConfigPatch>,
) -> Result<Json<ComponentConfigState>, ApiError> {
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
    if let Some(serde_json::Value::Object(map)) =
        sakka_db::theme_configs::get(&state.pool, &theme, "component", &name).await?
    {
        config_obj = map;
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
            &state.pool,
            &theme,
            "component",
            &name,
            &serde_json::Value::Object(config_obj),
        )
        .await?;
    }

    // The settings are written into the built stylesheet and pages, so the
    // public site shows the save only after a rebuild.
    state.build_queue.build_background();

    // Re-read and return current state (same cascade as get_config).
    let overrides = sakka_db::theme_configs::get(&state.pool, &theme, "component", &name)
        .await?
        .unwrap_or_default();
    let mc = manifest_components(&state.project_dir, &theme).await;
    Ok(Json(config_state(def, &overrides, mc.get(&name))))
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests;
