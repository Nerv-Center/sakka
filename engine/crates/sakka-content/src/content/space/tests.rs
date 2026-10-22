//! Space metadata, section presets and validation regressions.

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
        visibility: SpaceVisibility::Public,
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
        visibility: SpaceVisibility::Public,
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
        visibility: SpaceVisibility::Public,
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
        visibility: SpaceVisibility::Public,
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
    assert_eq!(config.visibility, SpaceVisibility::Public);
    assert!(config.default_visibility.is_none());
}

#[test]
fn visibility_unlisted_round_trip() {
    let toml_str = r#"
name = "Hidden"
visibility = "unlisted"
"#;
    let config: SpaceConfig = toml::from_str(toml_str).unwrap();
    assert_eq!(config.visibility, SpaceVisibility::Unlisted);

    let serialized = toml::to_string_pretty(&config).unwrap();
    let reparsed: SpaceConfig = toml::from_str(&serialized).unwrap();
    assert_eq!(reparsed.visibility, SpaceVisibility::Unlisted);
}

#[test]
fn visibility_private_round_trip() {
    let toml_str = r#"
name = "Secret"
visibility = "private"
"#;
    let config: SpaceConfig = toml::from_str(toml_str).unwrap();
    assert_eq!(config.visibility, SpaceVisibility::Private);
}

#[test]
fn space_file_visibility_ignores_case_and_fails_closed() {
    let path = Path::new("content/s/_space.toml");
    for (written, expected) in [
        ("public", SpaceVisibility::Public),
        ("Unlisted", SpaceVisibility::Unlisted),
        ("", SpaceVisibility::Private),
        ("members", SpaceVisibility::Private),
    ] {
        let text = format!("name = \"S\"\nvisibility = \"{written}\"\n");
        let config = SpaceConfig::from_toml_file(&text, path).unwrap();
        assert_eq!(config.visibility, expected, "{written:?}");
    }
    let config = SpaceConfig::from_toml_file("name = \"S\"\n", path).unwrap();
    assert_eq!(config.visibility, SpaceVisibility::Public);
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
        visibility: SpaceVisibility::Public,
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
        visibility: SpaceVisibility::Public,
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
