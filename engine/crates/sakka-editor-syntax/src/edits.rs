//! Guarded UTF-8 edit batches; ranges always belong to one source revision.

use serde::{Deserialize, Serialize};

/// Half-open offsets into the exact UTF-8 body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByteRange {
    /// First byte included in the range.
    pub from: usize,
    /// First byte outside the range.
    pub to: usize,
}

/// A source edit with an expected slice to prevent stale mapped writes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawEdit {
    /// Range in the immutable base source, never the result of earlier edits.
    pub range: ByteRange,
    /// Exact bytes that must still occupy the range.
    pub expected: String,
    /// Replacement source, not compiled or normalized text.
    pub insert: String,
}

pub(crate) fn is_boundary(text: &str, offset: usize) -> bool {
    text.is_char_boundary(offset)
        && !(offset > 0
            && text.as_bytes().get(offset - 1) == Some(&b'\r')
            && text.as_bytes().get(offset) == Some(&b'\n'))
}

pub(crate) fn validate(text: &str, edits: &[RawEdit]) -> Result<usize, crate::ParseError> {
    use crate::ParseError;
    let mut size = text.len() as i128;
    for (index, edit) in edits.iter().enumerate() {
        let range = &edit.range;
        if range.from > range.to || !is_boundary(text, range.from) || !is_boundary(text, range.to) {
            return Err(ParseError::InvalidBoundary);
        }
        if index > 0 {
            let prior = &edits[index - 1].range;
            if range.from < prior.to
                || (range.from == prior.from && range.from == range.to && prior.from == prior.to)
            {
                return Err(ParseError::InvalidEdits);
            }
        }
        if text.get(range.from..range.to) != Some(edit.expected.as_str()) {
            return Err(ParseError::SourceMismatch);
        }
        size += edit.insert.len() as i128 - (range.to - range.from) as i128;
    }
    if size > crate::MAX_SOURCE_BYTES as i128 {
        return Err(ParseError::Limit);
    }
    Ok(size as usize)
}
