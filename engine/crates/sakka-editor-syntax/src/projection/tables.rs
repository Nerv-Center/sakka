//! Bounded rectangular tables and exact source bindings proved from the Typst CST.
use crate::ByteRange;
use crate::projection::inline::{InlineBuilder, ProjectionBudget, locate};
use crate::projection::{InlineNode, LiteralMap, MapKind};
use serde::{Deserialize, Serialize};
use typst_syntax::{
    SyntaxKind as K, SyntaxNode,
    ast::{self, AstNode},
};

mod forms;
mod style;
mod synced;

/// A literal grid or the supported immutable CSV source form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TableProjection {
    /// Header cells occur once, first in the row-major cell array.
    Literal {
        /// Shared argument and style boundaries.
        #[serde(flatten)]
        details: TableDetails,
        /// All rectangular cells, including the optional first header row.
        cells: Vec<TableCell>,
        /// The header wrapper, without a duplicate list of cells.
        #[serde(skip_serializing_if = "Option::is_none")]
        header: Option<TableHeader>,
    },
    /// Cells derive from one source-owned snapshot and are never editable here.
    Synced {
        /// Shared argument and style boundaries.
        #[serde(flatten)]
        details: TableDetails,
        /// Canonical lowercase UUID in the literal virtual CSV path.
        #[serde(rename = "bindingId")]
        binding_id: String,
        /// The exact guarded header variant.
        header: bool,
        /// Entire data spread, including the spread operator.
        #[serde(rename = "dataRange")]
        data_range: ByteRange,
    },
}

/// Table arguments retained separately from cell data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableDetails {
    /// Constant positive column count, bounded at 64.
    pub columns: usize,
    /// Only the integer token, excluding name and comments.
    pub columns_range: ByteRange,
    /// Inside the table call's parentheses.
    pub args_range: ByteRange,
    /// Whether the last outer argument has a comma.
    pub trailing_comma: bool,
    /// Explicit supported style arguments, retaining source order.
    pub presentation: Vec<TablePresentation>,
    /// Comments outside cell bodies; no implied deletion ownership.
    pub trivia: Vec<ByteRange>,
}

/// One literal content-block argument.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableCell {
    /// Includes the opening and closing content brackets.
    pub range: ByteRange,
    /// Inside those brackets.
    pub content_range: ByteRange,
    /// Literal display value, with explicit breaks as newlines.
    pub text: String,
    /// Omitted for one identity-mapped run covering contentRange.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<InlineNode>,
    /// Retained comments within this cell.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trivia: Vec<ByteRange>,
    /// Following comma token in this cell's argument list, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comma: Option<ByteRange>,
}

/// A single complete first-row header wrapper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableHeader {
    /// Entire table.header call.
    pub range: ByteRange,
    /// Inside its parentheses; cells are stored only in the parent table.
    pub args_range: ByteRange,
    /// Last header cell has a comma before the closing parenthesis.
    pub trailing_comma: bool,
    /// Following outer comma token, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comma: Option<ByteRange>,
}

/// One named style argument; source spelling is never reconstructed from value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TablePresentation {
    /// Supported table argument name.
    pub name: String,
    /// Whole named argument, excluding its following comma.
    pub range: ByteRange,
    /// Only the value expression.
    pub value_range: ByteRange,
    /// A normalized, bounded presentation value.
    pub value: TableStyleValue,
    /// Following comma token, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comma: Option<ByteRange>,
}

/// No expression evaluator: these are literal values and two exact shipped presets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TableStyleValue {
    /// Literal none.
    None,
    /// The fixed half-point grey grid stroke.
    GridStroke,
    /// The exact alternating-row fill closure.
    Striped,
    /// A finite nonnegative literal length.
    Length {
        /// Normalized decimal value, kept as text for an equality-stable wire type.
        value: String,
        /// One of pt, mm, cm, in or em.
        unit: String,
    },
    /// Literal luma percentage.
    Luma {
        /// Normalized decimal percentage, zero through 100.
        value: String,
    },
    /// Literal RGB hex color.
    Color {
        /// Lowercase hash-prefixed three- or six-digit hex.
        value: String,
    },
    /// One horizontal alignment constant.
    Align {
        /// left, center or right.
        value: String,
    },
}

struct Argument<'a> {
    ast: ast::Arg<'a>,
    range: ByteRange,
    comma: Option<ByteRange>,
}

pub(super) fn project(
    source: &str,
    node: &SyntaxNode,
    offset: usize,
    budget: &ProjectionBudget,
) -> Option<TableProjection> {
    if node.diagnosis().errors {
        return None;
    }
    let call = node.cast::<ast::FuncCall>()?;
    if !forms::ident(call.callee(), "table") {
        return None;
    }
    let args = call.args();
    let args_offset = locate(node, offset, args.to_untyped())?;
    let args_range = argument_bounds(args, args_offset)?;
    let (argument_list, mut trivia) = arguments(args, args_offset, budget)?;
    let mut columns = None;
    let mut presentation = Vec::new();
    let mut cells = Vec::new();
    let mut header = None;
    let mut header_count = 0;
    let mut source_binding = None;
    let mut names = std::collections::HashSet::new();
    for argument in argument_list {
        match argument.ast {
            ast::Arg::Named(named) => {
                let name = named.name().get().to_string();
                if !names.insert(name.clone()) {
                    return None;
                }
                let value = named.expr();
                let at = locate(named.to_untyped(), argument.range.from, value.to_untyped())?;
                let value_range = ByteRange {
                    from: at,
                    to: at + value.to_untyped().len(),
                };
                comments(
                    named.to_untyped(),
                    argument.range.from,
                    &mut trivia,
                    budget,
                    0,
                )?;
                if name == "columns" {
                    let ast::Expr::Int(number) = value else {
                        return None;
                    };
                    let count = usize::try_from(number.get()).ok()?;
                    if !(1..=64).contains(&count) {
                        return None;
                    }
                    columns = Some((count, value_range));
                } else {
                    let value = style::recognize(&name, value)?;
                    if !budget.charge(1) {
                        return None;
                    }
                    presentation.push(TablePresentation {
                        name,
                        range: argument.range,
                        value_range,
                        value,
                        comma: argument.comma,
                    });
                }
            }
            ast::Arg::Pos(ast::Expr::ContentBlock(body)) => {
                if source_binding.is_some() || cells.len() >= 20_000 {
                    return None;
                }
                cells.push(cell(source, body, argument.range, argument.comma, budget)?);
            }
            ast::Arg::Pos(ast::Expr::FuncCall(call))
                if forms::field(call.callee(), "table", "header") =>
            {
                if header.is_some() || !cells.is_empty() || source_binding.is_some() {
                    return None;
                }
                let args = call.args();
                let at = locate(call.to_untyped(), argument.range.from, args.to_untyped())?;
                let args_range = argument_bounds(args, at)?;
                let (arguments, header_trivia) = arguments(args, at, budget)?;
                trivia.extend(header_trivia);
                comments(
                    call.callee().to_untyped(),
                    argument.range.from,
                    &mut trivia,
                    budget,
                    0,
                )?;
                for argument in arguments {
                    let ast::Arg::Pos(ast::Expr::ContentBlock(body)) = argument.ast else {
                        return None;
                    };
                    if cells.len() >= 64 {
                        return None;
                    }
                    cells.push(cell(source, body, argument.range, argument.comma, budget)?);
                }
                header_count = cells.len();
                header = Some(TableHeader {
                    range: argument.range,
                    args_range,
                    trailing_comma: args.trailing_comma(),
                    comma: argument.comma,
                });
            }
            ast::Arg::Spread(spread) => {
                if source_binding.is_some() || header.is_some() || !cells.is_empty() {
                    return None;
                }
                let (binding_id, header) = synced::recognize(spread.expr())?;
                source_binding = Some((binding_id, header, argument.range));
            }
            _ => return None,
        }
    }
    let (columns, columns_range) = columns?;
    let details = TableDetails {
        columns,
        columns_range,
        args_range,
        trailing_comma: args.trailing_comma(),
        presentation,
        trivia,
    };
    if let Some((binding_id, header, data_range)) = source_binding {
        if !budget.source_binding(&binding_id) {
            return None;
        }
        return Some(TableProjection::Synced {
            details,
            binding_id,
            header,
            data_range,
        });
    }
    if cells.is_empty()
        || cells.len() % columns != 0
        || cells.len() / columns > 1000
        || header.is_some() && header_count != columns
    {
        return None;
    }
    Some(TableProjection::Literal {
        details,
        cells,
        header,
    })
}

fn argument_bounds(args: ast::Args<'_>, offset: usize) -> Option<ByteRange> {
    let node = args.to_untyped();
    if node.children().next()?.kind() != K::LeftParen
        || node.children().last()?.kind() != K::RightParen
    {
        return None;
    }
    Some(ByteRange {
        from: offset + 1,
        to: offset + node.len() - 1,
    })
}

fn arguments<'a>(
    args: ast::Args<'a>,
    mut offset: usize,
    budget: &ProjectionBudget,
) -> Option<(Vec<Argument<'a>>, Vec<ByteRange>)> {
    let mut arguments: Vec<Argument<'a>> = Vec::new();
    let mut trivia = Vec::new();
    for child in args.to_untyped().children() {
        let range = ByteRange {
            from: offset,
            to: offset + child.len(),
        };
        offset += child.len();
        if let Some(ast) = child.cast::<ast::Arg>() {
            arguments.push(Argument {
                ast,
                range,
                comma: None,
            });
        } else if child.kind() == K::Comma {
            let previous = arguments.last_mut()?;
            if previous.comma.is_some() {
                return None;
            }
            previous.comma = Some(range);
        } else if matches!(child.kind(), K::LineComment | K::BlockComment) {
            if !budget.charge(1) {
                return None;
            }
            trivia.push(range);
        }
    }
    Some((arguments, trivia))
}

fn cell(
    source: &str,
    body: ast::ContentBlock<'_>,
    range: ByteRange,
    comma: Option<ByteRange>,
    budget: &ProjectionBudget,
) -> Option<TableCell> {
    if !budget.table_cell() {
        return None;
    }
    let markup = body.body().to_untyped();
    let from = locate(body.to_untyped(), range.from, markup)?;
    let content_range = ByteRange {
        from,
        to: from + markup.len(),
    };
    let raw = &source[content_range.from..content_range.to];
    let identity = markup.children().all(|node| {
        node.kind() == K::Text || node.kind() == K::Space && node.leaf_text().as_str() == " "
    });
    if identity {
        if raw.len() > 16_384 {
            return None;
        }
        return Some(TableCell {
            range,
            content_range,
            text: raw.into(),
            children: vec![],
            trivia: vec![],
            comma,
        });
    }
    if markup.children().any(|node| {
        matches!(
            node.kind(),
            K::Parbreak | K::Heading | K::ListItem | K::EnumItem
        )
    }) {
        return None;
    }
    let mut builder = InlineBuilder::new(source, budget);
    builder.children(markup, from, &[], true, 0);
    if builder.ambiguous
        || builder
            .runs
            .iter()
            .any(|run| matches!(run, InlineNode::Opaque { .. }))
    {
        return None;
    }
    let text = builder.display();
    if text.len() > 16_384 {
        return None;
    }
    if builder.runs.is_empty() {
        let point = ByteRange {
            from: content_range.to,
            to: content_range.to,
        };
        builder.runs.push(InlineNode::Text {
            range: point.clone(),
            text: String::new(),
            marks: vec![],
            maps: vec![LiteralMap {
                kind: MapKind::Identity,
                range: point,
                display: ByteRange { from: 0, to: 0 },
            }],
        });
    }
    Some(TableCell {
        range,
        content_range,
        text,
        children: builder.runs,
        trivia: builder.trivia,
        comma,
    })
}

fn comments(
    node: &SyntaxNode,
    offset: usize,
    output: &mut Vec<ByteRange>,
    budget: &ProjectionBudget,
    depth: usize,
) -> Option<()> {
    if depth > 32 {
        return None;
    }
    if matches!(node.kind(), K::LineComment | K::BlockComment) {
        if !budget.charge(1) {
            return None;
        }
        output.push(ByteRange {
            from: offset,
            to: offset + node.len(),
        });
    } else {
        let mut at = offset;
        for child in node.children() {
            comments(child, at, output, budget, depth + 1)?;
            at += child.len();
        }
    }
    Some(())
}
