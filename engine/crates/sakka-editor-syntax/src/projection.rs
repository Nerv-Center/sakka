//! Revision-bound source ranges, with conservative opaque syntax fallback.

use crate::ByteRange;
use serde::{Deserialize, Serialize};

/// A local parser view that never owns the authored document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Projection {
    /// Revision of all ranges in this view.
    pub revision: u64,
    /// Source-only mode avoids constructing an oversized visual tree.
    pub mode: ProjectionMode,
    /// UTF-8 byte size, independent of UTF-16 code unit counts.
    #[serde(rename = "byteLength")]
    pub byte_length: usize,
    /// Editable literal runs and exact unsupported source ranges.
    pub nodes: Vec<ProjectionNode>,
    /// Parse diagnostics; malformed text is still retained as source.
    pub diagnostics: Vec<SourceDiagnostic>,
}

/// Large documents retain source access without an unbounded visual parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProjectionMode {
    /// The body fits the bounded visual parser budget.
    Visual,
    /// Raw editing remains available without constructing a visual projection.
    Source,
}

/// Only proved literal text is initially editable; other syntax stays opaque.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ProjectionNode {
    /// Literal text with no hidden evaluation or formatting delimiters.
    Editable {
        /// Exact UTF-8 source range of this run.
        range: ByteRange,
        /// Display text, identical to this literal source run.
        text: String,
    },
    /// Source kept intact until a tested visual adapter supports it.
    Opaque {
        /// Exact UTF-8 source range of this node.
        range: ByteRange,
        /// Syntax kind or error preventing a proved literal edit.
        reason: String,
    },
}

/// A parse error tied to the source revision and byte range.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceDiagnostic {
    /// Source range producing the diagnostic.
    pub range: ByteRange,
    /// Parser-provided diagnostic, displayed only in authoring views.
    pub message: String,
}

pub(crate) fn project(source: &typst_syntax::Source, revision: u64) -> Projection {
    use typst_syntax::SyntaxKind;
    let mut nodes = Vec::new();
    let mut offset = 0;
    let mut literal_start = None;
    let mut has_text = false;
    for node in source.root().children() {
        let end = offset + node.len();
        if matches!(node.kind(), SyntaxKind::Text | SyntaxKind::Space) {
            literal_start.get_or_insert(offset);
            has_text |= node.kind() == SyntaxKind::Text;
        } else {
            flush_literal(
                source.text(),
                literal_start.take(),
                offset,
                has_text,
                &mut nodes,
            );
            has_text = false;
            push_opaque(&mut nodes, offset, end);
        }
        offset = end;
    }
    flush_literal(source.text(), literal_start, offset, has_text, &mut nodes);
    let mut diagnostics = Vec::new();
    collect_errors(source.root(), 0, &mut diagnostics);
    Projection {
        revision,
        mode: ProjectionMode::Visual,
        byte_length: source.text().len(),
        nodes,
        diagnostics,
    }
}

fn collect_errors(node: &typst_syntax::SyntaxNode, offset: usize, out: &mut Vec<SourceDiagnostic>) {
    if node.kind() == typst_syntax::SyntaxKind::Error {
        for error in node.errors_and_warnings().0 {
            out.push(SourceDiagnostic {
                range: ByteRange {
                    from: offset,
                    to: offset + node.len(),
                },
                message: error.message.to_string(),
            });
        }
    } else if node.diagnosis().errors {
        let mut child_offset = offset;
        for child in node.children() {
            collect_errors(child, child_offset, out);
            child_offset += child.len();
        }
    }
}

fn flush_literal(
    source: &str,
    start: Option<usize>,
    end: usize,
    has_text: bool,
    nodes: &mut Vec<ProjectionNode>,
) {
    let Some(from) = start else {
        return;
    };
    if has_text || (from == 0 && end == source.len() && nodes.is_empty()) {
        nodes.push(ProjectionNode::Editable {
            range: ByteRange { from, to: end },
            text: source[from..end].to_owned(),
        });
    } else {
        // Whitespace between code expressions belongs to the opaque source island.
        push_opaque(nodes, from, end);
    }
}

fn push_opaque(nodes: &mut Vec<ProjectionNode>, from: usize, to: usize) {
    if let Some(ProjectionNode::Opaque { range, .. }) = nodes.last_mut()
        && range.to == from
    {
        range.to = to;
        return;
    }
    nodes.push(ProjectionNode::Opaque {
        range: ByteRange { from, to },
        reason: "unsupported_syntax".into(),
    });
}
