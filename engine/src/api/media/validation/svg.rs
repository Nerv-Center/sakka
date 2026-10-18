//! Validate static SVG as bounded XML, including decoded attributes and CSS.

use crate::api::ApiError;

const SVG_NAMESPACE: &str = "http://www.w3.org/2000/svg";
const XLINK_NAMESPACE: &str = "http://www.w3.org/1999/xlink";
const ANNOTATION_NAMESPACES: &[&str] = &[
    "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
    "http://purl.org/dc/elements/1.1/",
    "http://creativecommons.org/ns#",
    "http://www.inkscape.org/namespaces/inkscape",
    "http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd",
];

pub(super) fn validate(data: &[u8], filename: &str) -> Result<(), ApiError> {
    let invalid = || {
        ApiError::bad_request(format!(
            "SVG file '{filename}' contains unsupported or active content"
        ))
    };
    let text = std::str::from_utf8(data).map_err(|_| invalid())?;
    // Keep CDATA outside the supported static format, including text that an
    // HTML consumer could reparse differently from the standalone XML parser.
    if text.contains("<![CDATA[") {
        return Err(invalid());
    }
    let document = roxmltree::Document::parse_with_options(
        text,
        roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: 200_000,
            ..Default::default()
        },
    )
    .map_err(|_| invalid())?;
    let root = document.root_element().tag_name();
    if root.name() != "svg" || !matches!(root.namespace(), None | Some(SVG_NAMESPACE)) {
        return Err(invalid());
    }
    for node in document.descendants() {
        if node.is_pi() {
            return Err(invalid());
        }
        if !node.is_element() {
            continue;
        }
        let tag = node.tag_name();
        let annotation = tag
            .namespace()
            .is_some_and(|namespace| ANNOTATION_NAMESPACES.contains(&namespace));
        if !annotation && !matches!(tag.namespace(), None | Some(SVG_NAMESPACE)) {
            return Err(invalid());
        }
        // Annotation vocabularies are inert XML, but every descendant still
        // passes through this loop, including SVG elements embedded in metadata.
        if !annotation
            && !matches!(
                tag.name(),
                "svg"
                    | "g"
                    | "defs"
                    | "symbol"
                    | "use"
                    | "title"
                    | "desc"
                    | "metadata"
                    | "path"
                    | "rect"
                    | "circle"
                    | "ellipse"
                    | "line"
                    | "polyline"
                    | "polygon"
                    | "text"
                    | "tspan"
                    | "textPath"
                    | "image"
                    | "a"
                    | "switch"
                    | "style"
                    | "linearGradient"
                    | "radialGradient"
                    | "stop"
                    | "pattern"
                    | "clipPath"
                    | "mask"
                    | "marker"
                    | "filter"
                    | "feBlend"
                    | "feColorMatrix"
                    | "feComponentTransfer"
                    | "feComposite"
                    | "feConvolveMatrix"
                    | "feDiffuseLighting"
                    | "feDisplacementMap"
                    | "feDistantLight"
                    | "feDropShadow"
                    | "feFlood"
                    | "feFuncA"
                    | "feFuncB"
                    | "feFuncG"
                    | "feFuncR"
                    | "feGaussianBlur"
                    | "feImage"
                    | "feMerge"
                    | "feMergeNode"
                    | "feMorphology"
                    | "feOffset"
                    | "fePointLight"
                    | "feSpecularLighting"
                    | "feSpotLight"
                    | "feTile"
                    | "feTurbulence"
            )
        {
            return Err(invalid());
        }
        if !annotation && tag.name() == "style" {
            let css: String = node
                .children()
                .filter(|child| child.is_text())
                .filter_map(|child| child.text())
                .collect();
            if !sakka_css::validate_svg_styles(&css) {
                return Err(invalid());
            }
        }
        for attribute in node.attributes() {
            let name = attribute.name();
            let value = attribute.value();
            if name.to_ascii_lowercase().starts_with("on")
                || matches!(name, "src" | "base" | "ping")
            {
                return Err(invalid());
            }
            if let Some(namespace) = attribute.namespace()
                && namespace != XLINK_NAMESPACE
                && namespace != "http://www.w3.org/XML/1998/namespace"
            {
                // Editor-specific metadata attributes do not change rendering.
                continue;
            }
            if name == "href" && !sakka_css::is_static_svg_reference(value) {
                return Err(invalid());
            }
            let css = match name {
                "style" => Some(format!("svg {{{value}}}")),
                "fill" | "stroke" | "filter" | "clip-path" | "mask" | "cursor" | "marker"
                | "marker-start" | "marker-mid" | "marker-end" => {
                    Some(format!("svg {{{name}:{value}}}"))
                }
                _ => None,
            };
            if let Some(css) = css
                && !sakka_css::validate_svg_styles(&css)
            {
                return Err(invalid());
            }
        }
    }
    Ok(())
}
