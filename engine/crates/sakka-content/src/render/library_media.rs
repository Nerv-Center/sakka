//! A placeholder marks placement alt text that belongs to the media library.
//! One pass over built HTML replaces it, adds focal points from the library and
//! gives each library file the address of the storage it is in.
//! The pass never changes anything else.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::render::pages::escape_attr;

mod addresses;
mod markup;

pub use addresses::MediaAddresses;
pub(crate) use addresses::encode_url_delimiters;
use addresses::{Corrector, Lookup};
use markup::{Edit, StartTag, apply_edits, comment_length, decode, parse_start_tag};

/// Alt value of a placement with no alt text of its own, replaced after
/// rendering by the library's alt text.
pub const LIBRARY_ALT: &str = "\u{E000}library-alt\u{E000}";

/// The alt value a placement renders: an empty string when decorative, the
/// placeholder when its own text is empty, else its own text.
pub fn placement_alt(own: &str, decorative: bool) -> &str {
    if decorative {
        ""
    } else if own.trim().is_empty() {
        LIBRARY_ALT
    } else {
        own
    }
}

/// An HTML attribute value with its character references decoded.
pub fn decode_attribute(value: &str) -> std::borrow::Cow<'_, str> {
    decode(value).text
}

/// The library values one media file contributes to a rendered page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryFacts {
    pub alt_text: Option<String>,
    /// x and y, each 0 to 10000.
    pub focal: Option<(u16, u16)>,
    /// The name of the storage that holds the file, when known.
    pub storage: Option<String>,
    /// Whether anyone may read the file without a login.
    pub public: bool,
}

/// Formats focal coordinates as percentages.
pub fn focal_css(x: u16, y: u16) -> String {
    format!("{} {}", percentage(x), percentage(y))
}

/// Parses an `X% Y%` focal point (each 0 to 100, decimals allowed) into
/// the 0-10000 scale, or `None` when it is not one.
pub fn parse_focal_css(value: &str) -> Option<(u16, u16)> {
    let mut parts = value.split_ascii_whitespace();
    let x = parts.next()?;
    let y = parts.next()?;
    if parts.next().is_some() {
        return None;
    }

    fn parse_part(part: &str) -> Option<u16> {
        let value = part.strip_suffix('%')?.parse::<f64>().ok()?;
        if !value.is_finite() || !(0.0..=100.0).contains(&value) {
            return None;
        }
        Some((value * 100.0).round() as u16)
    }

    Some((parse_part(x)?, parse_part(y)?))
}

/// Applies the library to a rendered page: alt text and focal points on img
/// tags and, when a storage has a public address of its own, the address of
/// the storage each file is in.
pub fn apply_to_html(
    html: &str,
    addresses: &MediaAddresses,
    facts: &HashMap<String, LibraryFacts>,
) -> String {
    let no_facts = if addresses.has_remote() {
        facts.is_empty()
    } else {
        facts.values().all(|file| file.focal.is_none())
    };
    if no_facts && !html.contains('\u{E000}') && !html.contains("&#") {
        return html.to_owned();
    }
    rewrite_html(html, addresses, &mut |name| facts.get(name))
}

/// The names under which `html` can refer to library files, so a caller can
/// load the facts of those files only. `None` when there are more than `limit`.
pub fn media_names(html: &str, addresses: &MediaAddresses, limit: usize) -> Option<Vec<String>> {
    let mut names = HashSet::new();
    rewrite_html(html, addresses, &mut |name| {
        if names.len() <= limit && !names.contains(name) {
            names.insert(name.to_owned());
        }
        None
    });
    (names.len() <= limit).then(|| names.into_iter().collect())
}

/// The address `url` should have when it is a library file's address under
/// another storage's prefix.
pub fn corrected_url(
    url: &str,
    addresses: &MediaAddresses,
    facts: &HashMap<String, LibraryFacts>,
) -> Option<String> {
    Corrector::new(addresses).url(url, &mut |name| facts.get(name))
}

/// The names under which `url` can refer to a library file.
pub fn media_names_in_url(url: &str, addresses: &MediaAddresses) -> Vec<String> {
    let mut names = Vec::new();
    Corrector::new(addresses).url(url, &mut |name| {
        names.push(name.to_owned());
        None
    });
    names
}

fn rewrite_html(html: &str, addresses: &MediaAddresses, lookup: &mut Lookup<'_, '_>) -> String {
    let correct = addresses.has_remote();
    let corrector = Corrector::new(addresses);
    let mut output = String::with_capacity(html.len());
    let mut cursor = 0;
    while let Some(relative_start) = html[cursor..].find('<') {
        let start = cursor + relative_start;
        output.push_str(&html[cursor..start]);

        if let Some(length) = comment_length(&html[start..]) {
            cursor = start + length;
            output.push_str(&html[start..cursor]);
            continue;
        }

        if let Some(element) = raw_element(html, start) {
            let css = (correct && element.style)
                .then(|| corrector.css(&html[element.content.clone()], lookup))
                .flatten();
            match css {
                Some(css) => {
                    output.push_str(&html[start..element.content.start]);
                    output.push_str(&css);
                    output.push_str(&html[element.content.end..element.end]);
                }
                None => output.push_str(&html[start..element.end]),
            }
            cursor = element.end;
            continue;
        }

        let name = &html[start + 1..];
        if !name.starts_with(|first: char| first.is_ascii_alphabetic())
            || !(correct || name.starts_with("img"))
        {
            output.push('<');
            cursor = start + 1;
            continue;
        }
        let Some(tag) = parse_start_tag(&html[start..]) else {
            output.push_str(&html[start..]);
            return output;
        };
        let source = &html[start..start + tag.end];
        let mut edits = if correct {
            corrector.tag_edits(&tag, lookup)
        } else {
            Vec::new()
        };
        if tag.name == "img" {
            add_img_edits(source, &tag, &corrector, lookup, &mut edits);
        }
        if edits.is_empty() {
            output.push_str(source);
        } else {
            output.push_str(&apply_edits(source, edits));
        }
        cursor = start + tag.end;
    }
    output.push_str(&html[cursor..]);
    output
}

fn percentage(value: u16) -> String {
    let whole = value / 100;
    let fraction = value % 100;
    match fraction {
        0 => format!("{whole}%"),
        fraction if fraction % 10 == 0 => format!("{whole}.{}%", fraction / 10),
        fraction => format!("{whole}.{fraction:02}%"),
    }
}

/// An element whose content is text to an HTML parser, not markup.
struct RawElement {
    style: bool,
    content: Range<usize>,
    end: usize,
}

fn raw_element(html: &str, start: usize) -> Option<RawElement> {
    let bytes = html.as_bytes();
    for (name, close) in [
        ("script", "</script"),
        ("style", "</style"),
        ("textarea", "</textarea"),
        ("title", "</title"),
        ("iframe", "</iframe"),
        ("noscript", "</noscript"),
        ("xmp", "</xmp"),
    ] {
        let name_end = start + 1 + name.len();
        if !ascii_case_eq_at(html, start + 1, name)
            || !bytes
                .get(name_end)
                .is_some_and(|byte| byte.is_ascii_whitespace() || matches!(byte, b'>' | b'/'))
        {
            continue;
        }

        let content_start =
            parse_start_tag(&html[start..]).map_or(html.len(), |tag| start + tag.end);
        let content_end = find_closing_tag(html, content_start, close).unwrap_or(html.len());
        let end = html[content_end..]
            .find('>')
            .map(|relative_end| content_end + relative_end + 1)
            .unwrap_or(html.len());
        return Some(RawElement {
            style: name == "style",
            content: content_start..content_end,
            end,
        });
    }
    None
}

fn find_closing_tag(html: &str, start: usize, close: &str) -> Option<usize> {
    let mut cursor = start;
    while cursor < html.len() {
        let relative_start = find_ascii_case_insensitive(&html[cursor..], close)?;
        let close_start = cursor + relative_start;
        let name_end = close_start + close.len();
        if html
            .as_bytes()
            .get(name_end)
            .is_some_and(|byte| byte.is_ascii_whitespace() || matches!(byte, b'>' | b'/'))
        {
            return Some(close_start);
        }
        cursor = name_end;
    }
    None
}

fn find_ascii_case_insensitive(html: &str, needle: &str) -> Option<usize> {
    let needle = needle.as_bytes();
    html.as_bytes().windows(needle.len()).position(|candidate| {
        candidate
            .iter()
            .zip(needle)
            .all(|(left, right)| left.eq_ignore_ascii_case(right))
    })
}

fn ascii_case_eq_at(html: &str, start: usize, needle: &str) -> bool {
    let Some(end) = start.checked_add(needle.len()) else {
        return false;
    };
    html.as_bytes().get(start..end).is_some_and(|candidate| {
        candidate
            .iter()
            .zip(needle.as_bytes())
            .all(|(left, right)| left.eq_ignore_ascii_case(right))
    })
}

/// Adds the edits that fill in an img tag's library alt text and focal point.
fn add_img_edits(
    source: &str,
    tag: &StartTag<'_>,
    corrector: &Corrector<'_>,
    lookup: &mut Lookup<'_, '_>,
    edits: &mut Vec<Edit>,
) {
    let facts = tag
        .attribute("src")
        .and_then(|src| corrector.facts(decode(src.value).text.trim_ascii(), lookup));

    if let Some(alt) = tag.attribute("alt")
        && decode(alt.value).text == LIBRARY_ALT
    {
        match facts.and_then(|file| file.alt_text.as_deref()) {
            Some(text) => edits.push(Edit {
                start: alt.token_start,
                end: alt.token_end,
                text: format!("alt=\"{}\"", escape_attr(text)),
            }),
            None => {
                let start = alt
                    .token_start
                    .checked_sub(1)
                    .filter(|start| source.as_bytes()[*start].is_ascii_whitespace())
                    .unwrap_or(alt.token_start);
                edits.push(Edit {
                    start,
                    end: alt.token_end,
                    text: String::new(),
                });
            }
        }
    }

    let Some((x, y)) = facts.and_then(|file| file.focal) else {
        return;
    };
    let focal = focal_css(x, y);
    match tag.attribute("style") {
        Some(style) if style.value.contains("--focal") => {}
        Some(style) if style.quoted => edits.push(Edit {
            start: style.value_start,
            end: style.value_start,
            text: format!("--focal:{focal};"),
        }),
        Some(style) => {
            let css = decode(style.value).text;
            let css = corrector
                .css(&css, lookup)
                .unwrap_or_else(|| css.into_owned());
            // This edit writes the whole attribute, corrected addresses included.
            edits.retain(|edit| edit.start < style.token_start || edit.start >= style.token_end);
            edits.push(Edit {
                start: style.token_start,
                end: style.token_end,
                text: format!("style=\"--focal:{focal};{}\"", escape_attr(&css)),
            });
        }
        None => {
            let mut insertion = source.len() - 1;
            if insertion > 0 && source.as_bytes()[insertion - 1] == b'/' {
                insertion -= 1;
            }
            while insertion > 0 && source.as_bytes()[insertion - 1].is_ascii_whitespace() {
                insertion -= 1;
            }
            edits.push(Edit {
                start: insertion,
                end: insertion,
                text: format!(" style=\"--focal:{focal};\""),
            });
        }
    }
}

#[cfg(test)]
mod tests;
