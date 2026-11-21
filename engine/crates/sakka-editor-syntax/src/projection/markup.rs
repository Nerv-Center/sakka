//! Build compact, disjoint blocks from the pinned Typst CST, never from source patterns.
use crate::ByteRange;
use crate::projection::inline::{
    InlineBuilder, ProjectionBudget, call_body, call_name, locate, shadows_supported_calls,
    supported_rule,
};
use crate::projection::media::MediaScope;
use crate::projection::{
    BlockRole, Capability, InlineNode, MapKind, NodeDetails, Projection, ProjectionMode,
    ProjectionNode, SourceDiagnostic,
};
use typst_syntax::{
    Source, SyntaxKind as K, SyntaxNode,
    ast::{self, AstNode},
};

pub(super) fn project(source: &Source, revision: u64) -> Projection {
    let mut nodes = Vec::new();
    let budget = ProjectionBudget::new();
    let mut paragraph = InlineBuilder::new(source.text(), &budget);
    let mut start = 0;
    let mut offset = 0;
    let mut named_calls = true;
    let mut table_insertion_end = source.text().len();
    let mut media = MediaScope::default();
    let mut children = source.root().children().peekable();
    while let Some(node) = children.next() {
        if budget.exhausted.get() {
            break;
        }
        let from = offset;
        offset += node.len();
        // An empty heading/list owns the horizontal part of its next CST space.
        if from < start && node.kind() == K::Space {
            if offset > start {
                paragraph.node(node, start, offset, &[], named_calls, 0);
            }
            continue;
        }
        let from = if node.kind() == K::Parbreak {
            from.max(start)
        } else {
            from
        };
        let expression = if node.kind() == K::Hash {
            if let Some(next) = children.next() {
                offset += next.len();
                next
            } else {
                node
            }
        } else {
            node
        };
        if shadows_supported_calls(expression) {
            if named_calls {
                table_insertion_end = from;
            }
            named_calls = false;
        }
        media.observe(expression, from, offset - expression.len());
        let media_call =
            if expression.kind() == K::FuncCall && standalone(source.text(), from, offset) {
                crate::projection::media::standalone(expression, offset - expression.len(), &media)
            } else {
                None
            };
        let table = if named_calls
            && expression.kind() == K::FuncCall
            && standalone(source.text(), from, offset)
        {
            crate::projection::tables::project(
                source.text(),
                expression,
                offset - expression.len(),
                &budget,
            )
        } else {
            None
        };
        let role = if table.is_some() {
            Some(BlockRole::Table)
        } else if media_call.is_some() {
            Some(BlockRole::Media)
        } else {
            match expression.kind() {
                K::Heading => Some(BlockRole::Heading),
                K::ListItem | K::EnumItem => Some(BlockRole::ListItem),
                K::FuncCall if named_calls && standalone(source.text(), from, offset) => {
                    match call_name(expression) {
                        Some("quote") if call_body(expression, "quote").is_some() => {
                            Some(BlockRole::Quote)
                        }
                        Some("line") if supported_rule(expression) => Some(BlockRole::Rule),
                        _ => None,
                    }
                }
                _ => None,
            }
        };
        if expression.kind() == K::Parbreak || role.is_some() {
            finish(
                &mut nodes,
                start,
                from,
                std::mem::replace(&mut paragraph, InlineBuilder::new(source.text(), &budget)),
                NodeDetails::default(),
            );
            if expression.kind() == K::Parbreak {
                if from == 0 {
                    empty_paragraph(&mut nodes, from);
                }
                paragraph_separator(source.text(), from, offset, &budget, &mut nodes);
                if offset == source.text().len() {
                    empty_paragraph(&mut nodes, offset);
                }
            } else if let Some(table) = table {
                let capabilities = if matches!(
                    table,
                    crate::projection::tables::TableProjection::Literal { .. }
                ) {
                    vec![
                        Capability::TablePaste,
                        Capability::TableRow,
                        Capability::TableColumn,
                        Capability::TableHeader,
                        Capability::TableStyle,
                        Capability::TableDelete,
                    ]
                } else {
                    vec![Capability::TableStyle]
                };
                nodes.push(ProjectionNode::Editable {
                    range: ByteRange { from, to: offset },
                    text: String::new(),
                    details: Some(Box::new(NodeDetails {
                        role: Some(BlockRole::Table),
                        table: Some(table),
                        capabilities: Some(capabilities),
                        ..NodeDetails::default()
                    })),
                });
            } else if let Some(details) = media_call {
                if budget.charge(1 + details.arguments.len()) {
                    nodes.push(ProjectionNode::Editable {
                        range: ByteRange { from, to: offset },
                        text: String::new(),
                        details: Some(Box::new(NodeDetails {
                            role: Some(BlockRole::Media),
                            content_range: Some(ByteRange {
                                from: offset,
                                to: offset,
                            }),
                            capabilities: Some(vec![]),
                            media: Some(details),
                            ..NodeDetails::default()
                        })),
                    });
                }
            } else if let Some(role) = role {
                block(
                    source,
                    expression,
                    from,
                    offset,
                    role,
                    named_calls,
                    &budget,
                    &mut nodes,
                );
            }
            start = extend_empty_prefix(source, &mut nodes, offset, children.peek().copied());
        } else {
            paragraph.node(expression, from, offset, &[], named_calls, 0);
        }
    }
    finish(&mut nodes, start, offset, paragraph, NodeDetails::default());
    if source.text().is_empty() {
        empty_paragraph(&mut nodes, 0);
    }
    let mut diagnostics = Vec::new();
    collect_errors(source.root(), 0, &mut diagnostics);
    let mode = if budget.exhausted.get() {
        nodes.clear();
        ProjectionMode::Source
    } else {
        ProjectionMode::Visual
    };
    Projection {
        revision,
        mode,
        byte_length: source.text().len(),
        nodes,
        diagnostics,
        table_insertion_end: (mode == ProjectionMode::Visual && !source.root().diagnosis().errors)
            .then_some(table_insertion_end),
        can_append_table: mode == ProjectionMode::Visual
            && named_calls
            && !source.root().diagnosis().errors,
        sakka_import: media.import.filter(|_| mode == ProjectionMode::Visual),
        media_insertion_end: media
            .insertion_end
            .filter(|_| mode == ProjectionMode::Visual),
    }
}

// Typst leaves marker-adjacent trailing space outside an empty block's AST.
// Adopt only its proved horizontal prefix so subsequent typing stays after it.
fn extend_empty_prefix(
    source: &Source,
    nodes: &mut [ProjectionNode],
    end: usize,
    following: Option<&SyntaxNode>,
) -> usize {
    let Some(space) = following.filter(|node| matches!(node.kind(), K::Space | K::Parbreak)) else {
        return end;
    };
    let Some(ProjectionNode::Editable {
        range,
        details: Some(details),
        ..
    }) = nodes.last_mut()
    else {
        return end;
    };
    if range.to != end || !matches!(details.role, Some(BlockRole::Heading | BlockRole::ListItem)) {
        return end;
    }
    let Some(content) = details
        .content_range
        .as_mut()
        .filter(|range| range.from == range.to)
    else {
        return end;
    };
    let horizontal = source.text()[end..end + space.len()]
        .chars()
        .take_while(|c| c.is_whitespace() && *c != '\r' && *c != '\n')
        .map(char::len_utf8)
        .sum::<usize>();
    let next = end + horizontal;
    range.to = next;
    content.from = next;
    content.to = next;
    if let Some(prefix) = details.prefix_range.as_mut() {
        prefix.to = next;
    }
    next
}

// Only a CST Parbreak can prove these otherwise invisible writing positions.
// Stream its line endings and charge both added partitions against the node budget.
fn paragraph_separator(
    text: &str,
    from: usize,
    to: usize,
    budget: &ProjectionBudget,
    nodes: &mut Vec<ProjectionNode>,
) {
    let raw = text.as_bytes();
    let mut offset = from;
    let mut start = from;
    let mut lines = 0;
    let mut caret = from;
    while offset < to {
        let byte = raw[offset];
        offset += 1;
        if byte == b'\r' && offset < to && raw[offset] == b'\n' {
            offset += 1;
        }
        if byte != b'\r' && byte != b'\n' {
            continue;
        }
        lines += 1;
        if lines >= 3 && lines % 2 == 1 {
            if !budget.charge(2) {
                return;
            }
            opaque(nodes, start, caret);
            empty_paragraph(nodes, caret);
            start = caret;
        } else if lines % 2 == 0 {
            caret = offset;
        }
    }
    opaque(nodes, start, to);
}

fn empty_paragraph(nodes: &mut Vec<ProjectionNode>, at: usize) {
    nodes.push(ProjectionNode::Editable {
        range: ByteRange { from: at, to: at },
        text: String::new(),
        details: None,
    });
}

fn block(
    source: &Source,
    node: &SyntaxNode,
    from: usize,
    to: usize,
    role: BlockRole,
    named_calls: bool,
    budget: &ProjectionBudget,
    nodes: &mut Vec<ProjectionNode>,
) {
    if node.diagnosis().errors {
        opaque(nodes, from, to);
        return;
    }
    if !budget.charge(1) {
        return;
    }
    let mut details = NodeDetails {
        role: Some(role),
        ..NodeDetails::default()
    };
    if role == BlockRole::Rule {
        details.content_range = Some(ByteRange { from: to, to });
        details.capabilities = Some(vec![]);
        nodes.push(ProjectionNode::Editable {
            range: ByteRange { from, to },
            text: String::new(),
            details: Some(Box::new(details)),
        });
        return;
    }
    let body = match role {
        BlockRole::Heading => {
            let heading = node
                .cast::<ast::Heading>()
                .expect("the heading role is given only to Heading nodes");
            let level = heading.depth().get();
            if level > 3 {
                opaque(nodes, from, to);
                return;
            }
            details.level = Some(level);
            heading.body().to_untyped()
        }
        BlockRole::ListItem => {
            details.ordered = Some(node.kind() == K::EnumItem);
            if let Some(item) = node.cast::<ast::EnumItem>() {
                details.number = item.number();
                item.body().to_untyped()
            } else {
                node.cast::<ast::ListItem>()
                    .expect("the list item role is given only to list and enum items")
                    .body()
                    .to_untyped()
            }
        }
        BlockRole::Quote => call_body(node, "quote")
            .expect("the quote role is given only when the quote call has a body")
            .to_untyped(),
        BlockRole::Rule | BlockRole::Table | BlockRole::Media => unreachable!(),
    };
    let Some(content) = locate(node, to - node.len(), body).map(|from| ByteRange {
        from,
        to: from + body.len(),
    }) else {
        opaque(nodes, from, to);
        return;
    };
    if body.children().any(|node| {
        matches!(
            node.kind(),
            K::Heading | K::ListItem | K::EnumItem | K::Parbreak
        )
    }) {
        opaque(nodes, from, to);
        return;
    }
    details.content_range = Some(content.clone());
    if role != BlockRole::Quote {
        details.prefix_range = Some(ByteRange {
            from,
            to: content.from,
        });
    }
    let mut builder = InlineBuilder::new(source.text(), budget);
    builder.literal = body.is_empty();
    builder.children(body, content.from, &[], named_calls, 0);
    if role == BlockRole::Quote {
        builder.comments_outside(node, to - node.len(), &content);
    }
    finish(nodes, from, to, builder, details);
}

fn finish(
    nodes: &mut Vec<ProjectionNode>,
    from: usize,
    to: usize,
    mut builder: InlineBuilder<'_>,
    mut details: NodeDetails,
) {
    if from == to {
        return;
    }
    let blank = !builder.runs.is_empty()
        && builder.trivia.is_empty()
        && builder
            .runs
            .iter()
            .all(|run| matches!(run, InlineNode::Text { .. }));
    if !builder.literal && !blank {
        opaque(nodes, from, to);
        return;
    }
    if builder.ambiguous || !builder.trivia.is_empty() {
        details.capabilities = Some(vec![Capability::Replace]);
    } else if matches!(details.role, Some(BlockRole::ListItem | BlockRole::Quote)) {
        details.capabilities = Some(vec![
            Capability::Replace,
            Capability::Paragraph,
            Capability::Break,
            Capability::InlineMark,
            Capability::Link,
        ]);
    }
    let content = details
        .content_range
        .as_ref()
        .cloned()
        .unwrap_or(ByteRange { from, to });
    let compact = builder.runs.len() == 1
        && matches!(&builder.runs[0], InlineNode::Text { range, maps, marks, .. }
        if *range == content && marks.is_empty() && maps.len() == 1 && maps[0].kind == MapKind::Identity);
    let text = if compact {
        let InlineNode::Text { text, .. } = builder
            .runs
            .pop()
            .expect("compact holds only when there is exactly one run")
        else {
            unreachable!()
        };
        text
    } else {
        builder.display()
    };
    details.children = builder.runs;
    details.trivia = builder.trivia;
    let details = (details != NodeDetails::default()).then(|| Box::new(details));
    nodes.push(ProjectionNode::Editable {
        range: ByteRange { from, to },
        text,
        details,
    });
}

fn opaque(nodes: &mut Vec<ProjectionNode>, from: usize, to: usize) {
    if from == to {
        return;
    }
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
fn standalone(text: &str, from: usize, to: usize) -> bool {
    text[..from]
        .rsplit(['\r', '\n'])
        .next()
        .is_some_and(|line| line.trim().is_empty())
        && text[to..]
            .split(['\r', '\n'])
            .next()
            .is_some_and(|line| line.trim().is_empty())
}
fn collect_errors(node: &SyntaxNode, offset: usize, out: &mut Vec<SourceDiagnostic>) {
    if out.len() >= 256 {
        return;
    }
    if node.kind() == K::Error {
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
        let mut at = offset;
        for child in node.children() {
            collect_errors(child, at, out);
            at += child.len();
        }
    }
}
