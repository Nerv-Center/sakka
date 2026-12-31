//! Inline styles in a post body: which properties stay, and that no kept
//! property lets a post draw over the page around it.

use super::sanitize_html;
use crate::compiler::typst_compiler::compile_typst;

/// Every declaration that must stay as written, with the element it is on.
const KEPT: &[(&str, &str)] = &[
    ("p", "color:red"),
    ("span", "color: oklch(60% 0.1 30)"),
    ("td", "background-color:#fafafa"),
    ("label", "background:linear-gradient(45deg, #111, #333)"),
    ("p", "text-align:center"),
    ("div", "margin:0 auto"),
    ("div", "margin-left:2em"),
    ("td", "padding:0.5rem 1rem"),
    ("li", "padding-left: 1em"),
    // Written by Typst.
    ("span", "text-decoration: underline"),
    ("span", "font-variant-caps: small-caps"),
    ("ul", "list-style-type: square"),
    ("span", "white-space: pre-wrap"),
    ("span", "display: inline-block"),
    // Written by the media and video helpers.
    (
        "img",
        "width:100%; height:auto; border-radius:8px; object-fit:cover; \
         object-position:var(--focal, 50% 50%)",
    ),
    (
        "img",
        "width:320px; height:auto; border-radius:8px; image-rendering:pixelated; \
         display:block; margin-left:auto; margin-right:auto",
    ),
    ("video", "width:100%; height:auto; border-radius:8px"),
    ("iframe", "border:none; border-radius:8px; max-width:100%"),
];

/// Every declaration that must go, with the element it is on.
const REMOVED: &[(&str, &str)] = &[
    ("div", "position:fixed"),
    ("div", "POSITION: absolute"),
    ("div", r"p\6fsition:fixed"),
    ("div", "inset:0"),
    ("div", "top:0"),
    ("div", "z-index:9999"),
    ("div", "transform:translateY(-100vh)"),
    ("div", "translate:0 -100vh"),
    ("div", "float:left"),
    ("div", "width:200vw"),
    ("div", "height:100vh"),
    ("div", "max-width:none"),
    ("div", "font-size:40em"),
    ("div", "opacity:0"),
    ("div", "--focal:0 0"),
    ("div", "margin-top:-100vh"),
    ("div", "margin:0 0 -5em"),
    ("div", "margin-left:-10%"),
    ("div", "margin-left:calc(0px - 50vw)"),
    ("div", "margin-left:var(--gap)"),
    ("span", "text-decoration:overline 50vh"),
    ("ul", "list-style-type:'text'"),
    ("p", "color:red{}"),
    ("img", "position:fixed"),
    ("img", "margin-top:-100vh"),
    ("img", "max-width:none"),
    ("iframe", "border:200px solid red"),
];

fn element(name: &str, style: &str) -> String {
    match name {
        "img" => format!(r#"<img style="{style}">"#),
        "li" => format!(r#"<ul><li style="{style}">Text</li></ul>"#),
        "td" => {
            format!(r#"<table><tbody><tr><td style="{style}">Text</td></tr></tbody></table>"#)
        }
        "iframe" | "video" => format!(r#"<{name} style="{style}"></{name}>"#),
        _ => format!(r#"<{name} style="{style}">Text</{name}>"#),
    }
}

#[test]
fn colour_alignment_spacing_and_helper_styles_stay_as_written() {
    for (name, style) in KEPT {
        let html = element(name, style);
        assert_eq!(sanitize_html(&html), html, "{name} {style}");
    }
}

#[test]
fn properties_that_move_content_over_the_page_are_removed() {
    let mut kept = Vec::new();
    for (name, style) in REMOVED {
        let clean = sanitize_html(&element(name, style));
        if clean.contains("style") {
            kept.push(format!("{style}: {clean}"));
        }
    }
    assert!(kept.is_empty(), "{kept:#?}");
}

#[test]
fn a_removed_property_leaves_the_ones_beside_it() {
    assert_eq!(
        sanitize_html(
            r#"<p style="color:red; position:fixed; background:url(a;b); broken; text-align:center">Text</p>"#
        ),
        r#"<p style="color:red; background:url(a;b); text-align:center">Text</p>"#
    );
}

#[test]
fn a_value_nested_deeper_than_the_limit_is_removed() {
    let nested = |depth: usize| {
        let value = format!("{}red{}", "f(".repeat(depth), ")".repeat(depth));
        sanitize_html(&element("p", &format!("color:{value}")))
    };
    assert!(nested(8).contains("color:"), "{}", nested(8));
    assert!(!nested(9).contains("style"), "{}", nested(9));
}

#[test]
fn styles_typst_writes_for_text_stay() {
    for (source, property) in [
        ("#underline[Text]", "text-decoration"),
        ("#raw(\"fn main() {}\", lang: \"rust\")", "color"),
        ("#smallcaps[Text]", "font-variant-caps"),
    ] {
        let html = compile_typst(source, &[], "", "/media").expect("the source compiles");
        assert!(
            html.contains(&format!("{property}:")),
            "{source} lost {property}: {html}"
        );
    }
}
