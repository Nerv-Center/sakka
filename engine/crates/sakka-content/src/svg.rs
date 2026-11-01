//! Validates static SVG, limiting node count and element depth. Callers run this
//! in the confined worker, so a failure in a parser cannot reach the server.

/// The deepest of 7,746 real SVGs is 9. The limit makes the verdict the same on every host.
pub const MAX_ELEMENT_DEPTH: usize = 64;

const SVG_NAMESPACE: &str = "http://www.w3.org/2000/svg";
const XLINK_NAMESPACE: &str = "http://www.w3.org/1999/xlink";
const ANNOTATION_NAMESPACES: &[&str] = &[
    "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
    "http://purl.org/dc/elements/1.1/",
    "http://creativecommons.org/ns#",
    "http://www.inkscape.org/namespaces/inkscape",
    "http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd",
];

/// Whether `data` is a static SVG: well-formed UTF-8 XML whose elements,
/// attributes and styles are all in the supported static set.
pub fn is_static_svg(data: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(data) else {
        return false;
    };
    // Keep CDATA outside the supported static format, including text that an
    // HTML consumer could reparse differently from the standalone XML parser.
    if text.contains("<![CDATA[") {
        return false;
    }
    let Ok(document) = roxmltree::Document::parse_with_options(
        text,
        roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: 200_000,
            ..Default::default()
        },
    ) else {
        return false;
    };
    let root = document.root_element().tag_name();
    if root.name() != "svg" || !matches!(root.namespace(), None | Some(SVG_NAMESPACE)) {
        return false;
    }
    for node in document.descendants() {
        if node.is_pi() {
            return false;
        }
        if !node.is_element() {
            continue;
        }
        if node
            .ancestors()
            .filter(|ancestor| ancestor.is_element())
            .nth(MAX_ELEMENT_DEPTH)
            .is_some()
        {
            return false;
        }
        let tag = node.tag_name();
        let annotation = tag
            .namespace()
            .is_some_and(|namespace| ANNOTATION_NAMESPACES.contains(&namespace));
        if !annotation && !matches!(tag.namespace(), None | Some(SVG_NAMESPACE)) {
            return false;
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
            return false;
        }
        if !annotation && tag.name() == "style" {
            let css: String = node
                .children()
                .filter(|child| child.is_text())
                .filter_map(|child| child.text())
                .collect();
            if !sakka_css::validate_svg_styles(&css) {
                return false;
            }
        }
        for attribute in node.attributes() {
            let name = attribute.name();
            let value = attribute.value();
            if name.to_ascii_lowercase().starts_with("on")
                || matches!(name, "src" | "base" | "ping")
            {
                return false;
            }
            if let Some(namespace) = attribute.namespace()
                && namespace != XLINK_NAMESPACE
                && namespace != "http://www.w3.org/XML/1998/namespace"
            {
                // Editor-specific metadata attributes do not change rendering.
                continue;
            }
            if name == "href" && !sakka_css::is_static_svg_reference(value) {
                return false;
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
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests;
