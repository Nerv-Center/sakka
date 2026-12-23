//! Reads start tags and attribute values of rendered HTML and keeps the byte
//! positions a rewrite needs. Tags are split as the HTML standard splits
//! them; the markup is not checked in any other way.

use std::borrow::Cow;

/// The longest character reference that is decoded, without `&` and `;`.
const MAX_ENTITY_BYTES: usize = 12;

#[cfg(test)]
thread_local! {
    /// How often an attribute's name was compared, for the tests that check
    /// how the work grows with the page.
    pub(super) static COMPARISONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// One attribute. Positions count from the `<` of its tag.
#[derive(Debug)]
pub(super) struct Attribute<'a> {
    pub name: &'a str,
    pub token_start: usize,
    pub token_end: usize,
    pub value_start: usize,
    pub quoted: bool,
    pub value: &'a str,
}

impl Attribute<'_> {
    pub fn is(&self, name: &str) -> bool {
        #[cfg(test)]
        COMPARISONS.with(|count| count.set(count.get() + 1));
        self.name.eq_ignore_ascii_case(name)
    }
}

#[derive(Debug)]
pub(super) struct StartTag<'a> {
    pub name: &'a str,
    pub attributes: Vec<Attribute<'a>>,
    /// The position after the closing `>`.
    pub end: usize,
}

impl<'a> StartTag<'a> {
    /// The first attribute called `name`, the one a browser uses.
    pub fn attribute(&self, name: &str) -> Option<&Attribute<'a>> {
        self.attributes.iter().find(|attribute| attribute.is(name))
    }
}

/// The length of the comment or CDATA section that `html` begins with. An
/// unclosed one takes the rest of the page.
pub(super) fn comment_length(html: &str) -> Option<usize> {
    if let Some(section) = html.strip_prefix("<![CDATA[") {
        let length = section
            .find("]]>")
            .map(|end| html.len() - section.len() + end + 3);
        return Some(length.unwrap_or(html.len()));
    }
    let comment = html.strip_prefix("<!--")?;
    if comment.starts_with('>') {
        return Some(5);
    }
    if comment.starts_with("->") {
        return Some(6);
    }
    let mut index = 4;
    while let Some(dashes) = html[index..].find("--") {
        index += dashes;
        let rest = &html[index + 2..];
        if rest.starts_with('>') {
            return Some(index + 3);
        }
        if rest.starts_with("!>") {
            return Some(index + 4);
        }
        index += 1;
    }
    Some(html.len())
}

/// Reads the start tag that `html` begins with, or `None` when it never ends.
pub(super) fn parse_start_tag(html: &str) -> Option<StartTag<'_>> {
    let bytes = html.as_bytes();
    let byte = |index: usize| bytes.get(index).copied();
    let mut index = 1;
    while !byte(index)?.is_ascii_whitespace() && !matches!(byte(index)?, b'/' | b'>') {
        index += 1;
    }
    let name = &html[1..index];
    let mut attributes = Vec::new();
    loop {
        while byte(index)?.is_ascii_whitespace() || byte(index)? == b'/' {
            index += 1;
        }
        if byte(index)? == b'>' {
            return Some(StartTag {
                name,
                attributes,
                end: index + 1,
            });
        }

        let token_start = index;
        index += 1;
        while !byte(index)?.is_ascii_whitespace() && !matches!(byte(index)?, b'/' | b'>' | b'=') {
            index += 1;
        }
        let name_end = index;
        let mut next = index;
        while byte(next)?.is_ascii_whitespace() {
            next += 1;
        }
        let (value_start, value_end, quoted) = if byte(next)? == b'=' {
            next += 1;
            while byte(next)?.is_ascii_whitespace() {
                next += 1;
            }
            let first = byte(next)?;
            if matches!(first, b'"' | b'\'') {
                let start = next + 1;
                let end = start + html[start..].find(char::from(first))?;
                index = end + 1;
                (start, end, true)
            } else {
                let start = next;
                while !byte(next)?.is_ascii_whitespace() && byte(next)? != b'>' {
                    next += 1;
                }
                index = next;
                (start, next, false)
            }
        } else {
            (name_end, name_end, false)
        };
        attributes.push(Attribute {
            name: &html[token_start..name_end],
            token_start,
            token_end: index,
            value_start,
            quoted,
            value: &html[value_start..value_end],
        });
    }
}

/// An attribute value with its character references decoded.
pub(super) struct Decoded<'a> {
    pub text: Cow<'a, str>,
    /// The position in the source of each byte of `text` and of its end;
    /// empty when both are the same.
    source: Vec<usize>,
}

impl Decoded<'_> {
    pub fn source_position(&self, index: usize) -> usize {
        self.source.get(index).copied().unwrap_or(index)
    }
}

pub(super) fn decode(value: &str) -> Decoded<'_> {
    if !value.contains('&') {
        return Decoded {
            text: Cow::Borrowed(value),
            source: Vec::new(),
        };
    }
    let mut text = String::with_capacity(value.len());
    let mut source = Vec::with_capacity(value.len() + 1);
    let mut cursor = 0;
    while let Some(character) = value[cursor..].chars().next() {
        let (decoded, length) = match character {
            '&' => entity(&value[cursor + 1..]).unwrap_or(('&', 1)),
            other => (other, other.len_utf8()),
        };
        source.extend(std::iter::repeat_n(cursor, decoded.len_utf8()));
        text.push(decoded);
        cursor += length;
    }
    source.push(cursor);
    Decoded {
        text: Cow::Owned(text),
        source,
    }
}

/// The character a reference stands for and the reference's length, for the
/// text after its `&`.
fn entity(rest: &str) -> Option<(char, usize)> {
    let end = rest
        .bytes()
        .take(MAX_ENTITY_BYTES + 1)
        .position(|byte| byte == b';')?;
    Some((decode_entity(&rest[..end])?, end + 2))
}

fn decode_entity(entity: &str) -> Option<char> {
    match entity {
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "lt" => Some('<'),
        "gt" => Some('>'),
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

/// Replaces the bytes from `start` to `end` with `text`.
#[derive(Debug)]
pub(super) struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// Applies edits that do not overlap.
pub(super) fn apply_edits(source: &str, mut edits: Vec<Edit>) -> String {
    edits.sort_by_key(|edit| edit.start);
    let mut output = String::with_capacity(source.len());
    let mut cursor = 0;
    for edit in edits {
        output.push_str(&source[cursor..edit.start]);
        output.push_str(&edit.text);
        cursor = edit.end;
    }
    output.push_str(&source[cursor..]);
    output
}
