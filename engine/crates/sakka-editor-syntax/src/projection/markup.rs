//! Build compact, disjoint blocks from the pinned Typst CST, never from source patterns.
use crate::ByteRange;
use crate::projection::inline::{
    InlineBuilder, ProjectionBudget, call_body, call_name, locate, shadows_supported_calls,
    supported_rule,
};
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
    let mut children = source.root().children().peekable();
    while let Some(node) = children.next() {
        if budget.exhausted.get() {
            break;
        }
        let from = offset;
        offset += node.len();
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
            named_calls = false;
        }
        let role = match expression.kind() {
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
                opaque(&mut nodes, from, offset);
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
            start = offset;
        } else {
            paragraph.node(expression, from, offset, &[], named_calls, 0);
        }
    }
    finish(&mut nodes, start, offset, paragraph, NodeDetails::default());
    if source.text().is_empty() {
        nodes.push(ProjectionNode::Editable {
            range: ByteRange { from: 0, to: 0 },
            text: String::new(),
            details: None,
        });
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
    }
}

#[allow(clippy::too_many_arguments)]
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
            let heading = node.cast::<ast::Heading>().unwrap();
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
                node.cast::<ast::ListItem>().unwrap().body().to_untyped()
            }
        }
        BlockRole::Quote => call_body(node, "quote").unwrap().to_untyped(),
        BlockRole::Rule => unreachable!(),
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
    let mut builder = InlineBuilder::new(source.text(), &budget);
    builder.literal = body.len() == 0;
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
        let InlineNode::Text { text, .. } = builder.runs.pop().unwrap() else {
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
