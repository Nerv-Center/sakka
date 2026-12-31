//! Values that space admins and writers set and the renderer places inside a
//! CSS `url(`: a section band image in the page stylesheet, post covers in the
//! featured-posts ticker, and a wiki space cover. Tera's escape keeps `'` from
//! ending the HTML attribute, but the HTML parser decodes `&#39;` back to `'`
//! before CSS reads a `style` attribute, so only a CSS-aware encoding or a
//! character rule keeps the value inside its CSS string.
//!
//! Each test reads the output as CSS does: it HTML-decodes `style` attribute
//! text, reads each `url(` that holds the value as one CSS URL token or
//! string, and asserts that the URL is the whole value and is followed by `)`.

use super::{render_section_page, render_space_index};
use crate::config::SiteConfig;
use crate::content::graph::ContentGraph;
use crate::page_document::PageDocument;
use crate::render::templates::TemplateEngine;
use serde_json::json;
use std::path::{Path, PathBuf};

fn themes_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes")
}

fn engine() -> TemplateEngine {
    TemplateEngine::load(&themes_dir(), &["vanilla-base"]).expect("load vanilla-base")
}

/// A site in a temporary folder with `files` written under its `content`
/// folder, and its loaded content graph.
fn site(files: &[(&str, &str)]) -> (tempfile::TempDir, ContentGraph) {
    let tmp = tempfile::tempdir().expect("site folder");
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'Site'\nbase_url = 'https://example.test'\n",
    )
    .expect("sakka.toml");
    for (path, text) in files {
        let path = tmp.path().join("content").join(path);
        std::fs::create_dir_all(path.parent().expect("parent folder")).expect("content folder");
        std::fs::write(path, text).expect("content file");
    }
    let config = SiteConfig::load(tmp.path()).expect("site config");
    let graph =
        ContentGraph::load(&tmp.path().join("content"), config, false, None).expect("graph");
    (tmp, graph)
}

/// `text` with HTML character references decoded, as the HTML parser decodes
/// attribute values before CSS reads them.
fn html_decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let decoded = rest.find(';').filter(|end| *end <= 10).and_then(|end| {
            let name = &rest[1..end];
            let character = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => name
                    .strip_prefix('#')
                    .and_then(|number| match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => number.parse::<u32>().ok(),
                    })
                    .and_then(char::from_u32),
            }?;
            Some((character, end))
        });
        match decoded {
            Some((character, end)) => {
                out.push(character);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `text` with `%XX` escapes decoded.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = (bytes[at] == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The URL that starts right after a `url(`, read as CSS tokenizes it: a
/// quoted string ends at its unescaped closing quote, an unquoted URL at `)`.
/// CSS escapes and then percent-escapes are decoded. `None` when `)` does not
/// directly follow the URL, which is where CSS ends the declaration early or
/// drops it.
fn css_url(after_open: &str) -> Option<String> {
    let mut chars = after_open.chars().peekable();
    while chars.next_if(|c| c.is_whitespace()).is_some() {}
    let quote = chars.next_if(|c| *c == '\'' || *c == '"');
    let mut url = String::new();
    loop {
        let c = chars.next()?;
        if c == '\\' {
            let mut hex = String::new();
            while hex.len() < 6 {
                match chars.next_if(char::is_ascii_hexdigit) {
                    Some(digit) => hex.push(digit),
                    None => break,
                }
            }
            if hex.is_empty() {
                let escaped = chars.next()?;
                if escaped != '\n' {
                    url.push(escaped);
                }
            } else {
                chars.next_if(|c| c.is_whitespace());
                let value = u32::from_str_radix(&hex, 16).ok()?;
                url.push(char::from_u32(value).unwrap_or('\u{FFFD}'));
            }
            continue;
        }
        match quote {
            Some(quote) if c == quote => break,
            Some(_) if c == '\n' => return None,
            Some(_) => url.push(c),
            None if c == ')' => return Some(percent_decode(&url)),
            None if c.is_whitespace() => break,
            None if matches!(c, '\'' | '"' | '(') => return None,
            None => url.push(c),
        }
    }
    while chars.next_if(|c| c.is_whitespace()).is_some() {}
    (chars.next() == Some(')')).then(|| percent_decode(&url))
}

/// Every URL in `css` whose `url(` text starts with `start`, as CSS reads it.
fn urls_starting_with(css: &str, start: &str) -> Vec<Option<String>> {
    css.match_indices("url(")
        .map(|(at, _)| &css[at + "url(".len()..])
        .filter(|after| {
            after
                .trim_start()
                .trim_start_matches(['\'', '"'])
                .starts_with(start)
        })
        .map(css_url)
        .collect()
}

/// The HTML-decoded text of every double-quoted `style` attribute in `html`.
fn style_attributes(html: &str) -> Vec<String> {
    html.match_indices(" style=\"")
        .filter_map(|(at, marker)| {
            let value = &html[at + marker.len()..];
            value.find('"').map(|end| html_decode(&value[..end]))
        })
        .collect()
}

/// The text of every `<style>` element in `html`. CSS reads it as written.
fn style_elements(html: &str) -> Vec<&str> {
    html.match_indices("<style>")
        .filter_map(|(at, marker)| {
            let body = &html[at + marker.len()..];
            body.find("</style>").map(|end| &body[..end])
        })
        .collect()
}

/// Asserts that `css` holds the URL `expected` at least once and that CSS
/// reads every URL that starts like it as exactly `expected`.
fn assert_whole_url(css: &[impl AsRef<str>], expected: &str) {
    let start = &expected[..expected.find('\'').unwrap_or(expected.len())];
    let urls: Vec<Option<String>> = css
        .iter()
        .flat_map(|text| urls_starting_with(text.as_ref(), start))
        .collect();
    assert!(!urls.is_empty(), "no url( holds {expected}");
    for url in &urls {
        assert_eq!(url.as_deref(), Some(expected), "CSS reads a different URL");
    }
}

#[test]
fn the_css_reader_follows_strings_escapes_and_unquoted_urls() {
    assert_eq!(css_url("'/a.png')").as_deref(), Some("/a.png"));
    assert_eq!(css_url("\"/a'b.png\")").as_deref(), Some("/a'b.png"));
    assert_eq!(css_url("'/a\\27 b.png')").as_deref(), Some("/a'b.png"));
    assert_eq!(css_url("'/a\\'b.png')").as_deref(), Some("/a'b.png"));
    assert_eq!(css_url("/a%27b.png)").as_deref(), Some("/a'b.png"));
    assert_eq!(css_url("'/a')b.png')").as_deref(), Some("/a"));
    assert_eq!(css_url("'/a'x.png')"), None);
    assert_eq!(css_url("/a'b.png)"), None);
    assert_eq!(html_decode("a&#39;b&#x27;c&amp;&quot;"), "a'b'c&\"");
}

#[test]
fn a_section_band_image_stays_inside_its_css_string() {
    let image = "a'x.png";
    let document: PageDocument = serde_json::from_value(json!({"sections": [{
        "id": "intro",
        "name": "Intro",
        "type": "text",
        "body": "<p>Intro</p>",
        "band": {"background_image": image},
    }]}))
    .expect("page document");
    document
        .validate("front")
        .expect("the validator takes the image name");
    let (_site, graph) = site(&[]);
    let html = render_section_page(
        &engine(),
        &graph,
        &themes_dir(),
        "Front",
        "front",
        &document,
        &[],
        false,
        false,
    )
    .expect("render section page");

    assert_whole_url(&style_elements(&html), &format!("/media/{image}"));
}

#[test]
fn a_post_cover_stays_inside_its_css_url_in_the_featured_posts_ticker() {
    let cover = "a')b.png";
    let post = |title: &str, date: &str| {
        format!("---\ntitle = '{title}'\ndate = '{date}'\ncover = \"{cover}\"\n---\nBody\n")
    };
    let (one, two) = (post("One", "2026-01-02"), post("Two", "2026-01-01"));
    let (_site, graph) = site(&[
        ("news/_space.toml", "name = 'News'\n"),
        ("news/general/one.typ", one.as_str()),
        ("news/general/two.typ", two.as_str()),
    ]);
    // The focus layout lists every item after the lead with a cover thumbnail.
    let document: PageDocument = serde_json::from_value(json!({"sections": [{
        "id": "lead",
        "name": "Lead",
        "type": "featured_posts",
        "hero_style": "focus",
    }]}))
    .expect("featured posts document");
    let html = render_section_page(
        &engine(),
        &graph,
        &themes_dir(),
        "Front",
        "front",
        &document,
        &[],
        false,
        false,
    )
    .expect("render section page");

    assert_whole_url(&style_attributes(&html), &format!("/media/{cover}"));
}

#[test]
fn a_wiki_space_cover_stays_inside_its_css_url_on_the_wiki_index() {
    let cover = "a')b.png";
    let space_config = format!("name = 'Wiki'\nspace_type = 'wiki'\ncover = \"{cover}\"\n");
    let (_site, graph) = site(&[
        ("wiki/_space.toml", space_config.as_str()),
        (
            "wiki/pages/home.typ",
            "---\ntitle = 'Home'\ndate = '2026-01-01'\n---\nBody\n",
        ),
    ]);
    let (space, _) = graph
        .spaces()
        .into_iter()
        .find(|(_, space)| space.slug == "wiki")
        .expect("wiki space");
    let html =
        render_space_index(&engine(), &graph, &themes_dir(), space).expect("render wiki index");

    assert_whole_url(&style_attributes(&html), &format!("/media/{cover}"));
}
