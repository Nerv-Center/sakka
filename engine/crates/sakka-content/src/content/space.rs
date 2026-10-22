use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

use super::space_visibility::SpaceVisibility;

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct SpaceConfig {
    pub name: String,
    pub description: Option<String>,
    pub theme: Option<String>,
    #[serde(default = "default_space_type")]
    pub space_type: String,
    /// Blog layout preset: cards, magazine, masonry, list, broadsheet.
    /// Only used for space_type="blog". Defaults to "cards".
    #[serde(default)]
    pub layout: Option<String>,
    /// Custom section override. When set, takes priority over `layout` preset.
    #[serde(default)]
    pub sections: Option<Vec<Section>>,
    /// Cover image filename (from media library) shown as hero banner.
    #[serde(default)]
    pub cover: Option<String>,
    /// Cover image focal point from a linked remix (e.g. "30% 20%").
    /// Set by the builder from the remix's transforms. Not stored in TOML.
    #[serde(default, skip_serializing)]
    pub cover_focal: Option<String>,
    /// Optional looping video cover (media filename). The `cover` image is its
    /// poster/fallback. Used by the "goo" card's video background.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_video: Option<String>,
    /// The effective theme's default card style (its cards component
    /// `image_style`), resolved at config-load time. Render-internal; never stored in TOML.
    #[serde(default, skip_serializing)]
    pub theme_card_default: Option<String>,
    /// Free-text kicker displayed on chapter cards (DB-sourced, e.g. "Chapter 1").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_label: Option<String>,
    /// Per-space accent color as a hex string (DB-sourced). `None` inherits the
    /// theme accent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_color: Option<String>,
    /// Card visual source: one of CARD_SOURCES. None/unknown resolves to "auto".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_source: Option<String>,
    /// Curated card animation id (one of CARD_ANIMATIONS), only when
    /// card_source == "animation". None = none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_animation: Option<String>,
    /// Read leniently: an empty or unknown value is private.
    #[serde(default, deserialize_with = "SpaceVisibility::deserialize_stored")]
    pub visibility: SpaceVisibility,
    /// Default visibility for new posts created in this space.
    /// When set, new posts inherit this instead of "public".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_visibility: Option<String>,
    /// Default content license for posts in this space (e.g. "CC-BY-4.0").
    /// Falls back to the global `default_license` if unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_license: Option<String>,
    /// Named media backend for this space (e.g. "bunny", "wasabi").
    /// When set, media URLs in compiled posts use this backend's public_url
    /// instead of the site default. Enables per-space CDN selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend_name: Option<String>,
}

impl SpaceConfig {
    /// Parse the `_space.toml` at `path`, warning on stderr, naming the file,
    /// when its visibility is not public, unlisted or private, since the space
    /// is then treated as private.
    pub fn from_toml_file(text: &str, path: &Path) -> Result<Self, toml::de::Error> {
        let mut config: Self = toml::from_str(text)?;
        if let Some(written) = toml::from_str::<toml::Table>(text)?
            .get("visibility")
            .and_then(|value| value.as_str())
        {
            config.visibility = SpaceVisibility::from_stored_in(written, &path.display());
        }
        Ok(config)
    }
}

pub const CARD_SOURCES: &[&str] = &["auto", "og", "video", "animation"];

/// Curated card animation ids; the matching `.fx-<id>` CSS effects ship in the
/// theme's card-animations.css.
pub const CARD_ANIMATIONS: &[&str] = &["drift", "aurora", "shimmer", "mesh"];

/// The legacy curated list of grid card style names. **Not a render gate.** The
/// per-theme `[cards.*]` catalog (`render::pages::build_card_catalog`) is the
/// single source of truth for which styles render: `home_spaces.html` resolves a
/// section's `card_style` against that catalog and clamps an unknown key to the
/// theme default. Do NOT re-introduce a `CARD_STYLES.contains(...)` filter on any
/// render path — it silently drops catalog styles this list never enumerated
/// (e.g. `glass`, `dominant`), the exact bug such a filter once caused. Retained
/// only as a record of the legacy names the template still aliases
/// (`gallery` -> `glass`, `standard` -> default).
pub const CARD_STYLES: &[&str] = &[
    "standard",
    "editorial",
    "gallery",
    "chapter",
    "minimal",
    "goo",
];

/// The resolved card-identity visual a card style renders. og:card is the floor.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum CardVisual {
    /// /media/<cover>
    Cover { src: String },
    /// /media/<cover_video> with /media/<cover> as poster (empty poster if no cover)
    Video { src: String, poster: String },
    /// a CARD_ANIMATIONS id
    Animation { anim: String },
    /// <base_path>/og-image.png — the deliberately text-forward body (opt-in).
    Og { src: String },
    /// No face — a cover-less space renders the theme-nameplate (its name +
    /// tagline cast onto the theme's colors in CSS), not the og:card PNG. The og
    /// PNG is still generated for the social og:image meta (a separate path).
    None,
}

/// Resolve a space's chosen source to the visual its card renders.
/// Order: an explicit source wins; a cover-less space resolves to `None`
/// (the theme-nameplate). `og` is an explicit opt-in, not the floor.
pub fn resolve_card_visual(cfg: &SpaceConfig, base_path: &str) -> CardVisual {
    let og = || CardVisual::Og {
        src: format!("{}/og-image.png", base_path),
    };
    let cover = || {
        cfg.cover
            .as_deref()
            .filter(|c| !c.is_empty())
            .map(|c| CardVisual::Cover {
                src: format!("/media/{}", c),
            })
    };
    match cfg.card_source.as_deref().unwrap_or("auto") {
        "og" => og(),
        "video" => cfg
            .cover_video
            .as_deref()
            .filter(|v| !v.is_empty())
            .map(|v| CardVisual::Video {
                src: format!("/media/{}", v),
                poster: cfg
                    .cover
                    .as_deref()
                    .filter(|c| !c.is_empty())
                    .map(|c| format!("/media/{}", c))
                    .unwrap_or_default(),
            })
            .or_else(cover)
            .unwrap_or(CardVisual::None),
        "animation" => match cfg
            .card_animation
            .as_deref()
            .filter(|a| CARD_ANIMATIONS.contains(a))
        {
            Some(a) => CardVisual::Animation {
                anim: a.to_string(),
            },
            None => CardVisual::None,
        },
        _ => cover().unwrap_or(CardVisual::None),
    }
}

fn default_space_type() -> String {
    "blog".to_string()
}

/// A typed section block with configurable props.
/// Sections compose a space's index page layout.
#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct Section {
    #[serde(rename = "type")]
    pub section_type: String,
    #[serde(flatten)]
    pub props: HashMap<String, toml::Value>,
}

/// Known section types for validation.
///
/// `posts` is the post-collection section: its arrangement is a `section_style`
/// catalog pick, not the type. The seven `post_<arr>` entries are the legacy
/// arrangement types — kept valid so stored sections still load and render (the
/// renderer maps `post_<arr>` to the matching built-in style), but no longer
/// offered in the authoring menu (see `api::spaces::section_types`).
pub const SECTION_TYPES: &[&str] = &[
    "posts",
    "hero",
    "post_grid",
    "post_hero",
    "post_masonry",
    "post_list",
    "post_lead",
    "post_columns",
    "post_editorial",
    "masthead",
];

/// How many posts a section consumes from the shared pool.
/// Returns None for "all remaining".
pub fn section_post_demand(section: &Section) -> Option<usize> {
    match section.section_type.as_str() {
        "masthead" => Some(0),
        "post_hero" => {
            let sidebar = section
                .props
                .get("sidebar_count")
                .and_then(|v| v.as_integer())
                .unwrap_or(3) as usize;
            Some(1 + sidebar)
        }
        "post_lead" => {
            let sidebar = section
                .props
                .get("sidebar_count")
                .and_then(|v| v.as_integer())
                .unwrap_or(4) as usize;
            Some(1 + sidebar)
        }
        "hero" => Some(
            section
                .props
                .get("limit")
                .and_then(|v| v.as_integer())
                .map(|n| n as usize)
                .unwrap_or(5),
        ),
        // posts (and the legacy grid/masonry/list/columns/editorial arrangements):
        // a `limit` or all remaining. The arrangement's feature/sidebar split, if
        // any, is pure CSS (:first-child), so the count is just how many to show.
        _ => section
            .props
            .get("limit")
            .and_then(|v| v.as_integer())
            .map(|n| n as usize),
    }
}

fn section(section_type: &str, props: &[(&str, i64)]) -> Section {
    Section {
        section_type: section_type.to_string(),
        props: props
            .iter()
            .map(|(k, v)| (k.to_string(), toml::Value::Integer(*v)))
            .collect(),
    }
}

/// A `posts` section in a given `section_style` (the catalog arrangement), with
/// an optional post `limit`. The feature/sidebar split of hero/lead is CSS, so a
/// limit is just the total post count.
fn posts_section(style: &str, limit: Option<i64>) -> Section {
    let mut props = HashMap::new();
    props.insert(
        "section_style".to_string(),
        toml::Value::String(style.to_string()),
    );
    if let Some(n) = limit {
        props.insert("limit".to_string(), toml::Value::Integer(n));
    }
    Section {
        section_type: "posts".to_string(),
        props,
    }
}

/// Expand a preset name into its section array. Presets now compose `posts`
/// sections by `section_style` (the arrangement); `masthead` stays its own type.
pub fn expand_preset(name: &str) -> Vec<Section> {
    match name {
        "cards" => vec![posts_section("grid", None)],
        "magazine" => vec![posts_section("hero", Some(4)), posts_section("grid", None)],
        "masonry" => vec![posts_section("masonry", None)],
        "list" => vec![posts_section("list", None)],
        "broadsheet" => vec![
            section("masthead", &[]),
            posts_section("lead", Some(5)),
            posts_section("columns", None),
        ],
        _ => vec![posts_section("grid", None)],
    }
}

/// Resolve sections from config: sections > layout preset > "cards".
pub fn resolve_sections(config: &SpaceConfig) -> Vec<Section> {
    if let Some(sections) = &config.sections
        && !sections.is_empty()
    {
        return sections.clone();
    }
    let preset = config.layout.as_deref().unwrap_or("cards");
    expand_preset(preset)
}

/// Hard cap on sections per space (mirrors the home-sections cap).
pub const MAX_SECTIONS: usize = 20;

/// Validate a section list before persisting it.
///
/// Types must be known ([`SECTION_TYPES`]) and the props the engine consumes
/// must be in-range integers when present: `limit` 1..=100 (post allocation),
/// `sidebar_count` 0..=10 (hero/lead allocation). Hero string-enum props
/// (`source`, `mascot_size`, `mascot_layer`, `mascot_anchor`, `sidebar_bg`) must
/// be in their allowed set when present. `background_color`/`background_image`
/// are validated as a CSS-injection guard: `space_index.html` interpolates both
/// raw into an inline `style="..."` attribute on the public space landing page,
/// and Tera's HTML autoescape does not cover the characters that matter for a
/// style-attribute breakout (`; : ( )`). Unknown prop keys otherwise pass —
/// templates ignore them, and rejecting them would break forward compat; only
/// props that reach a style/attribute sink are an exception to that rule.
pub fn validate_sections(sections: &[Section]) -> Result<(), String> {
    if sections.len() > MAX_SECTIONS {
        return Err(format!("Maximum {MAX_SECTIONS} sections allowed"));
    }
    for (i, sec) in sections.iter().enumerate() {
        if !SECTION_TYPES.contains(&sec.section_type.as_str()) {
            return Err(format!(
                "Unknown section type '{}' at index {i}",
                sec.section_type
            ));
        }
        let int_prop = |key: &str| -> Result<Option<i64>, String> {
            match sec.props.get(key) {
                None => Ok(None),
                Some(v) => v
                    .as_integer()
                    .map(Some)
                    .ok_or_else(|| format!("Section {i}: '{key}' must be an integer")),
            }
        };
        if let Some(limit) = int_prop("limit")?
            && !(1..=100).contains(&limit)
        {
            return Err(format!("Section {i}: 'limit' must be between 1 and 100"));
        }
        if let Some(sidebar) = int_prop("sidebar_count")?
            && !(0..=10).contains(&sidebar)
        {
            return Err(format!(
                "Section {i}: 'sidebar_count' must be between 0 and 10"
            ));
        }
        // String-enum props (hero). Absent passes; present must be in-set. Unknown
        // keys still pass (templates ignore them; rejecting breaks forward compat).
        let str_enum = |key: &str, allowed: &[&str]| -> Result<(), String> {
            match sec.props.get(key).and_then(|v| v.as_str()) {
                Some(v) if !allowed.contains(&v) => {
                    Err(format!("Section {i}: '{key}' must be one of {allowed:?}"))
                }
                _ => Ok(()),
            }
        };
        str_enum("source", &["recent", "picked", "spaces"])?;
        str_enum("mascot_size", &["sm", "md", "lg", "xl"])?;
        str_enum("mascot_layer", &["behind", "front"])?;
        str_enum(
            "mascot_anchor",
            &["bottom-right", "bottom-left", "right", "bottom-center"],
        )?;
        str_enum("sidebar_bg", &["transparent", "solid"])?;

        // Style-bound props: `space_index.html` interpolates both of these raw
        // into an inline `style="..."` attribute (background-color directly,
        // background-image inside a `url('/media/{{ bg }}')`). Tera's HTML
        // autoescape covers `< > & " '` but not `; : ( )`, so an unconstrained
        // value here is a stored-CSS-injection vector on the PUBLIC space
        // landing page (defacement/clickjacking). Only props that reach that
        // sink are validated — unknown non-style keys still pass untouched.
        if let Some(color) = sec.props.get("background_color").and_then(|v| v.as_str()) {
            // Hex (#rgb/#rgba/#rrggbb/#rrggbbaa) or a bare CSS color name.
            // TODO: dedupe with home_sections' bg_color validator
            // (engine/src/api/home_sections.rs::validate_sections) — identical
            // acceptance rule, duplicated because that module lives in the
            // `sakka` binary crate (downstream of sakka-content) and this crate
            // has no dependency path back to it.
            let ok = color.is_empty()
                || (color.starts_with('#')
                    && (4..=9).contains(&color.len())
                    && color[1..].chars().all(|c| c.is_ascii_hexdigit()))
                || color.chars().all(|c| c.is_ascii_alphabetic());
            if !ok {
                return Err(format!(
                    "Section {i}: 'background_color' must be a hex color or a CSS color name"
                ));
            }
        }
        if let Some(image) = sec.props.get("background_image").and_then(|v| v.as_str())
            && image.contains([';', ':', '\'', '"', '(', ')'])
        {
            return Err(format!(
                "Section {i}: 'background_image' must not contain ';', ':', quotes, or parentheses"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
