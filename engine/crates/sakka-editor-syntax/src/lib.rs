//! Lossless, parser-only Typst documents for editor workers.
//!
//! Owns revision-tagged source and checked edits without compiling or accessing
//! fonts, files, or the network. Unsupported syntax remains source content.
#![warn(missing_docs)]

use serde::{Deserialize, Serialize};
use typst_syntax::{Lines, Source};

mod edits;
mod projection;
#[cfg(any(test, feature = "wasm"))]
mod protocol;
#[cfg(feature = "wasm")]
mod wasm;
pub use edits::{ByteRange, RawEdit};
pub use projection::{Projection, ProjectionMode, ProjectionNode, SourceDiagnostic};

/// A source document and the revision its syntax belongs to.
pub struct EditorSource {
    source: SourceContent,
    revision: u64,
}

const MAX_SOURCE_BYTES: usize = 4 * 1024 * 1024;
const MAX_SAFE_REVISION: u64 = 9_007_199_254_740_991;
const MAX_VISUAL_BYTES: usize = 1024 * 1024;

enum SourceContent {
    Parsed(Source),
    Unparsed(Lines<String>),
}

impl SourceContent {
    fn new(text: String) -> Self {
        if text.len() > MAX_VISUAL_BYTES {
            Self::Unparsed(Lines::new(text))
        } else {
            Self::Parsed(Source::detached(text))
        }
    }

    fn lines(&self) -> &Lines<String> {
        match self {
            Self::Parsed(source) => source.lines(),
            Self::Unparsed(lines) => lines,
        }
    }

    fn parsed(&self) -> Option<&Source> {
        match self {
            Self::Parsed(source) => Some(source),
            Self::Unparsed(_) => None,
        }
    }
}

/// A rejected parser operation leaves the current source unchanged.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum ParseError {
    /// The supplied document exceeds the editor's source budget.
    Limit,
    /// The worker JSON request is malformed or contains unsupported fields.
    InvalidRequest,
    /// The request refers to an older or unknown source revision.
    StaleRevision,
    /// A revision must advance and fit JavaScript's exact integer range.
    InvalidRevision,
    /// A range splits a character or a CRLF separator, or is out of bounds.
    InvalidBoundary,
    /// Ordered edit ranges overlap or contain ambiguous duplicate insertions.
    InvalidEdits,
    /// An expected source slice no longer matches the supplied text.
    SourceMismatch,
}

impl EditorSource {
    /// Parse an exact source string without normalizing its characters or EOLs.
    pub fn open(revision: u64, text: String) -> Result<Self, ParseError> {
        validate_source(revision, &text)?;
        Ok(Self {
            source: SourceContent::new(text),
            revision,
        })
    }

    /// Apply a guarded batch in base coordinates, without partial mutation.
    pub fn apply(
        &mut self,
        base: u64,
        next: u64,
        edits: &[RawEdit],
    ) -> Result<Projection, ParseError> {
        if base != self.revision {
            return Err(ParseError::StaleRevision);
        }
        if next <= base || next > MAX_SAFE_REVISION {
            return Err(ParseError::InvalidRevision);
        }
        let new_length = edits::validate(self.text(), edits)?;
        match &mut self.source {
            SourceContent::Parsed(source) if new_length <= MAX_VISUAL_BYTES => {
                for edit in edits.iter().rev() {
                    source.edit(edit.range.from..edit.range.to, &edit.insert);
                }
            }
            SourceContent::Unparsed(lines) if new_length > MAX_VISUAL_BYTES => {
                for edit in edits.iter().rev() {
                    lines.edit(edit.range.from..edit.range.to, &edit.insert);
                }
            }
            _ => {
                let mut text = self.text().to_owned();
                for edit in edits.iter().rev() {
                    text.replace_range(edit.range.from..edit.range.to, &edit.insert);
                }
                self.source = SourceContent::new(text);
            }
        }
        self.revision = next;
        Ok(self.project())
    }

    /// Derive a bounded source projection at the current revision.
    pub fn project(&self) -> Projection {
        if let Some(source) = self.source.parsed() {
            projection::project(source, self.revision)
        } else {
            Projection {
                revision: self.revision,
                mode: ProjectionMode::Source,
                byte_length: self.text().len(),
                nodes: vec![],
                diagnostics: vec![],
                can_append_table: false,
                table_insertion_end: None,
                sakka_import: None,
                media_insertion_end: None,
            }
        }
    }

    /// Convert an exact raw UTF-8 boundary to a raw UTF-16 offset.
    pub fn byte_to_utf16(&self, offset: usize) -> Option<usize> {
        if !edits::is_boundary(self.text(), offset) {
            return None;
        }
        let result = self.source.lines().byte_to_utf16(offset)?;
        (self.source.lines().utf16_to_byte(result) == Some(offset)).then_some(result)
    }

    /// Convert an exact raw UTF-16 boundary to a raw UTF-8 offset.
    pub fn utf16_to_byte(&self, offset: usize) -> Option<usize> {
        let result = self.source.lines().utf16_to_byte(offset)?;
        (edits::is_boundary(self.text(), result)
            && self.source.lines().byte_to_utf16(result) == Some(offset))
        .then_some(result)
    }

    /// Borrow the original source bytes, including mixed line separators.
    pub fn text(&self) -> &str {
        self.source.lines().text()
    }

    /// The local source revision to which the parser tree belongs.
    pub fn revision(&self) -> u64 {
        self.revision
    }
}

#[cfg(test)]
mod tests;

fn validate_source(revision: u64, text: &str) -> Result<(), ParseError> {
    if revision > MAX_SAFE_REVISION {
        return Err(ParseError::InvalidRevision);
    }
    if text.len() > MAX_SOURCE_BYTES {
        return Err(ParseError::Limit);
    }
    Ok(())
}
