//! The address of each media file: `/media/<name>` for local storage and the
//! storage's public address for S3. A file that is not open to everyone never
//! gets a public S3 address, because S3 would serve it without a login.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

use super::LibraryFacts;
use super::markup::{Edit, StartTag, apply_edits, decode};
use crate::config::MediaConfig;
use crate::render::pages::escape_attr;

/// Address prefix of files Sakka serves itself.
const LOCAL: &str = "/media";

/// Attributes whose whole value is one address.
const URL_ATTRIBUTES: &[&str] = &[
    "src",
    "href",
    "xlink:href",
    "poster",
    "data-thumbnail",
    "data-video-url",
];

/// `property`, `name` or `itemprop` of a meta tag that holds a media address.
const MEDIA_META: &[&str] = &[
    "og:image",
    "og:image:url",
    "og:image:secure_url",
    "og:video",
    "og:video:url",
    "og:video:secure_url",
    "og:audio",
    "og:audio:url",
    "og:audio:secure_url",
    "twitter:image",
    "twitter:image:src",
    "twitter:player:stream",
    "image",
    "thumbnailUrl",
    "contentUrl",
];

/// Finds a file's library values by its stored name.
pub(super) type Lookup<'l, 'f> = dyn FnMut(&str) -> Option<&'f LibraryFacts> + 'l;

/// The address prefixes media files of a site can have.
#[derive(Debug, Clone, Default)]
pub struct MediaAddresses {
    /// The prefix of each configured storage, by storage name.
    pub(super) storages: HashMap<String, String>,
    /// `/media` as a full address, when the site has a base URL.
    pub(super) site: Option<String>,
}

impl MediaAddresses {
    pub fn new(base_url: &str, media: &MediaConfig) -> Self {
        let base_url = base_url.trim_end_matches('/');
        Self {
            storages: media
                .resolved_backends()
                .into_iter()
                .map(|(name, storage)| (name, storage.base_url()))
                .filter(|(_, prefix)| !prefix.is_empty())
                .collect(),
            site: (!base_url.is_empty()).then(|| format!("{base_url}{LOCAL}")),
        }
    }

    /// `/media` and every storage's prefix, longest first.
    pub fn storage_prefixes(&self) -> Vec<&str> {
        let mut prefixes: Vec<&str> = self.storages.values().map(String::as_str).collect();
        prefixes.push(LOCAL);
        longest_first(prefixes)
    }

    /// The prefix the file belongs under, or `None` when its storage is not
    /// configured and the address stays as it is.
    fn prefix_of(&self, facts: &LibraryFacts) -> Option<&str> {
        let prefix = self.storages.get(facts.storage.as_deref()?);
        if facts.public {
            prefix.map(String::as_str)
        } else {
            Some(LOCAL)
        }
    }
}

fn longest_first(mut prefixes: Vec<&str>) -> Vec<&str> {
    prefixes.sort_unstable_by(|left, right| right.len().cmp(&left.len()).then(left.cmp(right)));
    prefixes.dedup();
    prefixes
}

/// Corrects the media addresses of one page.
pub(super) struct Corrector<'a> {
    addresses: &'a MediaAddresses,
    prefixes: Vec<&'a str>,
}

impl<'a> Corrector<'a> {
    pub fn new(addresses: &'a MediaAddresses) -> Self {
        let mut prefixes = addresses.storage_prefixes();
        prefixes.extend(addresses.site.as_deref());
        Self {
            addresses,
            prefixes: longest_first(prefixes),
        }
    }

    /// The length of the prefix to replace in `url` and its replacement.
    /// `full` asks for an address that also works outside the site.
    fn correction(
        &self,
        url: &str,
        full: bool,
        lookup: &mut Lookup<'_, '_>,
    ) -> Option<(usize, Cow<'a, str>)> {
        let path = &url[..url.find(['?', '#']).unwrap_or(url.len())];
        let site = self.addresses.site.as_deref();
        let mut wrong = None;
        for prefix in &self.prefixes {
            let Some(name) = path
                .strip_prefix(prefix)
                .and_then(|rest| rest.strip_prefix('/'))
                .filter(|name| !name.is_empty())
            else {
                continue;
            };
            let Some(facts) = find(name, lookup) else {
                continue;
            };
            let target = self.addresses.prefix_of(facts)?;
            let local = *prefix == LOCAL || Some(*prefix) == site;
            if target == *prefix || (target == LOCAL && local) {
                return None;
            }
            wrong.get_or_insert((prefix.len(), target));
        }
        let (length, target) = wrong?;
        let target = match site {
            Some(site) if full && target == LOCAL => site,
            _ => target,
        };
        Some((length, encode_prefix(target)))
    }

    /// The corrected form of `url`, or `None` when it is right already or is
    /// not the address of a known file.
    pub fn url(&self, url: &str, lookup: &mut Lookup<'_, '_>) -> Option<String> {
        let (length, prefix) = self.correction(url, false, lookup)?;
        Some(format!("{prefix}{}", &url[length..]))
    }

    /// `css` with every `url()` corrected, or `None` when nothing changes.
    pub fn css(&self, css: &str, lookup: &mut Lookup<'_, '_>) -> Option<String> {
        let edits: Vec<Edit> = css_urls(css)
            .into_iter()
            .filter_map(|range| {
                let (length, prefix) = self.correction(&css[range.clone()], false, lookup)?;
                Some(Edit {
                    start: range.start,
                    end: range.start + length,
                    text: prefix.into_owned(),
                })
            })
            .collect();
        (!edits.is_empty()).then(|| apply_edits(css, edits))
    }

    /// The edits that correct every address in `tag`.
    pub fn tag_edits(&self, tag: &StartTag<'_>, lookup: &mut Lookup<'_, '_>) -> Vec<Edit> {
        let mut edits = Vec::new();
        for attribute in &tag.attributes {
            let Some(kind) = AddressKind::of(tag, attribute.name) else {
                continue;
            };
            let value = decode(attribute.value);
            for range in kind.ranges(&value.text) {
                let Some((length, prefix)) = self.correction(
                    &value.text[range.clone()],
                    kind == AddressKind::Meta,
                    lookup,
                ) else {
                    continue;
                };
                let position = |index: usize| attribute.value_start + value.source_position(index);
                edits.push(Edit {
                    start: position(range.start),
                    end: position(range.start + length),
                    text: escape_attr(&prefix),
                });
            }
        }
        edits
    }
}

/// How an attribute holds addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AddressKind {
    Url,
    Meta,
    Srcset,
    Css,
}

impl AddressKind {
    fn of(tag: &StartTag<'_>, name: &str) -> Option<Self> {
        let is = |other: &str| name.eq_ignore_ascii_case(other);
        if URL_ATTRIBUTES.iter().any(|other| is(other))
            || (is("data") && tag.name.eq_ignore_ascii_case("object"))
        {
            Some(Self::Url)
        } else if is("srcset") || is("imagesrcset") {
            Some(Self::Srcset)
        } else if is("style") {
            Some(Self::Css)
        } else if is("content") && is_media_meta(tag) {
            Some(Self::Meta)
        } else {
            None
        }
    }

    fn ranges(self, value: &str) -> Vec<Range<usize>> {
        match self {
            Self::Url | Self::Meta => {
                let start = value.len() - value.trim_ascii_start().len();
                vec![start..start + value.trim_ascii().len()]
            }
            Self::Srcset => srcset_urls(value),
            Self::Css => css_urls(value),
        }
    }
}

fn is_media_meta(tag: &StartTag<'_>) -> bool {
    tag.name.eq_ignore_ascii_case("meta")
        && ["property", "name", "itemprop"].iter().any(|key| {
            tag.attribute(key).is_some_and(|attribute| {
                MEDIA_META
                    .iter()
                    .any(|name| attribute.value.eq_ignore_ascii_case(name))
            })
        })
}

/// The addresses in a `srcset` value, split as the HTML standard splits them.
fn srcset_urls(value: &str) -> Vec<Range<usize>> {
    let bytes = value.as_bytes();
    let mut urls = Vec::new();
    let mut index = 0;
    loop {
        while index < bytes.len() && (bytes[index].is_ascii_whitespace() || bytes[index] == b',') {
            index += 1;
        }
        if index == bytes.len() {
            return urls;
        }
        let start = index;
        while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        let end = start + value[start..index].trim_end_matches(',').len();
        urls.push(start..end);
        if end < index {
            continue;
        }
        let mut depth = 0usize;
        while index < bytes.len() {
            match bytes[index] {
                b'(' => depth += 1,
                b')' => depth = depth.saturating_sub(1),
                b',' if depth == 0 => break,
                _ => {}
            }
            index += 1;
        }
    }
}

/// The addresses in `url()`, leaving out comments and strings.
fn css_urls(css: &str) -> Vec<Range<usize>> {
    let bytes = css.as_bytes();
    let mut urls = Vec::new();
    let mut index = 0;
    // Whether the byte before `index` belongs to a name, as in `my-url(`.
    let mut in_name = false;
    while index < bytes.len() {
        match bytes[index] {
            b'/' if bytes.get(index + 1) == Some(&b'*') => {
                index = css[index + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |end| index + 2 + end + 2);
                in_name = false;
            }
            b'"' | b'\'' => {
                index = css_string_end(bytes, index) + 1;
                in_name = false;
            }
            b'\\' => {
                index += 2;
                in_name = true;
            }
            b'u' | b'U'
                if !in_name
                    && bytes
                        .get(index..index + 4)
                        .is_some_and(|name| name.eq_ignore_ascii_case(b"url(")) =>
            {
                index += 4;
                while bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
                    index += 1;
                }
                if matches!(bytes.get(index), Some(b'"' | b'\'')) {
                    let end = css_string_end(bytes, index);
                    if end < bytes.len() {
                        urls.push(index + 1..end);
                    }
                    index = end + 1;
                } else {
                    let start = index;
                    while index < bytes.len()
                        && bytes[index] != b')'
                        && !bytes[index].is_ascii_whitespace()
                    {
                        index += 1;
                    }
                    urls.push(start..index);
                }
            }
            byte => {
                in_name =
                    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_') || !byte.is_ascii();
                index += 1;
            }
        }
    }
    urls
}

/// The position of the quote that closes the string opened at `start`, of the
/// line break that cuts it off, or of the end of the text.
fn css_string_end(bytes: &[u8], start: usize) -> usize {
    let mut index = start + 1;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index += 2,
            b'\n' => return index,
            byte if byte == bytes[start] => return index,
            _ => index += 1,
        }
    }
    bytes.len()
}

/// The library values for a file name as it is written in an address.
fn find<'f>(name: &str, lookup: &mut Lookup<'_, 'f>) -> Option<&'f LibraryFacts> {
    let name = percent_decode(name)?;
    if let Some(facts) = lookup(&name) {
        return Some(facts);
    }
    variant_originals(&name)
        .into_iter()
        .find_map(|original| lookup(&original))
}

/// The files that `name`, a file in a `.variants` folder, can be a variant
/// of. A variant's name adds one or two extensions to its original's.
fn variant_originals(name: &str) -> Vec<String> {
    let Some((folder, file)) = name.rsplit_once('/') else {
        return Vec::new();
    };
    let folder = match folder.strip_suffix(".variants") {
        Some(parent) if parent.is_empty() || parent.ends_with('/') => parent,
        _ => return Vec::new(),
    };
    std::iter::successors(Some(file), |file| {
        file.rsplit_once('.').map(|(stem, _)| stem)
    })
    .skip(1)
    .take(2)
    .map(|stem| format!("{folder}{stem}"))
    .collect()
}

/// `name` with its percent-encoded bytes decoded, or `None` when the result
/// is not text. A `%` without two hex digits stays, as in a browser.
fn percent_decode(name: &str) -> Option<Cow<'_, str>> {
    if !name.contains('%') {
        return Some(Cow::Borrowed(name));
    }
    let hex = |byte: Option<&u8>| byte.and_then(|byte| char::from(*byte).to_digit(16));
    let bytes = name.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && let (Some(high), Some(low)) = (hex(bytes.get(index + 1)), hex(bytes.get(index + 2)))
        {
            output.push((high * 16 + low) as u8);
            index += 3;
        } else {
            output.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(output).ok().map(Cow::Owned)
}

/// `prefix` with the characters percent-encoded that would end a CSS `url()`,
/// a `srcset` entry or an unquoted attribute.
fn encode_prefix(prefix: &str) -> Cow<'_, str> {
    let unsafe_character = |character: char| {
        character.is_ascii_control()
            || matches!(
                character,
                ' ' | '"' | '\'' | '(' | ')' | '<' | '>' | '\\' | '`'
            )
    };
    if !prefix.contains(unsafe_character) {
        return Cow::Borrowed(prefix);
    }
    let mut output = String::with_capacity(prefix.len());
    for character in prefix.chars() {
        if unsafe_character(character) {
            output.push_str(&format!("%{:02X}", character as u32));
        } else {
            output.push(character);
        }
    }
    Cow::Owned(output)
}
