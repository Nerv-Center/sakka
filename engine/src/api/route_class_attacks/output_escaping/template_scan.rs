//! Every Tera interpolation that the shipped themes and the renderer's own
//! templates place in a URL attribute (`href`, `src`, `srcset`, `poster`), in
//! a `style` attribute, inside a CSS `url(`, or that they print with `| safe`,
//! must be listed in [`GUARDED`] with what keeps its value inside that
//! position. Tera's autoescape stops a value from leaving a quoted attribute,
//! but it does not check URL schemes, CSS strings or HTML printed as safe.
//!
//! A new interpolation in one of those positions fails here until it is
//! listed, and a listed one that no longer exists fails until it is removed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The position a value is printed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Context {
    Href,
    Src,
    Srcset,
    Poster,
    /// A `style` attribute, outside any `url(`.
    Style,
    /// Inside a CSS `url(`.
    CssUrl,
    /// Printed through the `safe` filter, so autoescape does not apply.
    Safe,
}
use Context::{CssUrl, Href, Poster, Safe, Src, Srcset, Style};

impl Context {
    fn of_attribute(name: &str) -> Option<Self> {
        match name {
            "href" => Some(Href),
            "src" => Some(Src),
            "srcset" => Some(Srcset),
            "poster" => Some(Poster),
            "style" => Some(Style),
            _ => None,
        }
    }
}

/// Template folders, relative to `engine/`. A template is named by its path
/// inside the folder it was found in.
const TEMPLATE_ROOTS: &[&str] = &["scaffold/themes", "crates/sakka-content/src/render"];

// What keeps each kind of value inside its position. File and line references
// are relative to `engine/`.

// The site address: `base_url` is operator-only and checked by
// `settings_manifest::base_url` (src/api/settings_manifest/entries.rs).
const BASE_URL: &str = "operator-only site address";
// Built from the site address and operator-set theme and scope names
// (crates/sakka-content/src/render/pages.rs).
const THEME_PATH: &str = "renderer-built theme asset path";
// Built from space, category and post slugs that pass the identifier rule
// [A-Za-z0-9_-] (crates/sakka-content/src/identifier.rs); the build drops
// any address that breaks it (crates/sakka-content/src/content/graph.rs).
// Post URLs come from ContentGraph::url_path (graph.rs), menu home links from
// the resolved menu (render/pages/navigation.rs), page and pagination links
// from the owner's public base (render/pages/section_page.rs,
// render/pages/archives.rs).
const ADDRESS: &str = "address built from identifier-rule slugs";
// Tag pages: `url_segment` percent-encodes all but A-Za-z0-9-_.~
// (crates/sakka-content/src/navigation/tags.rs).
const TAG_SEGMENT: &str = "tag_url_segment percent-encoding";
// Heading ids: `slugify` keeps [a-z0-9-] (crates/sakka-content/src/render/pages.rs).
const HEADING_ID: &str = "slugify";
// Navigation menus: NavigationItem::validate and the external URL scheme
// allowlist (crates/sakka-content/src/navigation.rs).
const NAVIGATION: &str = "NavigationItem::validate scheme allowlist";
// Links of a site without a published menu: `nav_links` in
// src/api/settings_manifest.rs refuses other schemes when they are saved.
const SITE_LINK: &str = "site.nav_links scheme allowlist";
// Standalone pages in the header are operator-only
// (src/api/pages_handler.rs).
const STANDALONE_PAGE: &str = "operator-only standalone page slug";
// The site logo is a media name under `{base_url}/media/` in an <img src>,
// which loads an image and runs no script; Tera escapes the attribute
// (crates/sakka-content/src/render/templates.rs).
const LOGO: &str = "media path in img src";
// Post covers in <img src>: a media path, which loads an image and runs no
// script; Tera escapes the attribute (crates/sakka-content/src/render/pages/
// cards.rs, render/pages/articles.rs).
const COVER_IMAGE: &str = "media path in img src";
// Category icons: validate_media_filename on create and update
// (src/api/categories.rs; src/api/mod.rs).
const CATEGORY_ICON: &str = "validate_media_filename";
// Category colours: validate_category_color on create and update
// (src/api/categories.rs).
const CATEGORY_COLOR: &str = "validate_category_color";
// Space accent colours: empty, or # and 3 or 6 hex digits
// (src/api/settings_manifest.rs).
const ACCENT_COLOR: &str = "check_accent_color";
// Focal points: two u16 percentages formatted by focal_css
// (crates/sakka-content/src/render/library_media.rs; src/media_read.rs).
const FOCAL_POINT: &str = "focal_css from two u16";
// Space card media: the space cover passes is_safe_media_filename
// (src/api/settings_manifest.rs), in <img src>, <video src> and poster,
// which load media and run no script.
const CARD_VISUAL: &str = "media path in img or video source";
// Legacy space sections: validate_sections refuses ; : ' " ( ) in the image
// and allows hex or letters for the colour
// (crates/sakka-content/src/content/space.rs).
const LEGACY_SECTION: &str = "validate_sections";
// Covers inside a CSS `url('…')`: the `css_url` filter percent-encodes quotes,
// parentheses, backslashes, spaces and control characters
// (crates/sakka-content/src/render/templates.rs, `build_tera`).
const CSS_URL_FILTER: &str = "css_url percent-encoding";
// Page-document URLs: validate_url allows http, https and, for links only,
// mailto and tel; local media also pass validate_local_media; links pass
// validate_authored_link (crates/sakka-content/src/page_document.rs,
// page_document/media.rs, navigation.rs).
const SECTION_URL: &str = "validate_url scheme allowlist";
// Video sections: video_source accepts local media or the privacy-enhanced
// player host (crates/sakka-content/src/page_document/media.rs).
const VIDEO_URL: &str = "video_source";
// The mascot image of a featured-posts section: validate_url with media
// schemes (crates/sakka-content/src/page_document/featured.rs), then
// normalize_media_src (render/pages/previews.rs).
const HERO_IMAGE: &str = "validate_url media schemes";
// "hero-end-" and the section id, which passes valid_identifier
// (crates/sakka-content/src/page_document.rs), or the hero number
// (scaffold/themes/vanilla-base/partials/hero.html).
const SCROLL_TARGET: &str = "identifier fragment";
// Fixed strings from license_meta (crates/sakka-content/src/render/pages.rs).
const LICENSE: &str = "fixed license URLs";
// No renderer loads contacts.html; contact links render in block pages
// through escape_attr, which only an operator writes
// (crates/sakka-content/src/render/pages/blocks.rs).
const UNRENDERED: &str = "template not rendered";
// Text, Buttons and Carousel bodies: resolve_rich_text sanitizes with ammonia
// (crates/sakka-content/src/navigation/resolve.rs).
const RICH_TEXT: &str = "resolve_rich_text sanitizer";
// Group and tab content: HTML the section renderer built from validated
// sections (crates/sakka-content/src/render/pages/section_page/sections.rs).
const NESTED_SECTIONS: &str = "renderer-built section HTML";
// Post bodies: sanitize_html after the Typst compile
// (crates/sakka-content/src/compiler/sanitize.rs, typst_compiler.rs).
const POST_BODY: &str = "sanitize_html";
// Section-page and home content: HTML the section-page renderer built
// (crates/sakka-content/src/render/pages/section_page.rs).
const SECTION_PAGE: &str = "renderer-built section page HTML";
// Standalone page bodies, operator-only (src/api/pages_handler.rs),
// and section-page content when a theme has no section_page.html.
const PAGE_CONTENT: &str = "operator page body or renderer-built HTML";
// Operator-set structure values, written with & " < > escaped and the key
// charset checked (crates/sakka-content/src/content/graph.rs).
const STRUCTURE_ATTRS: &str = "structure_attrs escaping";

/// Template, position, the expression between `{{` and `}}`, and its guard.
// One row per line keeps the table readable and the file short.
#[rustfmt::skip]
const GUARDED: &[(&str, Context, &str, &str)] = &[
    ("pages/section_page/section.html", Href, "image.url", SECTION_URL),
    ("pages/section_page/section.html", Href, "item.url", SECTION_URL),
    ("pages/section_page/section.html", Href, "section.cta_url", SECTION_URL),
    ("pages/section_page/section.html", Href, "section.player.url", VIDEO_URL),
    ("pages/section_page/section.html", Href, "section.url", VIDEO_URL),
    ("pages/section_page/section.html", Href, "slide.url", SECTION_URL),
    ("pages/section_page/section.html", Poster, "section.video_poster", SECTION_URL),
    ("pages/section_page/section.html", Safe, "section.body | safe", RICH_TEXT),
    ("pages/section_page/section.html", Safe, "section.content|safe", NESTED_SECTIONS),
    ("pages/section_page/section.html", Safe, "slide.body | safe", RICH_TEXT),
    ("pages/section_page/section.html", Safe, "tab.content | safe", NESTED_SECTIONS),
    ("pages/section_page/section.html", Src, "image.src", SECTION_URL),
    ("pages/section_page/section.html", Src, "item.image", SECTION_URL),
    ("pages/section_page/section.html", Src, "layer.src", SECTION_URL),
    ("pages/section_page/section.html", Src, "section.background_video", SECTION_URL),
    ("pages/section_page/section.html", Src, "section.hero_image", SECTION_URL),
    ("pages/section_page/section.html", Src, "section.poster", SECTION_URL),
    ("pages/section_page/section.html", Src, "slide.heading_image", SECTION_URL),
    ("pages/section_page/section.html", Src, "slide.image", SECTION_URL),
    ("pages/section_page/section.html", Srcset, "layer.mobile_src", SECTION_URL),
    ("pages/section_page/section.html", Srcset, "slide.mobile_image", SECTION_URL),
    ("templates/home_page.html", Href, "site.base_url", BASE_URL),
    ("templates/home_page.html", Safe, "content | safe", SECTION_PAGE),
    ("vanilla-base/404.html", Href, "site.base_url", BASE_URL),
    ("vanilla-base/base.html", Href, "link.href", NAVIGATION),
    ("vanilla-base/base.html", Href, "link.url", SITE_LINK),
    ("vanilla-base/base.html", Href, "nav_blogs[0].base_path", ADDRESS),
    ("vanilla-base/base.html", Href, "nav_notes[0].base_path", ADDRESS),
    ("vanilla-base/base.html", Href, "nav_wikis[0].base_path", ADDRESS),
    ("vanilla-base/base.html", Href, "owner_home_url", ADDRESS),
    ("vanilla-base/base.html", Href, "page.url", STANDALONE_PAGE),
    ("vanilla-base/base.html", Href, "scope_addons_url", THEME_PATH),
    ("vanilla-base/base.html", Href, "scope_tokens_url", THEME_PATH),
    ("vanilla-base/base.html", Href, "site.base_url", BASE_URL),
    ("vanilla-base/base.html", Href, "theme_static", THEME_PATH),
    ("vanilla-base/base.html", Safe, "structure_attrs | safe", STRUCTURE_ATTRS),
    ("vanilla-base/base.html", Src, "site.base_url", BASE_URL),
    ("vanilla-base/base.html", Src, "site.logo_url", LOGO),
    ("vanilla-base/base.html", Src, "theme_static", THEME_PATH),
    ("vanilla-base/blogs_directory.html", Href, "site.base_url", BASE_URL),
    ("vanilla-base/category_index.html", Href, "category.slug", ADDRESS),
    ("vanilla-base/category_index.html", Href, "post.url", ADDRESS),
    ("vanilla-base/category_index.html", Href, "site.base_url", BASE_URL),
    ("vanilla-base/category_index.html", Href, "space.base_path", ADDRESS),
    ("vanilla-base/category_index.html", Href, "tag | tag_url_segment", TAG_SEGMENT),
    ("vanilla-base/category_index.html", Src, "post.cover", COVER_IMAGE),
    ("vanilla-base/contacts.html", Href, "link.url", UNRENDERED),
    ("vanilla-base/contacts.html", Src, "link.icon", UNRENDERED),
    ("vanilla-base/notes_directory.html", Href, "site.base_url", BASE_URL),
    ("vanilla-base/notes_index.html", Href, "note.url", ADDRESS),
    ("vanilla-base/notes_index.html", Href, "site.base_url", BASE_URL),
    ("vanilla-base/notes_index.html", Href, "space.base_path", ADDRESS),
    ("vanilla-base/notes_index.html", Href, "tag.name | tag_url_segment", TAG_SEGMENT),
    ("vanilla-base/page.html", Safe, "content | safe", PAGE_CONTENT),
    ("vanilla-base/partials/cards/card.html", Href, "sb.base_path", ADDRESS),
    ("vanilla-base/partials/cards/card.html", Href, "site.base_url", BASE_URL),
    ("vanilla-base/partials/cards/card.html", Poster, "sb.card_visual.poster", CARD_VISUAL),
    ("vanilla-base/partials/cards/card.html", Src, "sb.card_visual.src", CARD_VISUAL),
    ("vanilla-base/partials/cards/card.html", Style, "sb.accent_color", ACCENT_COLOR),
    ("vanilla-base/partials/cards/card.html", Style, "sb.cover_focal", FOCAL_POINT),
    ("vanilla-base/partials/hero.html", Href, "cat.slug", ADDRESS),
    ("vanilla-base/partials/hero.html", Href, "item.link", ADDRESS),
    ("vanilla-base/partials/hero.html", Href, "scroll_target", SCROLL_TARGET),
    ("vanilla-base/partials/hero.html", Href, "site.base_url", BASE_URL),
    ("vanilla-base/partials/hero.html", Href, "space.base_path", ADDRESS),
    ("vanilla-base/partials/hero.html", Src, "img", HERO_IMAGE),
    ("vanilla-base/partials/hero.html", Src, "item.cover", COVER_IMAGE),
    ("vanilla-base/partials/hero.html", CssUrl, "item.cover | css_url", CSS_URL_FILTER),
    ("vanilla-base/partials/home_posts.html", Href, "p.url", ADDRESS),
    ("vanilla-base/partials/home_posts.html", Src, "p.cover", COVER_IMAGE),
    ("vanilla-base/partials/pagination.html", Href, "pagination.next_url", ADDRESS),
    ("vanilla-base/partials/pagination.html", Href, "pagination.prev_url", ADDRESS),
    ("vanilla-base/partials/post_license.html", Href, "post.license_url", LICENSE),
    ("vanilla-base/partials/post_license.html", Src, "post.license_badge", LICENSE),
    ("vanilla-base/partials/post_license.html", Src, "theme_static", THEME_PATH),
    ("vanilla-base/partials/section.html", Href, "post.url", ADDRESS),
    ("vanilla-base/partials/section.html", Src, "post.cover", COVER_IMAGE),
    ("vanilla-base/post.html", Href, "category.slug", ADDRESS),
    ("vanilla-base/post.html", Href, "entry.id", HEADING_ID),
    ("vanilla-base/post.html", Href, "ep.url", ADDRESS),
    ("vanilla-base/post.html", Href, "link.url", ADDRESS),
    ("vanilla-base/post.html", Href, "next_post.url", ADDRESS),
    ("vanilla-base/post.html", Href, "next_post_space.url", ADDRESS),
    ("vanilla-base/post.html", Href, "post.url", ADDRESS),
    ("vanilla-base/post.html", Href, "prev_post.url", ADDRESS),
    ("vanilla-base/post.html", Href, "prev_post_space.url", ADDRESS),
    ("vanilla-base/post.html", Href, "site.base_url", BASE_URL),
    ("vanilla-base/post.html", Href, "space.base_path", ADDRESS),
    ("vanilla-base/post.html", Href, "tag | tag_url_segment", TAG_SEGMENT),
    ("vanilla-base/post.html", Safe, "post.body | safe", POST_BODY),
    ("vanilla-base/post.html", Src, "post.cover", COVER_IMAGE),
    ("vanilla-base/post.html", Src, "theme_static", THEME_PATH),
    ("vanilla-base/section_page.html", Href, "page_url", ADDRESS),
    ("vanilla-base/section_page.html", Safe, "content | safe", SECTION_PAGE),
    ("vanilla-base/space_index.html", Href, "cat.slug", ADDRESS),
    ("vanilla-base/space_index.html", Href, "site.base_url", BASE_URL),
    ("vanilla-base/space_index.html", Href, "space.base_path", ADDRESS),
    ("vanilla-base/space_index.html", Style, "bg_color", LEGACY_SECTION),
    ("vanilla-base/space_index.html", CssUrl, "bg | css_url", CSS_URL_FILTER),
    ("vanilla-base/tag_index.html", Href, "post.url", ADDRESS),
    ("vanilla-base/tag_index.html", Href, "site.base_url", BASE_URL),
    ("vanilla-base/tag_index.html", Href, "space.base_path", ADDRESS),
    ("vanilla-base/tag_index.html", Href, "tag | tag_url_segment", TAG_SEGMENT),
    ("vanilla-base/tag_index.html", Src, "post.cover", COVER_IMAGE),
    ("vanilla-base/wiki_index.html", Href, "child.url", ADDRESS),
    ("vanilla-base/wiki_index.html", Href, "p.url", ADDRESS),
    ("vanilla-base/wiki_index.html", Href, "page.url", ADDRESS),
    ("vanilla-base/wiki_index.html", Href, "site.base_url", BASE_URL),
    ("vanilla-base/wiki_index.html", Href, "space.base_path", ADDRESS),
    ("vanilla-base/wiki_index.html", Src, "cat.icon", CATEGORY_ICON),
    ("vanilla-base/wiki_index.html", Style, "cat.color", CATEGORY_COLOR),
    ("vanilla-base/wiki_index.html", Style, "space.cover_focal", FOCAL_POINT),
    ("vanilla-base/wiki_index.html", CssUrl, "space.cover | css_url", CSS_URL_FILTER),
    ("vanilla-base/wiki_page.html", Href, "child.url", ADDRESS),
    ("vanilla-base/wiki_page.html", Href, "entry.id", HEADING_ID),
    ("vanilla-base/wiki_page.html", Href, "link.url", ADDRESS),
    ("vanilla-base/wiki_page.html", Href, "page.url", ADDRESS),
    ("vanilla-base/wiki_page.html", Href, "parent_page.url", ADDRESS),
    ("vanilla-base/wiki_page.html", Href, "post.url", ADDRESS),
    ("vanilla-base/wiki_page.html", Href, "site.base_url", BASE_URL),
    ("vanilla-base/wiki_page.html", Href, "space.base_path", ADDRESS),
    ("vanilla-base/wiki_page.html", Href, "tag | tag_url_segment", TAG_SEGMENT),
    ("vanilla-base/wiki_page.html", Safe, "post.body | safe", POST_BODY),
    ("vanilla-base/wiki_page.html", Src, "post.cover", COVER_IMAGE),
    ("vanilla-base/wiki_page.html", Src, "theme_static", THEME_PATH),
    ("vanilla-base/wikis_directory.html", Href, "site.base_url", BASE_URL),
];

/// Byte ranges of the Tera tags in `source`: `{{ }}`, `{% %}` and `{# #}`. A
/// tag without its closing delimiter is left out.
fn tera_tags(source: &str) -> Vec<(usize, usize)> {
    let bytes = source.as_bytes();
    let mut tags = Vec::new();
    let mut at = 0;
    while at + 1 < bytes.len() {
        let close = match &bytes[at..at + 2] {
            b"{{" => "}}",
            b"{%" => "%}",
            b"{#" => "#}",
            _ => {
                at += 1;
                continue;
            }
        };
        let Some(length) = source[at + 2..].find(close) else {
            break;
        };
        let end = at + 2 + length + 2;
        tags.push((at, end));
        at = end;
    }
    tags
}

/// The value spans of quoted attributes in `masked`, with the attribute name
/// in lower case. `masked` is the template with every quote and angle bracket
/// inside a Tera tag replaced, so a tag never opens or closes an attribute.
fn attribute_values(masked: &[u8]) -> Vec<(usize, usize, String)> {
    let length = masked.len();
    let ends_name = |byte: u8| matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/');
    let mut values = Vec::new();
    let mut at = 0;
    while at < length {
        if masked[at] != b'<' || !masked.get(at + 1).is_some_and(u8::is_ascii_alphabetic) {
            at += 1;
            continue;
        }
        let mut position = at + 1;
        while position < length && !ends_name(masked[position]) {
            position += 1;
        }
        while position < length && masked[position] != b'>' {
            if masked[position].is_ascii_whitespace() || masked[position] == b'/' {
                position += 1;
                continue;
            }
            let start = position;
            while position < length && !ends_name(masked[position]) && masked[position] != b'=' {
                position += 1;
            }
            let name = String::from_utf8_lossy(&masked[start..position]).to_ascii_lowercase();
            if position < length && masked[position] == b'=' {
                position += 1;
                if position < length && matches!(masked[position], b'"' | b'\'') {
                    let quote = masked[position];
                    let close = masked[position + 1..]
                        .iter()
                        .position(|byte| *byte == quote)
                        .map_or(length, |offset| position + 1 + offset);
                    values.push((position + 1, close, name));
                    position = close + 1;
                } else {
                    while position < length
                        && !masked[position].is_ascii_whitespace()
                        && masked[position] != b'>'
                    {
                        position += 1;
                    }
                }
            }
        }
        at = position + 1;
    }
    values
}

/// Whether the text before a value leaves a CSS `url(` open.
fn inside_css_url(before: &str) -> bool {
    match (before.rfind("url("), before.rfind(')')) {
        (Some(open), Some(close)) => open > close,
        (Some(_), None) => true,
        _ => false,
    }
}

/// Every listed-position interpolation in `source`: its position, its
/// expression and the line it is on.
fn sites(source: &str) -> Vec<(Context, String, usize)> {
    let safe = regex::Regex::new(r"\|\s*safe\b").expect("safe filter pattern");
    let tags = tera_tags(source);
    let mut masked = source.as_bytes().to_vec();
    for (start, end) in &tags {
        for byte in &mut masked[*start..*end] {
            if matches!(*byte, b'"' | b'\'' | b'<' | b'>') {
                *byte = b' ';
            }
        }
    }
    let values = attribute_values(&masked);
    let mut found = Vec::new();
    for (start, end) in tags {
        let expression = source[start + 2..end - 2].trim_matches('-').trim();
        let line = source[..start].matches('\n').count() + 1;
        if safe.is_match(expression) {
            found.push((Safe, expression.to_owned(), line));
            continue;
        }
        if !source[start..].starts_with("{{") {
            continue;
        }
        let listed = values
            .iter()
            .find(|(from, to, name)| {
                (*from..*to).contains(&start) && Context::of_attribute(name).is_some()
            })
            .and_then(|(from, _, name)| Some((*from, Context::of_attribute(name)?)));
        let context = match listed {
            Some((from, _)) if inside_css_url(&source[from..start]) => Some(CssUrl),
            Some((_, context)) => Some(context),
            None => {
                let from = masked[..start]
                    .iter()
                    .rposition(|byte| *byte == b'>')
                    .map_or(0, |at| at + 1);
                inside_css_url(&source[from..start]).then_some(CssUrl)
            }
        };
        if let Some(context) = context {
            found.push((context, expression.to_owned(), line));
        }
    }
    found
}

type Site = (String, Context, String);

/// Every listed-position interpolation in the templates under `engine`, with
/// the lines it is on.
fn template_sites(engine: &Path) -> BTreeMap<Site, Vec<usize>> {
    let mut found: BTreeMap<Site, Vec<usize>> = BTreeMap::new();
    for root in TEMPLATE_ROOTS {
        let root = engine.join(root);
        for entry in walkdir::WalkDir::new(&root) {
            let entry = entry.expect("walk templates");
            if !entry.file_type().is_file()
                || entry.path().extension().is_none_or(|ext| ext != "html")
            {
                continue;
            }
            let template = entry
                .path()
                .strip_prefix(&root)
                .expect("under the template folder")
                .to_string_lossy()
                .replace('\\', "/");
            let source = std::fs::read_to_string(entry.path()).expect("read template");
            for (context, expression, line) in sites(&source) {
                found
                    .entry((template.clone(), context, expression))
                    .or_default()
                    .push(line);
            }
        }
    }
    found
}

#[test]
fn every_template_value_in_a_url_css_or_raw_html_position_names_its_guard() {
    let found = template_sites(Path::new(env!("CARGO_MANIFEST_DIR")));
    let listed: BTreeSet<Site> = GUARDED
        .iter()
        .map(|(template, context, expression, _)| {
            ((*template).to_owned(), *context, (*expression).to_owned())
        })
        .collect();
    assert_eq!(listed.len(), GUARDED.len(), "a site is listed twice");
    let unlisted: Vec<String> = found
        .iter()
        .filter(|(site, _)| !listed.contains(*site))
        .map(|((template, context, expression), lines)| {
            format!("{template} lines {lines:?}: {context:?} {{{{ {expression} }}}}")
        })
        .collect();
    let gone: Vec<String> = listed
        .iter()
        .filter(|site| !found.contains_key(*site))
        .map(|(template, context, expression)| {
            format!("{template}: {context:?} {{{{ {expression} }}}}")
        })
        .collect();
    assert!(
        unlisted.is_empty() && gone.is_empty(),
        "list each new site in GUARDED with what keeps it in its position, \
         and remove listed sites that no longer exist.\nnot listed: {unlisted:#?}\nno longer in a template: {gone:#?}"
    );
}

#[test]
fn the_scan_finds_each_position() {
    let source = concat!(
        "<a href=\"{{ a }}\" class=\"{% if x == \"y\" %}b{% endif %}\">{{ text }}</a>\n",
        "<img src='{{ b }}' srcset=\"{{ c }} 2x\"><video poster=\"{{ d }}\"></video>\n",
        "<div style=\"--x: {{ e }}; background:url('{{ f }}')\" data-x=\"{{ g }}\"></div>\n",
        "{{- body | safe -}}{% set raw = other|safe %}{# {{ ignored }} #}\n",
    );
    assert_eq!(
        sites(source),
        vec![
            (Href, "a".to_owned(), 1),
            (Src, "b".to_owned(), 2),
            (Srcset, "c".to_owned(), 2),
            (Poster, "d".to_owned(), 2),
            (Style, "e".to_owned(), 3),
            (CssUrl, "f".to_owned(), 3),
            (Safe, "body | safe".to_owned(), 4),
            (Safe, "set raw = other|safe".to_owned(), 4),
        ]
    );
}
