use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Deserialize, Serialize, Clone)]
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
    /// Space visibility: "public" (default), "unlisted", "private".
    #[serde(default = "default_visibility")]
    pub visibility: String,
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

pub const SPACE_VISIBILITIES: &[&str] = &["public", "unlisted", "private"];

fn default_visibility() -> String {
    "public".to_string()
}

impl SpaceConfig {
    pub fn is_public(&self) -> bool {
        self.visibility == "public"
    }
    pub fn is_unlisted(&self) -> bool {
        self.visibility == "unlisted"
    }
    pub fn is_private(&self) -> bool {
        self.visibility == "private"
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
    /// a CARD_ANIMATIONS id (B3)
    Animation { anim: String },
    /// <base_path>/og-image.png — the deliberately text-forward body (opt-in).
    Og { src: String },
    /// No face — a cover-less space renders the theme-nameplate (its name +
    /// tagline cast onto the theme's colors in CSS), not the og:card PNG. The og
    /// PNG is still generated for the social og:image meta (a separate path).
    None,
}

/// Resolve a space's chosen source to the visual its card renders.
/// Order honors the spec: an explicit source wins; a cover-less space resolves
/// to `None` (the theme-nameplate). `og` is an explicit opt-in, not the floor.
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
#[derive(Debug, Deserialize, Serialize, Clone)]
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
        if let Some(limit) = int_prop("limit")? {
            if !(1..=100).contains(&limit) {
                return Err(format!("Section {i}: 'limit' must be between 1 and 100"));
            }
        }
        if let Some(sidebar) = int_prop("sidebar_count")? {
            if !(0..=10).contains(&sidebar) {
                return Err(format!(
                    "Section {i}: 'sidebar_count' must be between 0 and 10"
                ));
            }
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
mod tests {
    use super::*;

    #[test]
    fn expand_preset_cards() {
        let sections = expand_preset("cards");
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].section_type, "posts");
        assert_eq!(sections[0].props["section_style"].as_str(), Some("grid"));
    }

    #[test]
    fn expand_preset_magazine() {
        let sections = expand_preset("magazine");
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].section_type, "posts");
        assert_eq!(sections[0].props["section_style"].as_str(), Some("hero"));
        assert_eq!(sections[0].props["limit"].as_integer(), Some(4));
        assert_eq!(sections[1].section_type, "posts");
        assert_eq!(sections[1].props["section_style"].as_str(), Some("grid"));
    }

    #[test]
    fn expand_preset_broadsheet() {
        let sections = expand_preset("broadsheet");
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0].section_type, "masthead");
        assert_eq!(sections[1].section_type, "posts");
        assert_eq!(sections[1].props["section_style"].as_str(), Some("lead"));
        assert_eq!(sections[2].section_type, "posts");
        assert_eq!(sections[2].props["section_style"].as_str(), Some("columns"));
    }

    #[test]
    fn expand_unknown_falls_back_to_cards() {
        let sections = expand_preset("nonexistent");
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].section_type, "posts");
        assert_eq!(sections[0].props["section_style"].as_str(), Some("grid"));
    }

    // ── validate_sections ──

    #[test]
    fn validate_accepts_every_preset_expansion() {
        for preset in ["cards", "magazine", "masonry", "list", "broadsheet"] {
            assert!(
                validate_sections(&expand_preset(preset)).is_ok(),
                "preset '{preset}' must validate"
            );
        }
    }

    #[test]
    fn validate_rejects_unknown_type() {
        let bad = vec![section("post_carousel", &[])];
        let err = validate_sections(&bad).unwrap_err();
        assert!(
            err.contains("Unknown section type 'post_carousel'"),
            "{err}"
        );
    }

    #[test]
    fn validate_rejects_too_many_sections() {
        let many: Vec<Section> = (0..21).map(|_| section("post_grid", &[])).collect();
        assert!(validate_sections(&many).unwrap_err().contains("Maximum 20"));
    }

    #[test]
    fn validate_rejects_out_of_range_limit() {
        for bad in [0, 101] {
            let s = vec![section("post_grid", &[("limit", bad)])];
            let err = validate_sections(&s).unwrap_err();
            assert!(err.contains("'limit' must be between 1 and 100"), "{err}");
        }
        let ok = vec![
            section("post_grid", &[("limit", 1)]),
            section("post_list", &[("limit", 100)]),
        ];
        assert!(validate_sections(&ok).is_ok());
    }

    #[test]
    fn validate_rejects_out_of_range_sidebar_count() {
        let s = vec![section("post_hero", &[("sidebar_count", 11)])];
        let err = validate_sections(&s).unwrap_err();
        assert!(
            err.contains("'sidebar_count' must be between 0 and 10"),
            "{err}"
        );
        let ok = vec![section("post_lead", &[("sidebar_count", 0)])];
        assert!(validate_sections(&ok).is_ok());
    }

    #[test]
    fn validate_rejects_non_integer_prop() {
        let mut props = HashMap::new();
        props.insert("limit".to_string(), toml::Value::String("six".into()));
        let s = vec![Section {
            section_type: "post_grid".into(),
            props,
        }];
        let err = validate_sections(&s).unwrap_err();
        assert!(err.contains("'limit' must be an integer"), "{err}");
    }

    #[test]
    fn validate_allows_unknown_prop_keys() {
        let mut props = HashMap::new();
        props.insert("columns".to_string(), toml::Value::Integer(3));
        props.insert("future_knob".to_string(), toml::Value::String("x".into()));
        let s = vec![Section {
            section_type: "post_masonry".into(),
            props,
        }];
        assert!(validate_sections(&s).is_ok());
    }

    // ── validate_sections: style-bound prop CSS-injection guard ──
    //
    // space_index.html interpolates `background_color`/`background_image` raw
    // into an inline `style="..."` attribute. A space-admin (lower trust than
    // site-admin) can otherwise inject arbitrary CSS onto the PUBLIC space
    // landing page (defacement/clickjacking) via `PUT /spaces/{space}/settings`.

    fn section_with_str_prop(section_type: &str, key: &str, value: &str) -> Section {
        let mut props = HashMap::new();
        props.insert(key.to_string(), toml::Value::String(value.to_string()));
        Section {
            section_type: section_type.to_string(),
            props,
        }
    }

    #[test]
    fn regression_validate_rejects_css_injection_in_background_color() {
        let bad = vec![section_with_str_prop(
            "posts",
            "background_color",
            "red;position:fixed;inset:0;z-index:9999;background:#000",
        )];
        let err = validate_sections(&bad).unwrap_err();
        assert!(err.contains("'background_color'"), "{err}");
    }

    #[test]
    fn validate_accepts_valid_background_color_formats() {
        for good in ["#aabbcc", "#abc", "red"] {
            let s = vec![section_with_str_prop("posts", "background_color", good)];
            assert!(validate_sections(&s).is_ok(), "'{good}' should be accepted");
        }
    }

    #[test]
    fn regression_validate_rejects_css_injection_in_background_image() {
        // Breaks out of the template's background-image:url('/media/{{ bg }}')
        // sink. Tera's HTML autoescape turns `'` into `&#x27;`, but the browser
        // decodes that entity before the CSS parser ever sees the attribute
        // value, so the escaped quote still closes the url() string.
        let bad = vec![section_with_str_prop(
            "posts",
            "background_image",
            "x');position:fixed;inset:0;z-index:9999;background:red;--x:url('",
        )];
        let err = validate_sections(&bad).unwrap_err();
        assert!(err.contains("'background_image'"), "{err}");
    }

    #[test]
    fn validate_accepts_plain_background_image_filename() {
        let s = vec![section_with_str_prop(
            "posts",
            "background_image",
            "cover.jpg",
        )];
        assert!(validate_sections(&s).is_ok());
    }

    #[test]
    fn validate_allows_unknown_non_style_prop_key() {
        // A truly unknown, non-style-bound key must still pass — templates
        // ignore it, and rejecting it would break forward compat. Unlike
        // background_color/background_image (which reach the style="..." sink
        // in space_index.html), this key reaches no sink, so even
        // injection-shaped characters must not be over-restricted.
        let s = vec![section_with_str_prop(
            "posts",
            "future_knob",
            "anything;goes:here",
        )];
        assert!(validate_sections(&s).is_ok());
    }

    #[test]
    fn resolve_uses_sections_when_present() {
        let config = SpaceConfig {
            name: "Test".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: Some("magazine".into()),
            sections: Some(vec![section("post_list", &[])]),
            cover: None,
            cover_focal: None,
            cover_video: None,
            theme_card_default: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            backend_name: None,
        };
        let resolved = resolve_sections(&config);
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].section_type, "post_list");
    }

    #[test]
    fn resolve_uses_layout_when_no_sections() {
        let config = SpaceConfig {
            name: "Test".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: Some("broadsheet".into()),
            sections: None,
            cover: None,
            cover_focal: None,
            cover_video: None,
            theme_card_default: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            backend_name: None,
        };
        let resolved = resolve_sections(&config);
        assert_eq!(resolved.len(), 3);
        assert_eq!(resolved[0].section_type, "masthead");
    }

    #[test]
    fn resolve_defaults_to_cards() {
        let config = SpaceConfig {
            name: "Test".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections: None,
            cover: None,
            cover_focal: None,
            cover_video: None,
            theme_card_default: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            backend_name: None,
        };
        let resolved = resolve_sections(&config);
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].section_type, "posts");
    }

    #[test]
    fn resolve_ignores_empty_sections_vec() {
        let config = SpaceConfig {
            name: "Test".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: Some("magazine".into()),
            sections: Some(vec![]),
            cover: None,
            cover_focal: None,
            cover_video: None,
            theme_card_default: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            backend_name: None,
        };
        let resolved = resolve_sections(&config);
        assert_eq!(resolved.len(), 2);
        assert_eq!(resolved[0].section_type, "posts");
    }

    #[test]
    fn section_demand_masthead_zero() {
        let s = section("masthead", &[]);
        assert_eq!(section_post_demand(&s), Some(0));
    }

    #[test]
    fn section_demand_hero_default() {
        let s = section("post_hero", &[]);
        assert_eq!(section_post_demand(&s), Some(4)); // 1 + 3
    }

    #[test]
    fn section_demand_hero_custom_sidebar() {
        let s = section("post_hero", &[("sidebar_count", 5)]);
        assert_eq!(section_post_demand(&s), Some(6)); // 1 + 5
    }

    #[test]
    fn section_demand_lead_default() {
        let s = section("post_lead", &[]);
        assert_eq!(section_post_demand(&s), Some(5)); // 1 + 4
    }

    #[test]
    fn section_demand_grid_unlimited() {
        let s = section("post_grid", &[]);
        assert_eq!(section_post_demand(&s), None);
    }

    #[test]
    fn section_demand_grid_with_limit() {
        let s = section("post_grid", &[("limit", 6)]);
        assert_eq!(section_post_demand(&s), Some(6));
    }

    #[test]
    fn section_demand_posts_is_limit_or_all() {
        // A `posts` section's count is just `limit` (or all) regardless of its
        // section_style — the arrangement's feature/sidebar split is CSS.
        let mut props = HashMap::new();
        props.insert("section_style".into(), toml::Value::String("hero".into()));
        let all = Section {
            section_type: "posts".into(),
            props: props.clone(),
        };
        assert_eq!(section_post_demand(&all), None);
        props.insert("limit".into(), toml::Value::Integer(5));
        let capped = Section {
            section_type: "posts".into(),
            props,
        };
        assert_eq!(section_post_demand(&capped), Some(5));
    }

    #[test]
    fn visibility_defaults_to_public() {
        let toml_str = r#"name = "Test""#;
        let config: SpaceConfig = toml::from_str(toml_str).unwrap();
        assert_eq!(config.visibility, "public");
        assert!(config.is_public());
        assert!(!config.is_unlisted());
        assert!(!config.is_private());
        assert!(config.default_visibility.is_none());
    }

    #[test]
    fn visibility_unlisted_round_trip() {
        let toml_str = r#"
name = "Hidden"
visibility = "unlisted"
"#;
        let config: SpaceConfig = toml::from_str(toml_str).unwrap();
        assert!(config.is_unlisted());

        let serialized = toml::to_string_pretty(&config).unwrap();
        let reparsed: SpaceConfig = toml::from_str(&serialized).unwrap();
        assert_eq!(reparsed.visibility, "unlisted");
    }

    #[test]
    fn visibility_private_round_trip() {
        let toml_str = r#"
name = "Secret"
visibility = "private"
"#;
        let config: SpaceConfig = toml::from_str(toml_str).unwrap();
        assert!(config.is_private());
    }

    #[test]
    fn default_visibility_round_trip() {
        let toml_str = r#"
name = "Test"
default_visibility = "unlisted"
"#;
        let config: SpaceConfig = toml::from_str(toml_str).unwrap();
        assert_eq!(config.default_visibility.as_deref(), Some("unlisted"));

        let serialized = toml::to_string_pretty(&config).unwrap();
        let reparsed: SpaceConfig = toml::from_str(&serialized).unwrap();
        assert_eq!(reparsed.default_visibility.as_deref(), Some("unlisted"));
    }

    #[test]
    fn default_visibility_omitted_when_none() {
        let config = SpaceConfig {
            name: "Test".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections: None,
            cover: None,
            cover_focal: None,
            cover_video: None,
            theme_card_default: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            backend_name: None,
        };
        let serialized = toml::to_string_pretty(&config).unwrap();
        assert!(!serialized.contains("default_visibility"));
    }

    #[test]
    fn post_editorial_is_a_known_collection_section() {
        // It's in the vocabulary…
        assert!(SECTION_TYPES.contains(&"post_editorial"));
        // …and consumes a limit-or-all like the other collection types.
        let all = section("post_editorial", &[]);
        assert_eq!(section_post_demand(&all), None);
        let capped = section("post_editorial", &[("limit", 4)]);
        assert_eq!(section_post_demand(&capped), Some(4));
        // …and validates.
        assert!(validate_sections(&[section("post_editorial", &[("limit", 6)])]).is_ok());
    }

    #[test]
    fn toml_round_trip_with_sections() {
        let toml_str = r#"
name = "Test Blog"
space_type = "blog"

[[sections]]
type = "post_hero"
sidebar_count = 3

[[sections]]
type = "post_grid"
columns = 4
"#;
        let config: SpaceConfig = toml::from_str(toml_str).unwrap();
        let sections = config.sections.unwrap();
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].section_type, "post_hero");
        assert_eq!(sections[0].props["sidebar_count"].as_integer(), Some(3));
        assert_eq!(sections[1].section_type, "post_grid");
        assert_eq!(sections[1].props["columns"].as_integer(), Some(4));
    }

    // ── resolve_card_visual ──

    fn cfg(
        source: Option<&str>,
        cover: Option<&str>,
        video: Option<&str>,
        anim: Option<&str>,
    ) -> SpaceConfig {
        SpaceConfig {
            name: "S".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections: None,
            cover: cover.map(String::from),
            cover_focal: None,
            cover_video: video.map(String::from),
            theme_card_default: None,
            card_label: None,
            accent_color: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            backend_name: None,
            card_source: source.map(String::from),
            card_animation: anim.map(String::from),
        }
    }

    #[test]
    fn resolve_card_visual_covers_every_source() {
        let bp = "/blogs/s";
        assert!(matches!(
            resolve_card_visual(&cfg(Some("auto"), Some("c.jpg"), None, None), bp),
            CardVisual::Cover { .. }
        ));
        assert!(matches!(
            resolve_card_visual(&cfg(None, None, None, None), bp),
            CardVisual::None
        ));
        assert!(matches!(
            resolve_card_visual(&cfg(Some("og"), Some("c.jpg"), None, None), bp),
            CardVisual::Og { .. }
        ));
        assert!(matches!(
            resolve_card_visual(&cfg(Some("video"), Some("c.jpg"), Some("v.mp4"), None), bp),
            CardVisual::Video { .. }
        ));
        assert!(matches!(
            resolve_card_visual(&cfg(Some("video"), Some("c.jpg"), None, None), bp),
            CardVisual::Cover { .. }
        ));
        assert!(matches!(
            resolve_card_visual(&cfg(Some("video"), None, None, None), bp),
            CardVisual::None
        ));
        assert!(matches!(
            resolve_card_visual(&cfg(Some("animation"), None, None, Some("nope")), bp),
            CardVisual::None
        ));
        assert!(matches!(
            resolve_card_visual(&cfg(Some("garbage"), Some("c.jpg"), None, None), bp),
            CardVisual::Cover { .. }
        ));
    }

    #[test]
    fn card_sources_catalog() {
        assert!(
            CARD_SOURCES.contains(&"auto")
                && CARD_SOURCES.contains(&"og")
                && CARD_SOURCES.contains(&"video")
                && CARD_SOURCES.contains(&"animation")
        );
    }

    #[test]
    fn animation_source_resolves_known_id() {
        // A known animation id resolves to Animation; an unknown id falls back to
        // None (the theme-nameplate floor), not the og:card.
        let id = CARD_ANIMATIONS[0];
        let c = cfg(Some("animation"), None, None, Some(id));
        assert!(
            matches!(resolve_card_visual(&c, "/blogs/s"), CardVisual::Animation { ref anim } if anim == id)
        );
        assert!(matches!(
            resolve_card_visual(
                &cfg(Some("animation"), None, None, Some("nope")),
                "/blogs/s"
            ),
            CardVisual::None
        ));
    }

    #[test]
    fn card_styles_catalog() {
        for s in [
            "standard",
            "editorial",
            "gallery",
            "chapter",
            "minimal",
            "goo",
        ] {
            assert!(CARD_STYLES.contains(&s), "{s} missing from CARD_STYLES");
        }
    }

    #[test]
    fn hero_section_type_is_known_and_demands_limit_or_default() {
        let mut props = std::collections::HashMap::new();
        props.insert(
            "hero_style".to_string(),
            toml::Value::String("focus".into()),
        );
        let sec = Section {
            section_type: "hero".to_string(),
            props,
        };
        assert!(SECTION_TYPES.contains(&"hero"));
        assert_eq!(section_post_demand(&sec), Some(5)); // default when no limit

        let mut props2 = std::collections::HashMap::new();
        props2.insert("limit".to_string(), toml::Value::Integer(3));
        let sec2 = Section {
            section_type: "hero".to_string(),
            props: props2,
        };
        assert_eq!(section_post_demand(&sec2), Some(3));
    }

    #[test]
    fn validate_sections_rejects_bad_hero_enums() {
        let mut props = std::collections::HashMap::new();
        props.insert(
            "hero_style".to_string(),
            toml::Value::String("focus".into()),
        );
        props.insert(
            "mascot_size".to_string(),
            toml::Value::String("huge".into()),
        );
        let bad = vec![Section {
            section_type: "hero".to_string(),
            props,
        }];
        assert!(validate_sections(&bad).is_err());

        let mut ok = std::collections::HashMap::new();
        ok.insert(
            "hero_style".to_string(),
            toml::Value::String("focus".into()),
        );
        ok.insert("mascot_size".to_string(), toml::Value::String("xl".into()));
        ok.insert("source".to_string(), toml::Value::String("recent".into()));
        ok.insert(
            "sidebar_bg".to_string(),
            toml::Value::String("solid".into()),
        );
        let good = vec![Section {
            section_type: "hero".to_string(),
            props: ok,
        }];
        assert!(validate_sections(&good).is_ok());
    }

    #[test]
    fn validate_sections_accepts_spaces_source() {
        let mut props = std::collections::HashMap::new();
        props.insert(
            "source".to_string(),
            toml::Value::String("spaces".to_string()),
        );
        let sections = vec![Section {
            section_type: "hero".to_string(),
            props,
        }];
        assert!(validate_sections(&sections).is_ok());
    }
}
