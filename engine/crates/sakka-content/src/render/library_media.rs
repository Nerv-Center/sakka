//! A placeholder marks placement alt text that belongs to the media library.
//! One pass over built HTML replaces it and adds focal points from the library.
//! The pass never changes anything else.

use std::collections::HashMap;

use crate::render::pages::escape_attr;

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

/// The library values one media file contributes to a rendered page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryFacts {
    pub alt_text: Option<String>,
    /// x and y, each 0 to 10000.
    pub focal: Option<(u16, u16)>,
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

/// Applies library alt text and focal points to every img start tag.
pub fn apply_to_html(
    html: &str,
    media_prefixes: &[String],
    facts: &HashMap<String, LibraryFacts>,
) -> String {
    let mut media_prefixes: Vec<String> = media_prefixes
        .iter()
        .map(|prefix| prefix.trim().trim_end_matches('/').to_owned())
        .filter(|prefix| !prefix.is_empty())
        .collect();
    media_prefixes.sort_by_key(|prefix| std::cmp::Reverse(prefix.len()));

    if !html.contains('\u{E000}')
        && !html.contains("&#")
        && !facts.values().any(|facts| facts.focal.is_some())
    {
        return html.to_owned();
    }

    if !html.contains('<') {
        return html.to_owned();
    }

    let mut output = String::with_capacity(html.len());
    let mut cursor = 0;
    while cursor < html.len() {
        let Some(relative_start) = html[cursor..].find('<') else {
            output.push_str(&html[cursor..]);
            break;
        };
        let start = cursor + relative_start;
        output.push_str(&html[cursor..start]);

        if html[start..].starts_with("<!--") {
            let end = html[start + 4..]
                .find("-->")
                .map(|relative_end| start + 4 + relative_end + 3)
                .unwrap_or(html.len());
            output.push_str(&html[start..end]);
            cursor = end;
            continue;
        }

        if let Some(end) = raw_element_end(html, start) {
            output.push_str(&html[start..end]);
            cursor = end;
            continue;
        }

        if html[start..].starts_with("<img") {
            if !is_img_start(html, start) {
                output.push_str("<img");
                cursor = start + "<img".len();
                continue;
            }
            let Some(relative_end) = find_tag_end(&html[start..]) else {
                output.push_str(&html[start..]);
                return output;
            };
            let end = start + relative_end + 1;
            let tag = &html[start..end];
            output.push_str(&rewrite_tag(tag, &media_prefixes, facts));
            cursor = end;
            continue;
        }

        output.push('<');
        cursor = start + 1;
    }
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

#[derive(Debug)]
struct Attribute {
    name: String,
    token_start: usize,
    token_end: usize,
    value_start: usize,
    value_end: usize,
    quoted: bool,
    value: String,
}

fn is_img_start(html: &str, start: usize) -> bool {
    html.as_bytes()
        .get(start + 4)
        .is_some_and(|byte| byte.is_ascii_whitespace() || matches!(byte, b'/' | b'>'))
}

fn find_tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    for (index, byte) in tag.bytes().enumerate().skip(4) {
        match quote {
            Some(delimiter) if byte == delimiter => quote = None,
            None if matches!(byte, b'\'' | b'"') => quote = Some(byte),
            None if byte == b'>' => return Some(index),
            _ => {}
        }
    }
    None
}

fn raw_element_end(html: &str, start: usize) -> Option<usize> {
    let bytes = html.as_bytes();
    if bytes.get(start) != Some(&b'<') {
        return None;
    }

    for (name, close) in [
        ("script", "</script"),
        ("style", "</style"),
        ("textarea", "</textarea"),
    ] {
        let name_end = start + 1 + name.len();
        if !ascii_case_eq_at(html, start + 1, name)
            || !bytes
                .get(name_end)
                .is_some_and(|byte| byte.is_ascii_whitespace() || matches!(byte, b'>' | b'/'))
        {
            continue;
        }

        let Some(open_relative_end) = find_tag_end(&html[start..]) else {
            return Some(html.len());
        };
        let content_start = start + open_relative_end + 1;
        let Some(close_start) = find_closing_tag(html, content_start, close) else {
            return Some(html.len());
        };
        let close_end = html[close_start..]
            .find('>')
            .map(|relative_end| close_start + relative_end + 1)
            .unwrap_or(html.len());
        return Some(close_end);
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

fn attributes(tag: &str) -> Vec<Attribute> {
    let end = tag.len().saturating_sub(1);
    let bytes = tag.as_bytes();
    let mut index = 4;
    let mut out = Vec::new();
    while index < end {
        while index < end && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= end || bytes[index] == b'/' {
            break;
        }
        let token_start = index;
        let name_start = index;
        while index < end
            && !bytes[index].is_ascii_whitespace()
            && !matches!(bytes[index], b'=' | b'/' | b'>')
        {
            index += 1;
        }
        if index == name_start {
            index += 1;
            continue;
        }
        let name_end = index;
        let name = tag[name_start..name_end].to_owned();
        while index < end && bytes[index].is_ascii_whitespace() {
            index += 1;
        }

        let (value_start, value_end, quoted) = if index < end && bytes[index] == b'=' {
            index += 1;
            while index < end && bytes[index].is_ascii_whitespace() {
                index += 1;
            }
            if index < end && matches!(bytes[index], b'\'' | b'"') {
                let delimiter = bytes[index];
                index += 1;
                let value_start = index;
                while index < end && bytes[index] != delimiter {
                    index += 1;
                }
                let value_end = index;
                if index < end {
                    index += 1;
                }
                (value_start, value_end, true)
            } else {
                let value_start = index;
                while index < end && !bytes[index].is_ascii_whitespace() && bytes[index] != b'>' {
                    index += 1;
                }
                (value_start, index, false)
            }
        } else {
            (name_end, name_end, false)
        };
        out.push(Attribute {
            name,
            token_start,
            token_end: index,
            value_start,
            value_end,
            quoted,
            value: tag[value_start..value_end].to_owned(),
        });
    }
    out
}

fn rewrite_tag(
    tag: &str,
    media_prefixes: &[String],
    facts: &HashMap<String, LibraryFacts>,
) -> String {
    let attributes = attributes(tag);
    let src = attributes
        .iter()
        .find(|attribute| attribute.name == "src")
        .and_then(|attribute| resolve_media_file(&attribute.value, media_prefixes));
    let alt = attributes.iter().find(|attribute| attribute.name == "alt");
    let style = attributes
        .iter()
        .find(|attribute| attribute.name == "style");
    let mut replacements = Vec::new();

    if let Some(alt) = alt
        && unescape_html(&alt.value) == LIBRARY_ALT
    {
        match src
            .as_ref()
            .and_then(|file| facts.get(file))
            .and_then(|file| file.alt_text.as_deref())
        {
            Some(text) => replacements.push((
                alt.token_start,
                alt.token_end,
                format!("alt=\"{}\"", escape_attr(text)),
            )),
            None => {
                let start = alt
                    .token_start
                    .checked_sub(1)
                    .filter(|start| tag.as_bytes()[*start].is_ascii_whitespace())
                    .unwrap_or(alt.token_start);
                replacements.push((start, alt.token_end, String::new()));
            }
        }
    }

    if let Some(focal) = src
        .as_ref()
        .and_then(|file| facts.get(file))
        .and_then(|file| file.focal)
    {
        let focal = focal_css(focal.0, focal.1);
        match style {
            Some(style) if !style.value.contains("--focal") => {
                if style.quoted {
                    replacements.push((
                        style.value_start,
                        style.value_end,
                        format!("--focal:{focal};{}", style.value),
                    ));
                } else {
                    replacements.push((
                        style.token_start,
                        style.token_end,
                        format!(
                            "style=\"--focal:{focal};{}\"",
                            escape_attr(&unescape_html(&style.value))
                        ),
                    ));
                }
            }
            None => {
                let mut insertion = tag.len() - 1;
                if insertion > 0 && tag.as_bytes()[insertion - 1] == b'/' {
                    insertion -= 1;
                }
                while insertion > 0 && tag.as_bytes()[insertion - 1].is_ascii_whitespace() {
                    insertion -= 1;
                }
                replacements.push((insertion, insertion, format!(" style=\"--focal:{focal};\"")));
            }
            Some(_) => {}
        }
    }

    if replacements.is_empty() {
        return tag.to_owned();
    }
    replacements.sort_by_key(|replacement| std::cmp::Reverse(replacement.0));
    let mut output = tag.to_owned();
    for (start, end, replacement) in replacements {
        output.replace_range(start..end, &replacement);
    }
    output
}

fn resolve_media_file(src: &str, media_prefixes: &[String]) -> Option<String> {
    let src = unescape_html(src);
    let cut = [src.find('?'), src.find('#')]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(src.len());
    let src = &src[..cut];
    media_prefixes.iter().find_map(|prefix| {
        let file = src.strip_prefix(prefix)?.strip_prefix('/')?;
        (!file.is_empty()).then(|| file.to_owned())
    })
}

fn unescape_html(value: &str) -> String {
    if !value.contains('&') {
        return value.to_owned();
    }
    let mut output = String::with_capacity(value.len());
    let mut cursor = 0;
    while let Some(relative_start) = value[cursor..].find('&') {
        let start = cursor + relative_start;
        output.push_str(&value[cursor..start]);
        let Some(relative_end) = value[start..].find(';') else {
            output.push_str(&value[start..]);
            return output;
        };
        let end = start + relative_end + 1;
        let entity = &value[start + 1..end - 1];
        if let Some(decoded) = decode_entity(entity) {
            output.push(decoded);
        } else {
            output.push_str(&value[start..end]);
        }
        cursor = end;
    }
    output.push_str(&value[cursor..]);
    output
}

fn decode_entity(entity: &str) -> Option<char> {
    match entity {
        "amp" => Some('&'),
        "quot" => Some('"'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "#39" | "#x27" => Some('\''),
        "#xE000" | "#xe000" => char::from_u32(0xE000),
        entity => {
            let number = entity.strip_prefix('#')?;
            if let Some(hex) = number
                .strip_prefix('x')
                .or_else(|| number.strip_prefix('X'))
            {
                u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
            } else {
                number.parse::<u32>().ok().and_then(char::from_u32)
            }
        }
    }
}

#[cfg(test)]
mod tests;
