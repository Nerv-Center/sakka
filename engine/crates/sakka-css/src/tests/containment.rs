//! URL and conditional-nesting containment regressions.

use super::*;

#[test]
fn rejects_starting_style_sibling_escape() {
    let result = scan("@starting-style { & ~ .outside { color: red; } }", &ctx());
    assert!(
        result.rejected,
        "conditional rules must not escape their scope"
    );
}

#[test]
fn rejects_external_image_set_url_after_custom_property_substitution() {
    let css = r#"svg { --image: "https://example.invalid/beacon.png";
        background-image: image-set(var(--image) 1x); }"#;
    let result = scan(css, &ctx());
    assert!(
        result.rejected,
        "an external image URL must not pass through a string-valued custom property"
    );
}

#[test]
fn svg_rejects_external_image_set_url_after_custom_property_substitution() {
    let css = r#"svg { --image: "https://example.invalid/beacon.png";
        background-image: image-set(var(--image) 1x); }"#;
    assert!(
        !validate_svg_styles(css),
        "SVG style validation must enforce the same computed-image URL boundary"
    );
}

#[test]
fn rejects_fixed_position_after_custom_property_substitution() {
    let result = scan(
        ".x { --position: fixed; position: var(--position); }",
        &ctx(),
    );
    assert!(
        result.rejected,
        "position variables must not bypass overlay containment"
    );
}

#[test]
fn rejects_resource_strings_through_aliases_fallbacks_and_raw_rules() {
    for css in [
        r#".x { --a: "https://example.invalid/x"; --b: var(--a); background: image-set(var(--b) 1x); }"#,
        r#".x { --a: "local.png"; background: image-set(var(--a, "https://example.invalid/x") 1x); }"#,
        r#".x { background: image-set(var(--missing, "https://example.invalid/x") 1x); }"#,
        r#".x { --a: "\68ttps://example.invalid/x"; background: image-set(var(--a) 1x); }"#,
        r#"@future { background: image-set("https://example.invalid/x" 1x); }"#,
        r#".x { --a: var(--b); --b: var(--a); background: image-set(var(--a) 1x); }"#,
    ] {
        assert!(scan(css, &ctx()).rejected, "{css}");
        assert!(!validate_svg_styles(css), "{css}");
    }
}

#[test]
fn preserves_theme_variables_text_strings_and_literal_images() {
    let css = r#".x { --color: #123456; --title: "https://documentation.example";
        color: var(--color); content: var(--title); font-family: "Example Serif"; }"#;
    assert!(!scan(css, &ctx()).rejected);
    assert!(validate_svg_styles(css));
    let css = r#".x { background: image-set("textures/a.png" 1x type("image/png")); }"#;
    assert!(!scan(css, &ctx()).rejected);
    let svg = r##".x { background: image-set("#image" 1x type("image/png")); }"##;
    assert!(validate_svg_styles(svg));
}

#[test]
fn rejects_computed_resource_strings_even_with_apparently_safe_local_definitions() {
    for css in [
        r#".unmatched { --image: "local.png"; } .x { background:image-set(var(--image) 1x); }"#,
        r#".x { --image:"local.png"; background:image-set(var(--image, "fallback.png") 1x); }"#,
        r#".x { background:image-set(var(--inherited, "fallback.png") 1x); }"#,
        ".x { background:image-set(env(custom-image) 1x); }",
        ".x { background:image-set(--custom-image() 1x); }",
    ] {
        assert!(scan(css, &ctx()).rejected, "{css}");
    }
}

#[test]
fn rejects_dynamic_position_aliases_fallbacks_and_inherited_values() {
    for css in [
        ".x { --a: fixed; --b: var(--a); position: var(--b); }",
        ".x { position: var(--missing, fixed); }",
        ".x { position: var(--inherited); }",
        ".x { --a: sticky; position: var(--a); }",
    ] {
        let result = scan(css, &ctx());
        assert!(result.rejected, "{css}");
        assert!(reject_rules(&result).contains(&"fixed-position"), "{css}");
    }
    for position in ["static", "relative", "absolute"] {
        let css = format!(
            ".x {{ --position: fixed; --width: 20px; position: {position}; width: var(--width); }}"
        );
        assert!(!scan(&css, &ctx()).rejected, "{css}");
    }
}

#[test]
fn rejects_registered_resource_value_when_safe_declaration_does_not_match() {
    let css = r#"@property --image { syntax: "<string>"; inherits: false;
        initial-value: "https://example.invalid/registered.png"; }
        .never-matches { --image: "local.png"; }
        .target { background-image: image-set(var(--image) 1x); }"#;
    assert!(
        scan(css, &ctx()).rejected,
        "a local declaration does not prove the computed value"
    );
}

#[test]
fn svg_rejects_registered_resource_value_when_safe_declaration_does_not_match() {
    let css = r##"@property --image { syntax: "<string>"; inherits: false;
        initial-value: "https://example.invalid/registered.png"; }
        .never-matches { --image: "#safe"; }
        .target { background-image: image-set(var(--image) 1x); }"##;
    assert!(
        !validate_svg_styles(css),
        "registered initial values must not bypass URL checks"
    );
}
