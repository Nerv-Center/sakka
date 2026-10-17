//! Stable tag archive directory names and their URL-encoded equivalents.
//! Labels remain unchanged; unsafe names never become filesystem paths.

use sha2::{Digest, Sha256};
use std::fmt::Write;

use crate::navigation::routes::output_file;

const HASH_PREFIX: &str = "~tag-";
const MAX_COMPONENT_BYTES: usize = 255;

/// Keep working tag paths, with bounded identifiers for all other labels.
pub fn path_segment(tag: &str) -> String {
    let reserved = tag
        .get(..HASH_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(HASH_PREFIX));
    if !tag.is_empty()
        && tag.len() <= MAX_COMPONENT_BYTES
        && !tag.contains('/')
        && !reserved
        && output_file(&format!("/{tag}/")).is_ok()
    {
        tag.to_owned()
    } else {
        let mut path = String::with_capacity(HASH_PREFIX.len() + 64);
        path.push_str(HASH_PREFIX);
        for byte in Sha256::digest(tag.as_bytes()) {
            write!(&mut path, "{byte:02x}").expect("writing to a String cannot fail");
        }
        path
    }
}

/// Encode the canonical directory as one URL component, never a whole URL.
pub fn url_segment(tag: &str) -> String {
    let path = path_segment(tag);
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests;
