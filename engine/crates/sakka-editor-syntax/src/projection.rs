//! Revision-bound visual nodes; compact identity runs and explicit nonidentity maps.
//!
//! The source is authoritative. Omitted details mean one plain paragraph literal,
//! with an identity UTF-16/display to UTF-8/raw map and the default capabilities.
use crate::ByteRange;
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod escape_tests;
#[cfg(test)]
mod fixture_tests;
mod inline;
mod markup;
mod media;
#[cfg(test)]
mod media_tests;
#[cfg(test)]
mod paragraph_tests;
#[cfg(test)]
mod table_tests;
mod tables;
#[cfg(test)]
mod tests;

/// A local parser view that never owns the authored document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Projection {
    /// Revision of every raw range in this view.
    pub revision: u64,
    /// Oversized projections retain source editing without a visual tree.
    pub mode: ProjectionMode,
    /// Exact raw UTF-8 body length.
    #[serde(rename = "byteLength")]
    pub byte_length: usize,
    /// Disjoint source partitions in document order.
    pub nodes: Vec<ProjectionNode>,
    /// Source diagnostics; malformed bytes remain retained.
    pub diagnostics: Vec<SourceDiagnostic>,
    /// Supported function names are unshadowed at the end of this complete CST.
    #[serde(rename = "canAppendTable", default, skip_serializing_if = "is_false")]
    pub can_append_table: bool,
    /// Last top-level byte boundary before a supported builtin can be shadowed.
    /// Insertion additionally requires an independently proved paragraph literal.
    #[serde(rename = "tableInsertionEnd", skip_serializing_if = "Option::is_none")]
    pub table_insertion_end: Option<usize>,
    /// The first top-level `sakka.typ` import with an item list or `*`.
    #[serde(rename = "sakkaImport", skip_serializing_if = "Option::is_none")]
    pub sakka_import: Option<media::SakkaImport>,
    /// Last top-level byte boundary before `media` or `youtube` is bound to
    /// anything but `sakka.typ`; absent when nothing rebinds them.
    #[serde(rename = "mediaInsertionEnd", skip_serializing_if = "Option::is_none")]
    pub media_insertion_end: Option<usize>,
}

/// Large documents retain source access without an unbounded visual parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProjectionMode {
    /// The body fits the bounded visual parser budget.
    Visual,
    /// Raw editing remains available without a visual projection.
    Source,
}

/// A proved block or an exact source island that has no supported adapter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ProjectionNode {
    /// Editable display; opaque children, when present, are atomic placeholders.
    Editable {
        /// Entire block, including its delimiters.
        range: ByteRange,
        /// Display text; opaque children use one U+FFFC character.
        text: String,
        /// Missing details encode a single identity-mapped paragraph run.
        #[serde(flatten, skip_serializing_if = "Option::is_none")]
        details: Option<Box<NodeDetails>>,
    },
    /// Unsupported or ambiguous syntax retained exactly.
    Opaque {
        /// Exact raw range.
        range: ByteRange,
        /// Stable diagnostic category, not fabricated rendered output.
        reason: String,
    },
}

/// Optional block metadata, boxed so ordinary prose remains compact in memory.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeDetails {
    /// Absence means a paragraph.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<BlockRole>,
    /// Literal content bounds; absence means the full block range.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_range: Option<ByteRange>,
    /// Heading or list prefix, including its original spacing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix_range: Option<ByteRange>,
    /// Heading depth, restricted to one through three.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<usize>,
    /// Whether this simple list item has an enumeration marker.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ordered: Option<bool>,
    /// Explicit enumeration start when source uses a numeric marker.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<u64>,
    /// Empty means one identity text run covering contentRange.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<InlineNode>,
    /// Comments retained without display or implicit ownership for deletion.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trivia: Vec<ByteRange>,
    /// Missing means the default paragraph literal operations; empty means none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Vec<Capability>>,
    /// Bounded literal or exact source-backed table metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<tables::TableProjection>,
    /// A proved `#media` or `#youtube` call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media: Option<media::MediaDetails>,
}

/// Supported outer block forms; tables require a separate proved adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlockRole {
    /// Heading with a literal marker.
    Heading,
    /// One simple ordered or unordered list item.
    ListItem,
    /// A literal quote content block.
    Quote,
    /// The supported full-width line form.
    Rule,
    /// A bounded rectangular literal or exact source-backed table.
    Table,
    /// A `#media` or `#youtube` call with literal arguments.
    Media,
}

/// Commands whose source boundaries have been established by this parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Capability {
    /// Replace text within one mapped literal run.
    Replace,
    /// Split a top-level paragraph.
    Paragraph,
    /// Insert an explicit linebreak at a mapped boundary.
    Break,
    /// Change a paragraph or heading prefix.
    Heading,
    /// Wrap or unwrap proved inline delimiters.
    InlineMark,
    /// Apply a literal safe link.
    Link,
    /// Paste a rectangle into proved literal cells.
    TablePaste,
    /// Insert or remove a row.
    TableRow,
    /// Insert or remove a column.
    TableColumn,
    /// Add or remove the first-row header wrapper.
    TableHeader,
    /// Change supported named presentation arguments.
    TableStyle,
    /// Remove the table's exact source range.
    TableDelete,
}

/// Inline display with explicit boundaries around any nonliteral output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum InlineNode {
    /// A contiguous literal run, possibly inside proved formatting delimiters.
    Text {
        /// Source bounds excluding formatting delimiters.
        range: ByteRange,
        /// Literal display value.
        text: String,
        /// Display coordinates are UTF-16 offsets local to this run.
        maps: Vec<LiteralMap>,
        /// Outermost to innermost formatting contexts.
        marks: Vec<InlineMark>,
    },
    /// A forced break; ordinary source newlines instead map to spaces.
    Break {
        /// Complete break syntax.
        range: ByteRange,
    },
    /// One uneditable inline source expression.
    Opaque {
        /// Complete expression including its code-mode hash.
        range: ByteRange,
        /// Stable source-only reason.
        reason: String,
    },
}

/// A compressed map: identity spans derive byte offsets from their UTF-16 text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiteralMap {
    /// Identity, decoded escape/shorthand, or collapsed whitespace.
    pub kind: MapKind,
    /// Exact raw source bounds.
    pub range: ByteRange,
    /// Half-open UTF-16 display offsets local to this literal run.
    pub display: ByteRange,
}

/// Interior positions are allowed only in identity spans at scalar boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MapKind {
    /// Source and displayed substring are equal.
    Identity,
    /// One decoded escape or shorthand, edited as one complete source unit.
    Escape,
    /// Source whitespace collapsed to one displayed space.
    Space,
}

/// Source delimiters surrounding a literal formatting context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InlineMark {
    /// The supported inline format.
    pub kind: MarkKind,
    /// Whole mark including its delimiters or function syntax.
    pub range: ByteRange,
    /// Exact content bounds excluding those delimiters.
    pub content_range: ByteRange,
    /// Resolved, literal, safe destination for a link.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub href: Option<String>,
}

/// Formats that have a lossless literal source representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MarkKind {
    /// Typst strong delimiters.
    Strong,
    /// Typst emphasis delimiters.
    Emphasis,
    /// Single-backtick inline raw content.
    Code,
    /// A safe literal link call.
    Link,
}

/// A parse error tied to the source revision and byte range.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceDiagnostic {
    /// Source range producing the diagnostic.
    pub range: ByteRange,
    /// Parser-provided authoring diagnostic.
    pub message: String,
}

pub(crate) fn project(source: &typst_syntax::Source, revision: u64) -> Projection {
    markup::project(source, revision)
}

fn is_false(value: &bool) -> bool {
    !*value
}
