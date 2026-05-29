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
    /// Cover display mode on space cards: "banner", "dominant", or "glass".
    /// Defaults to "dominant".
    #[serde(default)]
    pub cover_display: Option<String>,
    /// Cover image focal point from a linked remix (e.g. "30% 20%").
    /// Set by the builder from the remix's transforms. Not stored in TOML.
    #[serde(default, skip_serializing)]
    pub cover_focal: Option<String>,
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
    /// Curated identity archetype for this space (e.g. "terminal", "editorial",
    /// "codex"). Selects a bespoke card + page treatment. Unknown/unset values
    /// fall back to the generic card. See `content::archetype`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archetype: Option<String>,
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

pub const COVER_DISPLAY_MODES: &[&str] = &["none", "banner", "cutout", "dominant", "glass", "tint"];

pub fn resolve_cover_display(mode: Option<&str>, theme_default: Option<&str>) -> &'static str {
    // Space override takes priority
    if let Some(m) = mode {
        if COVER_DISPLAY_MODES.contains(&m) {
            return COVER_DISPLAY_MODES.iter().find(|&&v| v == m).unwrap();
        }
    }
    // Theme default
    if let Some(d) = theme_default {
        if COVER_DISPLAY_MODES.contains(&d) {
            return COVER_DISPLAY_MODES.iter().find(|&&v| v == d).unwrap();
        }
    }
    "dominant"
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
pub const SECTION_TYPES: &[&str] = &[
    "post_grid",
    "post_hero",
    "post_masonry",
    "post_list",
    "post_lead",
    "post_columns",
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
        // Grid, masonry, list, columns: consume a limit or all remaining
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

/// Expand a preset name into its section array.
pub fn expand_preset(name: &str) -> Vec<Section> {
    match name {
        "cards" => vec![section("post_grid", &[])],
        "magazine" => vec![
            section("post_hero", &[("sidebar_count", 3)]),
            section("post_grid", &[]),
        ],
        "masonry" => vec![section("post_masonry", &[("columns", 3)])],
        "list" => vec![section("post_list", &[])],
        "broadsheet" => vec![
            section("masthead", &[]),
            section("post_lead", &[("sidebar_count", 4)]),
            section("post_columns", &[("columns", 3)]),
        ],
        _ => vec![section("post_grid", &[])],
    }
}

/// Resolve sections from config: sections > layout preset > "cards".
pub fn resolve_sections(config: &SpaceConfig) -> Vec<Section> {
    if let Some(sections) = &config.sections
        && !sections.is_empty() {
            return sections.clone();
        }
    let preset = config.layout.as_deref().unwrap_or("cards");
    expand_preset(preset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_preset_cards() {
        let sections = expand_preset("cards");
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].section_type, "post_grid");
    }

    #[test]
    fn expand_preset_magazine() {
        let sections = expand_preset("magazine");
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].section_type, "post_hero");
        assert_eq!(sections[1].section_type, "post_grid");
        assert_eq!(
            sections[0].props["sidebar_count"].as_integer(),
            Some(3)
        );
    }

    #[test]
    fn expand_preset_broadsheet() {
        let sections = expand_preset("broadsheet");
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0].section_type, "masthead");
        assert_eq!(sections[1].section_type, "post_lead");
        assert_eq!(sections[2].section_type, "post_columns");
    }

    #[test]
    fn expand_unknown_falls_back_to_cards() {
        let sections = expand_preset("nonexistent");
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].section_type, "post_grid");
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
            cover_display: None,
            cover_focal: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            backend_name: None,
            archetype: None,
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
            cover_display: None,
            cover_focal: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            backend_name: None,
            archetype: None,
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
            cover_display: None,
            cover_focal: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            backend_name: None,
            archetype: None,
        };
        let resolved = resolve_sections(&config);
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].section_type, "post_grid");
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
            cover_display: None,
            cover_focal: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            backend_name: None,
            archetype: None,
        };
        let resolved = resolve_sections(&config);
        assert_eq!(resolved.len(), 2);
        assert_eq!(resolved[0].section_type, "post_hero");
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
            cover_display: None,
            cover_focal: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            backend_name: None,
            archetype: None,
        };
        let serialized = toml::to_string_pretty(&config).unwrap();
        assert!(!serialized.contains("default_visibility"));
    }

    #[test]
    fn parse_space_config_with_archetype() {
        let toml_src = r#"
name = "Kernel Notes"
space_type = "blog"
archetype = "terminal"
"#;
        let cfg: SpaceConfig = toml::from_str(toml_src).unwrap();
        assert_eq!(cfg.archetype.as_deref(), Some("terminal"));
    }

    #[test]
    fn parse_space_config_without_archetype_is_none() {
        let toml_src = r#"
name = "Plain Blog"
space_type = "blog"
"#;
        let cfg: SpaceConfig = toml::from_str(toml_src).unwrap();
        assert_eq!(cfg.archetype, None);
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
}
