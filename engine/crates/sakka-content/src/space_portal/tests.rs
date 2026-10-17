use super::*;
use crate::content::space::SpaceConfig;
use serde_json::{Value, json};

fn config(value: Value) -> SpaceConfig {
    let mut value = value;
    value["name"] = "News".into();
    serde_json::from_value(value).unwrap()
}

fn convert(value: Value) -> Value {
    let document = legacy_portal_document(&config(value)).unwrap();
    document.validate("news").unwrap();
    serde_json::to_value(document).unwrap()
}

#[test]
fn legacy_presets_keep_catalog_styles_counts_and_remaining_pool() {
    for (preset, styles, counts) in [
        ("cards", vec!["grid"], vec![Value::Null]),
        (
            "magazine",
            vec!["hero", "grid"],
            vec![json!(4), Value::Null],
        ),
        ("masonry", vec!["masonry"], vec![Value::Null]),
        ("list", vec!["list"], vec![Value::Null]),
        (
            "broadsheet",
            vec!["lead", "columns"],
            vec![json!(5), Value::Null],
        ),
    ] {
        let doc = convert(json!({"layout":preset}));
        let sections = doc["sections"].as_array().unwrap();
        let posts: Vec<_> = sections.iter().filter(|s| s["type"] == "posts").collect();
        assert_eq!(
            posts
                .iter()
                .map(|s| s["presentation"]["style"].as_str().unwrap())
                .collect::<Vec<_>>(),
            styles,
            "{preset}"
        );
        assert_eq!(
            posts.iter().map(|s| s["count"].clone()).collect::<Vec<_>>(),
            counts,
            "{preset}"
        );
        assert!(posts.iter().all(|s| s["allocation"] == "remaining"));
        if preset == "broadsheet" {
            assert_eq!(sections[0]["type"], "masthead");
        }
    }
}

#[test]
fn explicit_legacy_variants_preserve_allocation_and_custom_styles() {
    for (kind, style, count) in [
        ("post_grid", "grid", Value::Null),
        ("post_masonry", "masonry", Value::Null),
        ("post_list", "list", Value::Null),
        ("post_columns", "columns", Value::Null),
        ("post_editorial", "editorial", Value::Null),
        ("post_hero", "hero", json!(4)),
        ("post_lead", "lead", json!(5)),
    ] {
        let doc = convert(json!({"sections":[{"type":kind}]}));
        assert_eq!(
            doc["sections"][0]["presentation"],
            json!({"kind":"section","style":style})
        );
        assert_eq!(doc["sections"][0]["count"], count);
    }
    let doc = convert(
        json!({"sections":[{"type":"posts","section_style":"custom-grid","limit":100,"style":"compact"}]}),
    );
    assert_eq!(doc["sections"][0]["presentation"]["style"], "custom-grid");
    assert_eq!(doc["sections"][0]["style"], "compact");
    assert_eq!(doc["sections"][0]["count"], 100);
}

#[test]
fn legacy_featured_posts_retain_selection_mascot_and_band() {
    let doc = convert(
        json!({"sections":[{"type":"hero","source":"picked","slugs":["news/general/one"],"limit":1,"hero_style":"focus","decorator":"rune","hero_image":"mascot.png","mascot_flip":true,"mascot_anchor":"bottom-left","full_bleed":true,"background_color":"#112233","background_image":"background.webp"}]}),
    );
    let feature = &doc["sections"][0];
    assert_eq!(feature["type"], "featured_posts");
    assert_eq!(feature["source"], "picked");
    assert_eq!(feature["slugs"], json!(["news/general/one"]));
    assert_eq!(feature["hero_style"], "focus");
    assert_eq!(feature["mascot_flip"], true);
    assert_eq!(feature["band"]["background_image"], "background.webp");
    assert_eq!(feature["band"]["full_bleed"], true);
}

#[test]
fn nested_legacy_props_flatten_only_without_conflicts_or_lost_data() {
    let doc =
        convert(json!({"sections":[{"type":"posts","props":{"limit":30,"section_style":"grid"}}]}));
    assert_eq!(doc["sections"][0]["count"], 30);
    for section in [
        json!({"type":"posts","limit":20,"props":{"limit":30}}),
        json!({"type":"posts","custom_html":"<p>Keep me</p>"}),
        json!({"type":"hero","props":{"unknown":"Keep me"}}),
        json!({"type":"unsupported"}),
    ] {
        let err = legacy_portal_document(&config(json!({"sections":[section]}))).unwrap_err();
        assert!(err.to_string().contains("Section 1"), "{err}");
    }
}
