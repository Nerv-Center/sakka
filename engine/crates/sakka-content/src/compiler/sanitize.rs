//! HTML sanitization for Typst compiler output.
//!
//! Defence-in-depth layer: strips dangerous elements (`<script>`, event
//! handlers, `javascript:` URLs) and inline styles that could place content
//! over the page from compiled HTML while preserving everything produced by
//! Typst's HTML backend and Sakka's built-in helpers.

mod inline_style;

use std::borrow::Cow;
use std::collections::HashSet;

use ammonia::Builder;

/// Build a `HashSet<&str>` from a slice of string literals.
fn set(items: &[&'static str]) -> HashSet<&'static str> {
    items.iter().copied().collect()
}

/// Sanitize HTML output from the Typst compiler.
///
/// Strips dangerous elements and attributes while preserving all HTML
/// structures produced by Typst and Sakka helpers.
pub fn sanitize_html(html: &str) -> String {
    // ── Tags (extend ammonia defaults) ───────────────────────────────
    // Ammonia defaults already include: a, b, blockquote, br, code, dd,
    // del, details, div, dl, dt, em, figcaption, figure, h1-h6, hr, i,
    // img, ins, kbd, li, ol, p, pre, s, small, span, strong, sub,
    // summary, sup, table, tbody, td, tfoot, th, thead, tr, u, ul, etc.
    let extra_tags = set(&[
        "iframe",   // youtube embeds
        "input",    // spoiler checkbox
        "label",    // spoiler toggle
        "button",   // carousel/compare nav
        "video",    // media helper
        "svg",      // compare slider icon
        "polygon",  // SVG child
        "polyline", // SVG child
        "tfoot",    // sort-table footer (not in ammonia 4 defaults)
    ]);

    // ── Generic attributes (on any tag) ──────────────────────────────
    // `style` is allowed because both Typst's HTML backend and Sakka
    // helpers use inline styles for sizing/alignment/fit. `inline_style`
    // keeps the properties a post may set.
    let generic_attrs = set(&[
        "class",
        "id",
        "style",
        "role",
        "tabindex",
        "aria-label",
        "aria-valuenow",
        "aria-valuemin",
        "aria-valuemax",
        // Sakka widget data attributes
        "data-labels",
        "data-autoplay",
        "data-interval",
        "data-loop",
        "data-position",
    ]);

    // ── Per-tag attributes ───────────────────────────────────────────
    let a_attrs = set(&["href"]);
    let img_attrs = set(&["src", "alt", "loading", "width", "height"]);
    let video_attrs = set(&[
        "src",
        "controls",
        "preload",
        "muted",
        "playsinline",
        "loop",
        "width",
        "height",
    ]);
    let iframe_attrs = set(&["src", "width", "height", "allowfullscreen", "loading"]);
    let input_attrs = set(&["type"]);
    let label_attrs = set(&["for"]);
    let button_attrs = set(&["type"]);
    let details_attrs = set(&["open"]);
    let td_attrs = set(&["colspan", "rowspan"]);
    let th_attrs = set(&["colspan", "rowspan", "scope"]);
    let svg_attrs = set(&[
        "viewBox",
        "fill",
        "stroke",
        "stroke-width",
        "stroke-linecap",
        "width",
        "height",
    ]);
    let points_attrs = set(&["points"]);

    // ── URL schemes ──────────────────────────────────────────────────
    // Defaults plus __wikilink for placeholder hrefs resolved by the
    // builder after compilation.
    let schemes = set(&["http", "https", "mailto", "__wikilink"]);

    let mut b = Builder::new();
    b.add_tags(&extra_tags);
    b.add_generic_attributes(&generic_attrs);
    b.add_tag_attributes("a", &a_attrs);
    b.add_tag_attributes("img", &img_attrs);
    b.add_tag_attributes("video", &video_attrs);
    b.add_tag_attributes("iframe", &iframe_attrs);
    b.add_tag_attributes("input", &input_attrs);
    b.add_tag_attributes("label", &label_attrs);
    b.add_tag_attributes("button", &button_attrs);
    b.add_tag_attributes("details", &details_attrs);
    b.add_tag_attributes("td", &td_attrs);
    b.add_tag_attributes("th", &th_attrs);
    b.add_tag_attributes("svg", &svg_attrs);
    b.add_tag_attributes("polygon", &points_attrs);
    b.add_tag_attributes("polyline", &points_attrs);
    b.url_schemes(schemes);
    b.link_rel(Some("noopener"));
    b.attribute_filter(|element, attribute, value| {
        if attribute != "style" {
            return Some(Cow::Borrowed(value));
        }
        let kept = inline_style::filter(element, value);
        (!kept.is_empty()).then_some(Cow::Owned(kept))
    });

    b.clean(html).to_string()
}

#[cfg(test)]
mod inline_style_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dependency_css_url_policy_is_case_insensitive() {
        // Characterize the dependency's optional CSS filter so a downgrade
        // cannot bypass its URL policy through a mixed-case function name.
        let mut builder = Builder::new();
        builder.add_generic_attributes(&["style"]);
        builder.filter_style_properties(set(&["background-image"]));
        builder.url_schemes(set(&["https"]));
        builder.url_relative(ammonia::UrlRelative::Deny);

        for function in ["url", "Url", "uRl", "urL", "URl", "UrL", "uRL", "URL"] {
            for url in ["http://example.test/pixel", "/pixel"] {
                let html = format!(r#"<p style='background-image:{function}("{url}")'>Image</p>"#);
                assert_eq!(
                    builder.clean(&html).to_string(),
                    r#"<p style="">Image</p>"#,
                    "{function} must reject {url}"
                );
            }
            let html = format!(
                r#"<p style='background-image:{function}("https://example.test/image")'>Image</p>"#
            );
            assert_eq!(
                builder.clean(&html).to_string(),
                r#"<p style="background-image:url(&quot;https://example.test/image&quot;)">Image</p>"#,
                "{function} must preserve allowed URLs"
            );
        }
    }

    #[test]
    fn dependency_css_url_quotes_stay_inside_the_url() {
        // Exercise Ammonia's optional CSS filter even though Sakka preserves
        // inline styles. A dependency downgrade must not reintroduce injection.
        let mut builder = Builder::new();
        builder.add_generic_attributes(&["style"]);
        builder.filter_style_properties(set(&["background-image"]));
        builder.add_url_schemes(&["cid"]);
        let html = r#"<p style='background-image:url("cid:\"")'>Image</p>"#;
        assert_eq!(
            builder.clean(html).to_string(),
            r#"<p style="background-image:url(&quot;cid:\&quot;&quot;)">Image</p>"#
        );
    }

    #[test]
    fn dependency_svg_animation_variants_cannot_set_javascript_links() {
        for element in ["animateMotion", "animateTransform", "animateColor"] {
            let mut builder = Builder::new();
            builder.add_tags(&["svg", "animateMotion", "animateTransform", "animateColor"]);
            builder.add_tag_attributes(element, &["attributeName", "to", "from", "values"]);
            for attribute in ["to", "from", "values"] {
                let html = format!(
                    "<svg><a href=\"https://example.test/\"><{element} attributeName=\"href\" \
                     {attribute}=\"javascript:alert(1)\"></{element}>Link</a></svg>"
                );
                let clean = builder.clean(&html).to_string();
                assert!(
                    !clean.contains("javascript:"),
                    "{element} {attribute}: {clean}"
                );
                assert!(clean.contains("https://example.test/"));
            }
        }
    }

    #[test]
    fn svg_animation_variants_remain_outside_the_site_allowlist() {
        for element in [
            "animate",
            "set",
            "animateMotion",
            "animateTransform",
            "animateColor",
        ] {
            let html = format!(
                "<svg><{element} attributeName=\"href\" to=\"javascript:alert(1)\">\
                 </{element}><polyline points=\"0,0 1,1\"></polyline></svg>"
            );
            let clean = sanitize_html(&html);
            assert!(!clean.contains(&format!("<{element}")));
            assert!(!clean.contains("javascript:"));
            assert!(clean.contains("<polyline"));
        }
    }

    // Ammonia before 4.1.9 kept an element from the other foreign namespace
    // directly under a kept MathML text integration point or SVG
    // foreignObject once its <svg> or <math> parent was removed
    // (RUSTSEC-2026-0533). Parsing the output again puts that element in a
    // different namespace from the one the sanitizer checked.

    #[test]
    fn dependency_mathml_text_integration_points_reject_svg_children() {
        for point in ["mi", "mo", "mn", "ms", "mtext"] {
            let tags = ["math", point, "iframe"];
            let mut builder = Builder::new();
            builder.add_tags(&tags);
            let html = format!("<math><{point}><svg><iframe>text</iframe></svg></{point}></math>");
            assert_eq!(
                builder.clean(&html).to_string(),
                format!("<math><{point}></{point}></math>"),
                "{point}"
            );
        }
    }

    #[test]
    fn dependency_foreign_object_rejects_mathml_children() {
        let mut builder = Builder::new();
        builder.add_tags(&["svg", "foreignObject", "iframe"]);
        let html = "<svg><foreignObject><math><iframe>text</iframe></math></foreignObject></svg>";
        assert_eq!(
            builder.clean(html).to_string(),
            "<svg><foreignObject></foreignObject></svg>"
        );
    }

    #[test]
    fn math_and_foreign_object_remain_outside_the_site_allowlist() {
        // The site keeps <svg> and <iframe> but no MathML element and no
        // foreignObject, so no kept element can be the integration point
        // that RUSTSEC-2026-0533 needs. Content nested in the removed
        // elements is dropped with them.
        for point in ["mi", "mo", "mn", "ms", "mtext"] {
            let html = format!("<math><{point}><svg><iframe>text</iframe></svg></{point}></math>");
            assert_eq!(sanitize_html(&html), "", "{point}");
        }
        for nested in [
            "<math><iframe>text</iframe></math>",
            "<math><mi><iframe>text</iframe></mi></math>",
            "<iframe>text</iframe>",
        ] {
            let html = format!("<svg><foreignObject>{nested}</foreignObject></svg>");
            assert_eq!(sanitize_html(&html), "<svg></svg>", "{nested}");
        }
    }

    // ── Dangerous content stripped ───────────────────────────────────

    #[test]
    fn strips_script_tags() {
        let html = r#"<p>Hello</p><script>alert('xss')</script><p>World</p>"#;
        let clean = sanitize_html(html);
        assert!(!clean.contains("<script"), "script tag should be stripped");
        assert!(
            !clean.contains("alert"),
            "script content should be stripped"
        );
        assert!(clean.contains("Hello"));
        assert!(clean.contains("World"));
    }

    #[test]
    fn strips_event_handlers() {
        let html = r#"<img src="https://example.com/photo.jpg" onerror="alert('xss')">"#;
        let clean = sanitize_html(html);
        assert!(
            !clean.contains("onerror"),
            "event handler should be stripped"
        );
        assert!(
            clean.contains("example.com/photo.jpg"),
            "src should survive"
        );
    }

    #[test]
    fn strips_javascript_urls() {
        let html = r#"<a href="javascript:alert('xss')">click</a>"#;
        let clean = sanitize_html(html);
        assert!(
            !clean.contains("javascript:"),
            "javascript: URL should be stripped"
        );
        assert!(clean.contains("click"), "link text should survive");
    }

    #[test]
    fn strips_style_element() {
        let html = r#"<p>Text</p><style>body{display:none}</style>"#;
        let clean = sanitize_html(html);
        assert!(
            !clean.contains("<style"),
            "style element should be stripped"
        );
        assert!(clean.contains("Text"));
    }

    #[test]
    fn strips_object_and_embed() {
        let html = r#"<object data="evil.swf"></object><embed src="evil.swf">"#;
        let clean = sanitize_html(html);
        assert!(!clean.contains("<object"), "object should be stripped");
        assert!(!clean.contains("<embed"), "embed should be stripped");
    }

    /// Later build steps find headings and videos by searching the sanitized
    /// text for tags, so an attribute value may not hold one.
    #[test]
    fn attribute_values_hold_no_angle_brackets() {
        let html = r#"<img alt="<h2><b></h2><video></video>" src="/media/a.png">"#;
        let clean = sanitize_html(html);
        assert!(clean.contains("alt=\""), "{clean}");
        assert_eq!(clean.matches('<').count(), 1, "{clean}");
        assert_eq!(clean.matches('>').count(), 1, "{clean}");
    }

    #[test]
    fn strips_form() {
        let html = r#"<form action="https://evil.com"><p>trap</p></form>"#;
        let clean = sanitize_html(html);
        assert!(!clean.contains("<form"), "form should be stripped");
        assert!(clean.contains("trap"), "inner content survives");
    }

    #[test]
    fn strips_meta_and_base() {
        let html =
            r#"<meta http-equiv="refresh" content="0;url=evil"><base href="https://evil.com">"#;
        let clean = sanitize_html(html);
        assert!(!clean.contains("<meta"), "meta should be stripped");
        assert!(!clean.contains("<base"), "base should be stripped");
    }

    // ── Sakka helper output preserved ───────────────────────────────

    #[test]
    fn preserves_standard_html() {
        let html = "<h1>Title</h1><p>Text with <strong>bold</strong> and <em>italic</em>.</p>";
        let clean = sanitize_html(html);
        assert!(clean.contains("<h1>Title</h1>"));
        assert!(clean.contains("<strong>bold</strong>"));
        assert!(clean.contains("<em>italic</em>"));
    }

    #[test]
    fn preserves_youtube_iframe() {
        let html = concat!(
            r#"<div class="video-embed">"#,
            r#"<iframe src="https://www.youtube.com/embed/abc123" "#,
            r#"width="560" height="315" allowfullscreen="" loading="lazy">"#,
            r#"</iframe></div>"#,
        );
        let clean = sanitize_html(html);
        assert!(
            clean.contains("youtube.com/embed/abc123"),
            "YouTube src preserved"
        );
        assert!(clean.contains("<iframe"), "iframe preserved");
        assert!(
            clean.contains("allowfullscreen"),
            "allowfullscreen preserved"
        );
    }

    #[test]
    fn preserves_media_img() {
        let html = concat!(
            r#"<img src="https://example.com/photo.jpg" alt="A photo" "#,
            r#"style="width:100%; height:auto; border-radius:8px" loading="lazy">"#,
        );
        let clean = sanitize_html(html);
        assert!(clean.contains("example.com/photo.jpg"), "img src preserved");
        assert!(clean.contains("A photo"), "alt preserved");
        assert!(clean.contains("loading="), "loading preserved");
        assert!(clean.contains("style="), "style attr preserved");
    }

    #[test]
    fn preserves_video() {
        let html = concat!(
            r#"<video src="https://example.com/clip.mp4" "#,
            r#"controls="" preload="metadata" style="width:100%"></video>"#,
        );
        let clean = sanitize_html(html);
        assert!(clean.contains("<video"), "video tag preserved");
        assert!(
            clean.contains("example.com/clip.mp4"),
            "video src preserved"
        );
        assert!(clean.contains("controls"), "controls preserved");
    }

    #[test]
    fn preserves_spoiler_checkbox() {
        let html = concat!(
            r#"<input type="checkbox" id="sp-1" class="sp-toggle">"#,
            r#"<label for="sp-1" class="sp-btn">"#,
            r#"<span class="sp-btn-label">Reveal</span></label>"#,
        );
        let clean = sanitize_html(html);
        assert!(clean.contains("<input"), "input preserved");
        assert!(clean.contains("checkbox"), "type=checkbox preserved");
        assert!(clean.contains("<label"), "label preserved");
        assert!(clean.contains("for="), "for attr preserved");
    }

    #[test]
    fn preserves_wikilink_placeholder() {
        let html = r#"<a href="__wikilink:goku" class="wikilink">Goku</a>"#;
        let clean = sanitize_html(html);
        assert!(
            clean.contains("__wikilink:goku"),
            "wikilink placeholder preserved"
        );
        assert!(clean.contains("Goku"), "link text preserved");
    }

    #[test]
    fn preserves_data_attributes() {
        let html = r#"<div class="sakka-spoiler" data-labels="test">content</div>"#;
        let clean = sanitize_html(html);
        assert!(clean.contains("data-labels"), "data-labels preserved");
    }

    #[test]
    fn preserves_carousel() {
        let html = concat!(
            r#"<div class="sakka-carousel" id="cr-1" data-autoplay="false" "#,
            r#"data-interval="5000" data-loop="true">"#,
            r#"<div class="carousel-track"></div>"#,
            r#"<button class="carousel-prev" aria-label="Previous slide">x</button>"#,
            r#"</div>"#,
        );
        let clean = sanitize_html(html);
        assert!(clean.contains("sakka-carousel"), "carousel class preserved");
        assert!(clean.contains("<button"), "button preserved");
        assert!(clean.contains("aria-label"), "aria-label preserved");
        assert!(clean.contains("data-autoplay"), "data-autoplay preserved");
    }

    #[test]
    fn preserves_carousel_standard_classes() {
        let html = concat!(
            r#"<div class="sakka-carousel"><div class="carousel-track sakka-carousel-track">"#,
            r#"<div class="carousel-slide sakka-carousel-slide carousel-fit-cover">x</div></div>"#,
            r#"<button class="carousel-prev sakka-carousel-prev">p</button>"#,
            r#"<button class="carousel-next sakka-carousel-next">n</button>"#,
            r#"<div class="carousel-dots sakka-carousel-dots"></div></div>"#,
        );
        let clean = sanitize_html(html);
        for class in [
            "carousel-track sakka-carousel-track",
            "carousel-slide sakka-carousel-slide carousel-fit-cover",
            "carousel-prev sakka-carousel-prev",
            "carousel-next sakka-carousel-next",
            "carousel-dots sakka-carousel-dots",
        ] {
            assert!(
                clean.contains(&format!(r#"class="{class}""#)),
                "{class}: {clean}"
            );
        }
    }

    #[test]
    fn preserves_svg_compare() {
        let html = concat!(
            r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" "#,
            r#"stroke-width="2.5" stroke-linecap="round" width="20" height="20">"#,
            r#"<polyline points="9,6 3,12 9,18"></polyline></svg>"#,
        );
        let clean = sanitize_html(html);
        assert!(clean.contains("<svg"), "svg preserved");
        assert!(clean.contains("<polyline"), "polyline preserved");
        assert!(clean.contains("viewBox"), "viewBox preserved");
        assert!(clean.contains("points="), "points preserved");
    }

    #[test]
    fn preserves_accordion() {
        let html = r#"<details open=""><summary>Click me</summary>Content</details>"#;
        let clean = sanitize_html(html);
        assert!(clean.contains("<details"), "details preserved");
        assert!(clean.contains("open"), "open attr preserved");
        assert!(clean.contains("<summary"), "summary preserved");
    }

    #[test]
    fn preserves_sortable_table() {
        let html = concat!(
            r#"<table class="sortable"><thead><tr><th>Name</th></tr></thead>"#,
            r#"<tbody><tr><td>Value</td></tr></tbody></table>"#,
        );
        let clean = sanitize_html(html);
        assert!(clean.contains("<table"), "table preserved");
        assert!(clean.contains("<thead"), "thead preserved");
        assert!(clean.contains("<tbody"), "tbody preserved");
        assert!(clean.contains("sortable"), "class preserved");
    }

    // ── Edge cases ──────────────────────────────────────────────────

    #[test]
    fn html_elem_script_injection_blocked() {
        // Simulates an editor using html.elem("script", "...") in Typst
        let html = r#"<p>Normal</p><script>document.cookie</script><p>More</p>"#;
        let clean = sanitize_html(html);
        assert!(!clean.contains("script"), "injected script stripped");
        assert!(clean.contains("Normal"));
        assert!(clean.contains("More"));
    }

    #[test]
    fn empty_input() {
        assert_eq!(sanitize_html(""), "");
    }

    #[test]
    fn plain_text_passthrough() {
        let text = "Just plain text, no HTML.";
        assert_eq!(sanitize_html(text), text);
    }
}
