//! Parsed XML security and compatibility regressions for static SVG uploads.

use super::is_static_svg;

/// Runs `work` on a thread with a 1 MiB stack.
fn on_a_small_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(work)
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn rejects_event_attributes_with_xml_whitespace() {
    for whitespace in ["\n", "\t", "\r\n", "  "] {
        let svg = format!("<svg xmlns='http://www.w3.org/2000/svg' onload{whitespace}='void(0)'/>");
        assert!(!is_static_svg(svg.as_bytes()), "{svg}");
    }
}

#[test]
fn rejects_event_attributes_not_in_a_fixed_name_list() {
    let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><rect onpointerenter='void(0)'/></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn safe_raster_url_does_not_allow_a_second_active_data_url() {
    let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><image href='data:image/png;base64,AA=='/><a href='data:text/html,example'><text>Link</text></a></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn rejects_external_references_with_attribute_whitespace() {
    let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><use href = 'https://example.invalid/image.svg#x'/></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn accepts_static_gradients_paths_and_fragment_references() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20"><defs><linearGradient id="g"><stop offset="0" stop-color="#fff"/><stop offset="1" stop-color="#000"/></linearGradient><path id="shape" d="M0 0h10v10z"/></defs><use href="#shape" fill="url(#g)"/><text x="0" y="15">Hello &amp; welcome</text></svg>"##;
    assert!(is_static_svg(svg));
}

#[test]
fn rejects_hyperlink_auditing_urls() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg"><a href="#target" ping="https://example.invalid/audit"><text>Link</text></a><g id="target"/></svg>"##;
    assert!(
        !is_static_svg(svg),
        "a fragment link must not carry external hyperlink-auditing URLs"
    );
}

#[test]
fn accepts_ordinary_inkscape_annotation_metadata() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg"
        xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
        xmlns:cc="http://creativecommons.org/ns#"
        xmlns:dc="http://purl.org/dc/elements/1.1/"
        xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
        xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd"
        width="20" height="20" inkscape:version="1.4">
        <metadata><rdf:RDF><cc:Work rdf:about=""><dc:format>image/svg+xml</dc:format>
            <dc:type rdf:resource="http://purl.org/dc/dcmitype/StillImage"/>
            <dc:title>Static icon</dc:title></cc:Work></rdf:RDF></metadata>
        <sodipodi:namedview id="namedview1" pagecolor="#ffffff" inkscape:zoom="2"/>
        <rect x="1" y="1" width="18" height="18" fill="#306090"/>
        </svg>"##;
    assert!(
        is_static_svg(svg),
        "inert editor annotations must not reject otherwise static artwork"
    );
}

#[test]
fn metadata_does_not_hide_active_svg_descendants() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"><metadata><script>void(0)</script></metadata></svg>"#;
    assert!(!is_static_svg(svg));
}

#[test]
fn annotations_do_not_hide_active_svg_or_foreign_html() {
    for child in [
        "<script>void(0)</script>",
        "<rect onload='void(0)'/>",
        "<html xmlns='http://www.w3.org/1999/xhtml'/>",
    ] {
        let svg = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' xmlns:cc='http://creativecommons.org/ns#'><metadata><cc:Work>{child}</cc:Work></metadata></svg>"
        );
        assert!(!is_static_svg(svg.as_bytes()), "{svg}");
    }
}

#[test]
fn rejects_svg_local_name_in_an_annotation_namespace_at_root() {
    let svg = br#"<svg xmlns="http://creativecommons.org/ns#"><Work/></svg>"#;
    assert!(!is_static_svg(svg));
}

/// The style text the CSS check reads has its XML entities decoded, so `&lt;!--`
/// reaches it as `<!--`, one token to the parser.
#[test]
fn a_style_deep_only_in_the_parsers_tokens_is_refused_on_a_small_stack() {
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg'><style>a{{--x:&lt;!--url(/*)}}{}</style></svg>",
        "@media screen{".repeat(5000)
    );
    assert!(!on_a_small_thread(move || is_static_svg(svg.as_bytes())));
}

#[test]
fn svg_clean_accepted() {
    let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><rect fill='red'/></svg>";
    assert!(is_static_svg(svg));
}

#[test]
fn svg_script_rejected() {
    let svg = b"<svg><script>alert('xss')</script></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn svg_onload_rejected() {
    let svg = b"<svg onload=\"alert('xss')\"></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn svg_onerror_rejected() {
    let svg = b"<svg><image onerror=\"alert(1)\"/></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn svg_foreignobject_rejected() {
    let svg = b"<svg><foreignObject><body>html here</body></foreignObject></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn svg_javascript_url_rejected() {
    let svg = b"<svg><a href=\"javascript:alert(1)\"><rect/></a></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn svg_external_use_rejected() {
    let svg = b"<svg><use href=\"https://evil.com/payload.svg#icon\"/></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn svg_invalid_utf8_rejected() {
    let svg = b"\xff\xfe<svg></svg>";
    assert!(!is_static_svg(svg));
}

// --- SVG XSS bypass vectors ---

#[test]
fn svg_entity_encoded_script_rejected() {
    // &#x69; decodes to 'i', forming "script" — bypasses plain <script check
    let svg = b"<svg><scr&#x69;pt>alert(1)</scr&#x69;pt></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn svg_decimal_entity_rejected() {
    // &#105; is decimal for 'i'
    let svg = b"<svg><scr&#105;pt>alert(1)</scr&#105;pt></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn svg_cdata_section_rejected() {
    let svg = b"<svg><![CDATA[<script>alert(1)</script>]]></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn svg_animate_element_rejected() {
    let svg = b"<svg><animate attributeName=\"onmouseover\" to=\"alert(1)\"/></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn svg_set_element_rejected() {
    let svg = b"<svg><set attributeName=\"onclick\" to=\"alert(1)\"/></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn svg_embed_element_rejected() {
    let svg = b"<svg><embed src=\"evil.html\"/></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn svg_object_element_rejected() {
    let svg = b"<svg><object data=\"evil.html\"/></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn svg_iframe_element_rejected() {
    let svg = b"<svg><iframe src=\"evil.html\"/></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn svg_data_text_html_rejected() {
    let svg = b"<svg><a href=\"data:text/html,<script>alert(1)</script>\">click</a></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn svg_data_application_rejected() {
    let svg = b"<svg><a href=\"data:application/javascript,alert(1)\">click</a></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn svg_data_image_svg_rejected() {
    // Recursive SVG data URI can carry scripts
    let svg = b"<svg><image href=\"data:image/svg+xml,<svg onload='alert(1)'/>\"/></svg>";
    assert!(!is_static_svg(svg));
}

#[test]
fn svg_safe_data_image_png_accepted() {
    let svg = b"<svg><image href=\"data:image/png;base64,iVBOR\"/></svg>";
    assert!(is_static_svg(svg));
}

#[test]
fn svg_safe_data_image_jpeg_accepted() {
    let svg = b"<svg><image href=\"data:image/jpeg;base64,/9j/4A\"/></svg>";
    assert!(is_static_svg(svg));
}

mod proptests {
    use super::is_static_svg;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn is_static_svg_returns_on_any_input(s in "\\PC{0,500}") {
            let _ = is_static_svg(s.as_bytes());
        }

        #[test]
        fn is_static_svg_rejects_script_tag(
            prefix in "[a-zA-Z <]{0,30}",
            suffix in "[a-zA-Z >]{0,30}",
        ) {
            let svg = format!("{}<script>{}", prefix, suffix);
            prop_assert!(!is_static_svg(svg.as_bytes()),
                "SVG with <script> must be rejected");
        }

        #[test]
        fn is_static_svg_rejects_event_handlers(
            handler in "(onclick|onload|onerror|onmouseover|onfocus)",
            value in "[a-zA-Z()]{1,20}",
        ) {
            let svg = format!(r#"<svg {}="{}">{}</svg>"#, handler, value, "");
            prop_assert!(!is_static_svg(svg.as_bytes()),
                "SVG with {} must be rejected", handler);
        }
    }
}

/// An `svg` root with `<g>` elements nested so that `elements` elements are
/// open at the deepest point, with `between` written between each pair.
fn nested_elements(elements: usize, between: &str) -> String {
    let groups = elements - 1;
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg'>{between}{}{}{between}</svg>",
        format!("<g>{between}").repeat(groups),
        format!("</g>{between}").repeat(groups),
    )
}

#[test]
fn elements_nested_to_the_limit_are_allowed() {
    let svg = nested_elements(super::MAX_ELEMENT_DEPTH, "");
    assert!(on_a_small_thread(move || is_static_svg(svg.as_bytes())));
}

#[test]
fn elements_nested_past_the_limit_are_refused() {
    let svg = nested_elements(super::MAX_ELEMENT_DEPTH + 1, "");
    assert!(!on_a_small_thread(move || is_static_svg(svg.as_bytes())));
}

#[test]
fn the_limit_counts_elements_not_text_or_comments() {
    let svg = nested_elements(super::MAX_ELEMENT_DEPTH, "text<!-- note -->");
    assert!(on_a_small_thread(move || is_static_svg(svg.as_bytes())));
}

#[test]
fn the_limit_counts_annotation_elements() {
    let nested = |annotations: usize| {
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg'              xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>{}{}</svg>",
            "<rdf:RDF>".repeat(annotations),
            "</rdf:RDF>".repeat(annotations),
        )
    };
    let allowed = nested(super::MAX_ELEMENT_DEPTH - 1);
    assert!(on_a_small_thread(move || is_static_svg(allowed.as_bytes())));
    let refused = nested(super::MAX_ELEMENT_DEPTH);
    assert!(!on_a_small_thread(move || is_static_svg(
        refused.as_bytes()
    )));
}
