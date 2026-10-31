use super::*;
use crate::standard::standard;
use std::path::PathBuf;

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn markdown_path() -> PathBuf {
    crate_dir().join("STANDARD.md")
}

fn json_path() -> PathBuf {
    crate_dir().join("../../../web/e2e/data/css-standard.json")
}

fn json_text() -> String {
    let mut text = serde_json::to_string_pretty(&to_json(standard())).unwrap();
    text.push('\n');
    text
}

#[test]
fn standard_exports_are_current() {
    let hint = "run `cargo test -p sakka-css export_standard -- --ignored` to regenerate";
    let md = std::fs::read_to_string(markdown_path())
        .unwrap_or_else(|e| panic!("STANDARD.md is missing ({e}); {hint}"));
    assert_eq!(
        md,
        to_markdown(standard()),
        "STANDARD.md is out of date; {hint}"
    );
    let json = std::fs::read_to_string(json_path())
        .unwrap_or_else(|e| panic!("css-standard.json is missing ({e}); {hint}"));
    assert_eq!(
        json,
        json_text(),
        "css-standard.json is out of date; {hint}"
    );
}

#[test]
#[ignore = "writes STANDARD.md and web/e2e/data/css-standard.json"]
fn export_standard() {
    std::fs::write(markdown_path(), to_markdown(standard())).unwrap();
    let json = json_path();
    std::fs::create_dir_all(json.parent().unwrap()).unwrap();
    std::fs::write(json, json_text()).unwrap();
}

#[test]
fn json_has_the_documented_shape() {
    let v = to_json(standard());
    assert_eq!(v["version"], standard().version);
    let f = &v["foundations"][0];
    assert!(f["var"].is_string() && f["token"].is_string() && f["kind"].is_string());
    let o = v["objects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == "card")
        .unwrap();
    assert_eq!(o["class"], "sakka-card");
    assert!(o["parts"].is_array() && o["variants"].is_array() && o["states"].is_array());
    assert!(o["settings"].is_array());
    assert!(v["legacy"][0]["class"].is_string() && v["legacy"][0]["reason"].is_string());
}

#[test]
fn json_lists_every_standard_class() {
    let v = to_json(standard());
    let mut got = std::collections::BTreeSet::new();
    for o in v["objects"].as_array().unwrap() {
        got.insert(o["class"].as_str().unwrap().to_string());
        for key in ["parts", "variants"] {
            for p in o[key].as_array().unwrap() {
                // An element part has a selector and no class.
                if let Some(class) = p["class"].as_str() {
                    got.insert(class.to_string());
                }
            }
        }
    }
    assert_eq!(got, standard().classes());
}

#[test]
fn markdown_has_the_four_sections_in_order() {
    let md = to_markdown(standard());
    let at = |h: &str| md.find(h).unwrap_or_else(|| panic!("missing heading {h}"));
    assert!(at("## Foundations") < at("## Objects"));
    assert!(at("## Objects") < at("## Stylesheet order"));
    assert!(at("## Stylesheet order") < at("## Legacy names"));
    assert!(md.contains("sakka-card-glass-default"));
    assert!(md.contains("outside the objects above"));
}

#[test]
fn markdown_lists_the_stylesheet_order() {
    let md = to_markdown(standard());
    let positions: Vec<usize> = [
        "`theme`",
        "`sakka-tokens`",
        "`sakka-settings`",
        "`sakka-reader`",
    ]
    .iter()
    .map(|l| md.find(l).unwrap_or_else(|| panic!("missing layer {l}")))
    .collect();
    assert!(positions.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn markdown_places_the_base_theme_in_its_sublayer() {
    let md = to_markdown(standard());
    let order = &md[md.find("## Stylesheet order").unwrap()..md.find("## Legacy names").unwrap()];
    let base = order.find("`theme.base`").expect("theme.base named");
    assert!(order.find("`theme`").unwrap() < base && base < order.find("`sakka-tokens`").unwrap());
}

#[test]
fn markdown_has_no_middle_dots() {
    assert!(!to_markdown(standard()).contains('\u{b7}'));
}

fn small_standard() -> Standard {
    toml::from_str(
        r#"
version = 1

[[objects]]
name = "gadget"
description = "A test object."

[[objects.parts]]
name = "knob"
description = "A part."

[[objects.parts]]
name = "lever"
element = "blockquote"
description = "An element part."

[[objects.settings]]
name = "gap"
var = "--gadget-spacing"
kind = "length"
description = "A variable setting."

[[objects.settings]]
name = "layout"
attr = "data-layout"
kind = { keyword = { values = ["wide", "narrow"] } }
description = "An attribute setting."

[[objects]]
name = "bare"
description = "An object with nothing else."
"#,
    )
    .unwrap()
}

#[test]
fn json_describes_variable_and_attribute_settings() {
    let v = to_json(&small_standard());
    let gadget = &v["objects"][0];
    let gap = &gadget["settings"][0];
    assert_eq!(gap["name"], "gap");
    assert_eq!(gap["var"], "--gadget-spacing");
    assert!(gap.get("attr").is_none(), "{gap}");
    assert_eq!(gap["kind"], "length");
    let layout = &gadget["settings"][1];
    assert_eq!(layout["attr"], "data-layout");
    assert!(layout.get("var").is_none(), "{layout}");
    assert_eq!(layout["kind"], "keyword: wide, narrow");
    assert_eq!(layout["responsive"], false);
    assert_eq!(layout["stateful"], false);
}

#[test]
fn json_gives_a_class_part_its_class_and_an_element_part_its_selector() {
    let v = to_json(&small_standard());
    let parts = &v["objects"][0]["parts"];
    assert_eq!(parts[0]["class"], "sakka-gadget-knob");
    assert!(parts[0].get("selector").is_none(), "{parts}");
    assert_eq!(parts[1]["selector"], ".sakka-gadget blockquote");
    assert!(parts[1].get("class").is_none(), "{parts}");
}

#[test]
fn markdown_shows_the_selector_of_an_element_part() {
    let md = to_markdown(&small_standard());
    assert!(md.contains("- `sakka-gadget-knob`: A part."), "{md}");
    assert!(
        md.contains("- `.sakka-gadget blockquote`: An element part."),
        "{md}"
    );
    assert!(!md.contains("sakka-gadget-lever"), "{md}");
}

#[test]
fn markdown_names_the_variable_or_attribute_column() {
    let md = to_markdown(&small_standard());
    assert!(
        md.contains("| Setting | Variable or attribute | Kind | Responsive | Stateful |"),
        "{md}"
    );
    assert!(
        md.contains("`--gadget-spacing`") && md.contains("`data-layout`"),
        "{md}"
    );
}

#[test]
fn markdown_omits_empty_sections() {
    let md = to_markdown(&small_standard());
    let bare = &md[md.find("### bare").unwrap()..];
    for heading in [
        "#### Parts",
        "#### Variants",
        "#### Settings",
        "#### States",
    ] {
        assert!(
            !bare.contains(heading),
            "bare object lists {heading}: {bare}"
        );
    }
    assert!(!md.contains("None."), "{md}");
    let gadget = &md[md.find("### gadget").unwrap()..md.find("### bare").unwrap()];
    assert!(gadget.contains("#### Parts") && gadget.contains("#### Settings"));
    assert!(!gadget.contains("#### Variants") && !gadget.contains("#### States"));
}

#[test]
fn renamed_classes_appear_in_both_legacy_lists_with_a_generated_reason() {
    let reason = "Old name of sakka-hero, kept on the same element.";
    let v = to_json(standard());
    let entry = v["legacy"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["class"] == "hero-stage")
        .expect("hero-stage in the JSON legacy list");
    assert_eq!(entry["reason"], reason);
    assert!(to_markdown(standard()).contains(&format!("| `hero-stage` | {reason} |")));
}
