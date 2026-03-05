use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Serialize;
use std::collections::HashMap;

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use super::{require_admin, ApiError};

// ── Value kinds ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy)]
enum ValueKind {
    /// Whole number within an inclusive range.
    Integer { min: i32, max: i32 },
    /// CSS hex color: `#rgb` or `#rrggbb`, case-insensitive.
    HexColor,
}

impl ValueKind {
    fn validate(self, value: &str) -> bool {
        match self {
            ValueKind::Integer { min, max } => value
                .trim()
                .parse::<i32>()
                .map_or(false, |n| n >= min && n <= max),
            ValueKind::HexColor => {
                let v = value.trim();
                v.starts_with('#') && {
                    let hex = &v[1..];
                    (hex.len() == 3 || hex.len() == 6)
                        && hex.chars().all(|c| c.is_ascii_hexdigit())
                }
            }
        }
    }

    fn error_msg(self, key: &str) -> String {
        match self {
            ValueKind::Integer { min, max } =>
                format!("'{key}' must be an integer between {min} and {max}"),
            ValueKind::HexColor =>
                format!("'{key}' must be a hex color (#rgb or #rrggbb)"),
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
    /// Prefix for all DB keys belonging to this component.
    db_prefix:   &'static str,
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
        db_prefix:   "component.spoiler.",
        keys: &[
            KeyDef { key: "blur_amount",    kind: ValueKind::Integer { min: 1, max: 30 }, default: "10"      },
            KeyDef { key: "placeholder_bg", kind: ValueKind::HexColor,                   default: "#111111"  },
            KeyDef { key: "placeholder_fg", kind: ValueKind::HexColor,                   default: "#ffffff"  },
        ],
    },
];

fn find_component(name: &str) -> Option<&'static ComponentDef> {
    COMPONENTS.iter().find(|c| c.name == name)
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

/// `GET /api/components/:name/config` — read config for a component.
pub async fn get_config(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<Json<HashMap<String, String>>, ApiError> {
    let Some(def) = find_component(&name) else {
        return Err(ApiError::not_found(format!("unknown component: {name}")));
    };

    let mut out = HashMap::new();
    for kd in def.keys {
        let db_key = format!("{}{}", def.db_prefix, kd.key);
        let val = sakka_db::settings::get(&state.pool, &db_key).await?
            .unwrap_or_else(|| kd.default.to_string());
        out.insert(kd.key.to_string(), val);
    }
    Ok(Json(out))
}

/// `PUT /api/components/:name/config` — validate and write config to DB.
///
/// All keys and values are validated against the registry before any write
/// is performed — the operation is all-or-nothing.
pub async fn update_config(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(name): Path<String>,
    Json(body): Json<HashMap<String, String>>,
) -> Result<Json<HashMap<String, String>>, ApiError> {
    require_admin(&user)?;

    let Some(def) = find_component(&name) else {
        return Err(ApiError::not_found(format!("unknown component: {name}")));
    };

    // Validate everything before writing anything.
    for (key, val) in &body {
        let Some(kd) = def.keys.iter().find(|k| k.key == key.as_str()) else {
            return Err(ApiError::bad_request(format!(
                "unknown config key for component '{name}': {key}"
            )));
        };
        if !kd.kind.validate(val) {
            return Err(ApiError::bad_request(kd.kind.error_msg(key)));
        }
    }

    for (key, val) in &body {
        let db_key = format!("{}{}", def.db_prefix, key);
        sakka_db::settings::set(&state.pool, &db_key, val).await?;
    }

    // Re-read and return current state.
    let mut out = HashMap::new();
    for kd in def.keys {
        let db_key = format!("{}{}", def.db_prefix, kd.key);
        let val = sakka_db::settings::get(&state.pool, &db_key).await?
            .unwrap_or_else(|| kd.default.to_string());
        out.insert(kd.key.to_string(), val);
    }
    Ok(Json(out))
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
        "spoiler" => spoiler_fixture(&state).await,
        _ => Err(ApiError::not_found(format!("unknown component: {name}"))),
    }
}

async fn spoiler_fixture(state: &AppState) -> Result<Response, ApiError> {
    let def = find_component("spoiler").expect("spoiler is always in COMPONENTS");

    let mut cfg: HashMap<&str, String> = HashMap::new();
    for kd in def.keys {
        let db_key = format!("{}{}", def.db_prefix, kd.key);
        let val = sakka_db::settings::get(&state.pool, &db_key).await?
            .unwrap_or_else(|| kd.default.to_string());
        cfg.insert(kd.key, val);
    }

    // Values are validated on write (integer range + hex color only),
    // so direct interpolation into CSS here is safe.
    let blur = cfg.get("blur_amount").map(|s| s.as_str()).unwrap_or("10");
    let bg   = cfg.get("placeholder_bg").map(|s| s.as_str()).unwrap_or("#111111");
    let fg   = cfg.get("placeholder_fg").map(|s| s.as_str()).unwrap_or("#ffffff");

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
    .demo-image {{
      width: 100%; height: 180px; border-radius: 6px;
      background: linear-gradient(135deg, #667eea 0%, #764ba2 100%);
      display: block;
    }}
  </style>
</head>
<body>

<svg xmlns="http://www.w3.org/2000/svg"
     style="position:absolute;width:0;height:0;overflow:hidden" aria-hidden="true">
  <filter id="sp-pixelate" x="0%" y="0%" width="100%" height="100%"
          color-interpolation-filters="sRGB">
    <feFlood x="4" y="4" height="2" width="2"/>
    <feComposite width="10" height="10"/>
    <feTile result="a"/>
    <feComposite in="SourceGraphic" in2="a" operator="in"/>
    <feMorphology operator="dilate" radius="5"/>
  </filter>
  <filter id="sp-pixelate-censored" x="0%" y="0%" width="100%" height="100%"
          color-interpolation-filters="sRGB">
    <feGaussianBlur in="SourceGraphic" stdDeviation="1.5" result="blurred"/>
    <feFlood x="4" y="4" height="2" width="2"/>
    <feComposite width="10" height="10"/>
    <feTile result="a"/>
    <feComposite in="blurred" in2="a" operator="in"/>
    <feMorphology operator="dilate" radius="5"/>
  </filter>
</svg>

<div class="preview-section">
  <h2>Blur — text</h2>
  <input type="checkbox" id="s1" class="sp-toggle">
  <div class="sp-wrap">
    <div class="sp-blur">
      <div class="sp-body demo-text">
        Snape kills Dumbledore. The Red Wedding happens in season 3.
        Darth Vader is Luke's father.
      </div>
    </div>
    <label for="s1" class="sp-btn"><span class="sp-btn-label">&#9888; Spoiler — click to reveal</span></label>
  </div>
  <label for="s1" class="sp-rehide">&#8617; Re-hide</label>
</div>

<div class="preview-section">
  <h2>Black box — text</h2>
  <input type="checkbox" id="s2" class="sp-toggle">
  <div class="sp-wrap">
    <div class="sp-body demo-text">
      Snape kills Dumbledore. The Red Wedding happens in season 3.
      Darth Vader is Luke's father.
    </div>
    <label for="s2" class="sp-btn sp-btn-dark"><span class="sp-btn-label">&#9888; Spoiler — click to reveal</span></label>
  </div>
  <label for="s2" class="sp-rehide">&#8617; Re-hide</label>
</div>

<div class="preview-section">
  <h2>Blur — image</h2>
  <input type="checkbox" id="s3" class="sp-toggle">
  <div class="sp-wrap">
    <div class="sp-blur">
      <div class="sp-body"><div class="demo-image"></div></div>
    </div>
    <label for="s3" class="sp-btn"><span class="sp-btn-label">&#9888; Spoiler — click to reveal</span></label>
  </div>
  <label for="s3" class="sp-rehide">&#8617; Re-hide</label>
</div>

<div class="preview-section">
  <h2>Mosaic — image</h2>
  <input type="checkbox" id="s4" class="sp-toggle">
  <div class="sp-wrap">
    <div class="sp-mosaic">
      <div class="sp-body"><div class="demo-image"></div></div>
    </div>
    <label for="s4" class="sp-btn"><span class="sp-btn-label">&#9888; Spoiler — click to reveal</span></label>
  </div>
  <label for="s4" class="sp-rehide">&#8617; Re-hide</label>
</div>

<div class="preview-section">
  <h2>Censored (mosaic + blur) — image</h2>
  <input type="checkbox" id="s5" class="sp-toggle">
  <div class="sp-wrap">
    <div class="sp-censored">
      <div class="sp-body"><div class="demo-image"></div></div>
    </div>
    <label for="s5" class="sp-btn"><span class="sp-btn-label">&#9888; Spoiler — click to reveal</span></label>
  </div>
  <label for="s5" class="sp-rehide">&#8617; Re-hide</label>
</div>

<script src="/static/components.js" defer></script>
</body>
</html>"#);

    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response())
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_registry_contains_spoiler() {
        assert!(find_component("spoiler").is_some());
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
        assert!(keys.contains(&"placeholder_bg"));
        assert!(keys.contains(&"placeholder_fg"));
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
}
