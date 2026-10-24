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
    assert_eq!(md, to_markdown(standard()), "STANDARD.md is out of date; {hint}");
    let json = std::fs::read_to_string(json_path())
        .unwrap_or_else(|e| panic!("css-standard.json is missing ({e}); {hint}"));
    assert_eq!(json, json_text(), "css-standard.json is out of date; {hint}");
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
                got.insert(p["class"].as_str().unwrap().to_string());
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
    assert!(md.to_lowercase().contains("deprecated"));
}

#[test]
fn markdown_lists_the_stylesheet_order() {
    let md = to_markdown(standard());
    let positions: Vec<usize> = ["`theme`", "`sakka-tokens`", "`sakka-settings`", "`sakka-reader`"]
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
