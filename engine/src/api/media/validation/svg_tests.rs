//! Parsed XML security and compatibility regressions for static SVG uploads.

use super::validate_svg_safe;

#[test]
fn rejects_event_attributes_with_xml_whitespace() {
    for whitespace in ["\n", "\t", "\r\n", "  "] {
        let svg = format!("<svg xmlns='http://www.w3.org/2000/svg' onload{whitespace}='void(0)'/>");
        assert!(
            validate_svg_safe(svg.as_bytes(), "test.svg").is_err(),
            "{svg}"
        );
    }
}

#[test]
fn rejects_event_attributes_not_in_a_fixed_name_list() {
    let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><rect onpointerenter='void(0)'/></svg>";
    assert!(validate_svg_safe(svg, "test.svg").is_err());
}

#[test]
fn safe_raster_url_does_not_allow_a_second_active_data_url() {
    let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><image href='data:image/png;base64,AA=='/><a href='data:text/html,example'><text>Link</text></a></svg>";
    assert!(validate_svg_safe(svg, "test.svg").is_err());
}

#[test]
fn rejects_external_references_with_attribute_whitespace() {
    let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><use href = 'https://example.invalid/image.svg#x'/></svg>";
    assert!(validate_svg_safe(svg, "test.svg").is_err());
}

#[test]
fn accepts_static_gradients_paths_and_fragment_references() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20"><defs><linearGradient id="g"><stop offset="0" stop-color="#fff"/><stop offset="1" stop-color="#000"/></linearGradient><path id="shape" d="M0 0h10v10z"/></defs><use href="#shape" fill="url(#g)"/><text x="0" y="15">Hello &amp; welcome</text></svg>"##;
    assert!(validate_svg_safe(svg, "test.svg").is_ok());
}

#[test]
fn rejects_hyperlink_auditing_urls() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg"><a href="#target" ping="https://example.invalid/audit"><text>Link</text></a><g id="target"/></svg>"##;
    assert!(
        validate_svg_safe(svg, "test.svg").is_err(),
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
        validate_svg_safe(svg, "inkscape.svg").is_ok(),
        "inert editor annotations must not reject otherwise static artwork"
    );
}

#[test]
fn metadata_does_not_hide_active_svg_descendants() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"><metadata><script>void(0)</script></metadata></svg>"#;
    assert!(validate_svg_safe(svg, "test.svg").is_err());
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
        assert!(
            validate_svg_safe(svg.as_bytes(), "test.svg").is_err(),
            "{svg}"
        );
    }
}

#[test]
fn rejects_svg_local_name_in_an_annotation_namespace_at_root() {
    let svg = br#"<svg xmlns="http://creativecommons.org/ns#"><Work/></svg>"#;
    assert!(validate_svg_safe(svg, "test.svg").is_err());
}

/// The style text the CSS check reads has its XML entities decoded, so `&lt;!--`
/// reaches it as `<!--`, one token to the parser.
#[test]
fn a_style_deep_only_in_the_parsers_tokens_is_refused_on_a_small_stack() {
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg'><style>a{{--x:&lt;!--url(/*)}}{}</style></svg>",
        "@media screen{".repeat(5000)
    );
    let refused = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(move || validate_svg_safe(svg.as_bytes(), "test.svg").is_err())
        .unwrap()
        .join()
        .unwrap();
    assert!(refused);
}
