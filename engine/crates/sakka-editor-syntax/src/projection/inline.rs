//! Decode only CST-proved literal runs; unknown expressions remain indivisible.
use crate::ByteRange;
use crate::projection::{InlineMark, InlineNode, LiteralMap, MapKind, MarkKind};
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use typst_syntax::{
    SyntaxKind as K, SyntaxNode,
    ast::{self, AstNode},
};

pub(super) struct ProjectionBudget {
    remaining: Cell<usize>,
    pub exhausted: Cell<bool>,
    table_cells: Cell<usize>,
    sources: RefCell<BTreeSet<String>>,
}
impl ProjectionBudget {
    pub fn new() -> Self {
        Self {
            remaining: Cell::new(16_384),
            exhausted: Cell::new(false),
            table_cells: Cell::new(20_000),
            sources: RefCell::new(BTreeSet::new()),
        }
    }
    pub fn table_cell(&self) -> bool {
        if self.exhausted.get() || self.table_cells.get() == 0 {
            self.exhausted.set(true);
            return false;
        }
        self.table_cells.set(self.table_cells.get() - 1);
        true
    }
    pub fn source_binding(&self, id: &str) -> bool {
        let mut sources = self.sources.borrow_mut();
        if !sources.contains(id) && sources.len() >= 32 {
            self.exhausted.set(true);
            return false;
        }
        sources.insert(id.into());
        true
    }
    pub fn charge(&self, count: usize) -> bool {
        if self.exhausted.get() || count > self.remaining.get() {
            self.exhausted.set(true);
            return false;
        }
        self.remaining.set(self.remaining.get() - count);
        true
    }
}

pub(super) struct InlineBuilder<'a> {
    budget: &'a ProjectionBudget,
    source: &'a str,
    pub runs: Vec<InlineNode>,
    pub trivia: Vec<ByteRange>,
    pub literal: bool,
    pub ambiguous: bool,
    display_len: usize,
}
impl<'a> InlineBuilder<'a> {
    pub fn new(source: &'a str, budget: &'a ProjectionBudget) -> Self {
        Self {
            budget,
            source,
            runs: vec![],
            trivia: vec![],
            literal: false,
            ambiguous: false,
            display_len: 0,
        }
    }
    pub fn display(&self) -> String {
        let mut result = String::new();
        for run in &self.runs {
            match run {
                InlineNode::Text { text, .. } => result.push_str(text),
                InlineNode::Break { .. } => result.push('\n'),
                InlineNode::Opaque { .. } => result.push('\u{fffc}'),
            }
        }
        result
    }
    pub fn children(
        &mut self,
        node: &SyntaxNode,
        mut offset: usize,
        marks: &[InlineMark],
        named_calls: bool,
        depth: usize,
    ) {
        let mut named_calls = named_calls;
        let mut children = node.children();
        while let Some(child) = children.next() {
            let from = offset;
            offset += child.len();
            let child = if child.kind() == K::Hash {
                if let Some(next) = children.next() {
                    offset += next.len();
                    next
                } else {
                    child
                }
            } else {
                child
            };
            if shadows_supported_calls(child) {
                named_calls = false;
            }
            self.node(child, from, offset, marks, named_calls, depth);
        }
    }
    pub fn node(
        &mut self,
        node: &SyntaxNode,
        from: usize,
        to: usize,
        marks: &[InlineMark],
        named_calls: bool,
        depth: usize,
    ) {
        if self.budget.exhausted.get() {
            return;
        }
        if node.diagnosis().errors || depth > 32 {
            self.opaque(from, to);
            return;
        }
        let range = ByteRange { from, to };
        match node.kind() {
            // A typed apostrophe or quote is its own source text; Typst only
            // chooses its curly form when rendering.
            K::Text | K::SmartQuote => {
                self.literal = true;
                self.text(&self.source[from..to], range, MapKind::Identity, marks);
            }
            K::Space => {
                let raw = &self.source[from..to];
                self.text(
                    " ",
                    range,
                    if raw == " " {
                        MapKind::Identity
                    } else {
                        MapKind::Space
                    },
                    marks,
                );
            }
            K::Escape => {
                self.literal = true;
                self.text(
                    &node
                        .cast::<ast::Escape>()
                        .expect("an Escape node casts to ast::Escape")
                        .get()
                        .to_string(),
                    range,
                    MapKind::Escape,
                    marks,
                );
            }
            K::Shorthand => {
                self.literal = true;
                self.text(
                    &node
                        .cast::<ast::Shorthand>()
                        .expect("a Shorthand node casts to ast::Shorthand")
                        .get()
                        .to_string(),
                    range,
                    MapKind::Escape,
                    marks,
                );
            }
            K::LineComment | K::BlockComment => {
                if self.budget.charge(1) {
                    self.trivia.push(range);
                }
            }
            K::Strong | K::Emph => {
                let body = if node.kind() == K::Strong {
                    node.cast::<ast::Strong>()
                        .expect("a Strong node casts to ast::Strong")
                        .body()
                } else {
                    node.cast::<ast::Emph>()
                        .expect("an Emph node casts to ast::Emph")
                        .body()
                };
                self.marked(
                    node,
                    to - node.len(),
                    range,
                    body.to_untyped(),
                    if node.kind() == K::Strong {
                        MarkKind::Strong
                    } else {
                        MarkKind::Emphasis
                    },
                    None,
                    marks,
                    named_calls,
                    depth,
                );
            }
            K::Raw => {
                let children: Vec<_> = node.children().collect();
                if children.len() == 3
                    && children[0].kind() == K::RawDelim
                    && children[0].len() == 1
                    && children[1].kind() == K::Text
                    && children[2].kind() == K::RawDelim
                    && children[2].len() == 1
                {
                    let content = ByteRange {
                        from: from + 1,
                        to: to - 1,
                    };
                    let mut next_marks = marks.to_vec();
                    next_marks.push(InlineMark {
                        kind: MarkKind::Code,
                        range,
                        content_range: content.clone(),
                        href: None,
                    });
                    self.literal = true;
                    self.text(
                        &self.source[content.from..content.to],
                        content,
                        MapKind::Identity,
                        &next_marks,
                    );
                } else {
                    self.opaque(from, to);
                }
            }
            K::Linebreak => {
                if !self.budget.charge(1) {
                    return;
                }
                self.runs.push(InlineNode::Break { range });
                self.display_len = 0;
                self.literal = true;
            }
            K::FuncCall if named_calls => {
                if call_name(node) == Some("linebreak")
                    && node
                        .cast::<ast::FuncCall>()
                        .expect("call_name matched, so the node is a function call")
                        .args()
                        .items()
                        .next()
                        .is_none()
                {
                    self.comments_outside(node, to - node.len(), &ByteRange { from: to, to });
                    if !self.budget.charge(1) {
                        return;
                    }
                    self.runs.push(InlineNode::Break { range });
                    self.display_len = 0;
                    self.literal = true;
                } else if let Some((href, body)) = literal_link(node) {
                    self.marked(
                        node,
                        to - node.len(),
                        range,
                        body.to_untyped(),
                        MarkKind::Link,
                        Some(href),
                        marks,
                        named_calls,
                        depth,
                    );
                } else {
                    self.opaque(from, to);
                }
            }
            _ => self.opaque(from, to),
        }
    }
    fn marked(
        &mut self,
        node: &SyntaxNode,
        offset: usize,
        range: ByteRange,
        body: &SyntaxNode,
        kind: MarkKind,
        href: Option<String>,
        marks: &[InlineMark],
        named_calls: bool,
        depth: usize,
    ) {
        let Some(from) = locate(node, offset, body) else {
            self.opaque(range.from, range.to);
            return;
        };
        let content = ByteRange {
            from,
            to: from + body.len(),
        };
        if body.children().any(|node| {
            matches!(
                node.kind(),
                K::Parbreak | K::Heading | K::ListItem | K::EnumItem
            )
        }) {
            self.opaque(range.from, range.to);
            return;
        }
        self.comments_outside(node, offset, &content);
        let mut next = marks.to_vec();
        next.push(InlineMark {
            kind,
            range,
            content_range: content,
            href,
        });
        if body.is_empty() {
            self.literal = true;
            self.text("", ByteRange { from, to: from }, MapKind::Identity, &next);
        } else {
            self.children(body, from, &next, named_calls, depth + 1);
        }
    }
    fn text(&mut self, value: &str, range: ByteRange, kind: MapKind, marks: &[InlineMark]) {
        let width = value.encode_utf16().count();
        if let Some(InlineNode::Text {
            range: prior,
            text,
            maps,
            marks: prior_marks,
        }) = self.runs.last_mut()
            && prior.to == range.from
            && prior_marks == marks
        {
            let start = self.display_len;
            prior.to = range.to;
            text.push_str(value);
            if kind == MapKind::Identity
                && let Some(last) = maps.last_mut()
                && last.kind == kind
                && last.range.to == range.from
            {
                last.range.to = range.to;
                last.display.to += width;
            } else if self.budget.charge(1) {
                maps.push(LiteralMap {
                    kind,
                    range,
                    display: ByteRange {
                        from: start,
                        to: start + width,
                    },
                });
            }
            self.display_len += width;
        } else {
            let cost =
                usize::from(!self.runs.is_empty() || kind != MapKind::Identity) + marks.len();
            if !self.budget.charge(cost) {
                return;
            }
            self.runs.push(InlineNode::Text {
                range: range.clone(),
                text: value.into(),
                maps: vec![LiteralMap {
                    kind,
                    range,
                    display: ByteRange { from: 0, to: width },
                }],
                marks: marks.to_vec(),
            });
            self.display_len = width;
        }
    }
    fn opaque(&mut self, from: usize, to: usize) {
        self.ambiguous = true;
        self.display_len = 0;
        if let Some(InlineNode::Opaque { range, .. }) = self.runs.last_mut()
            && range.to == from
        {
            range.to = to;
            return;
        }
        if !self.budget.charge(1) {
            return;
        }
        self.runs.push(InlineNode::Opaque {
            range: ByteRange { from, to },
            reason: "unsupported_syntax".into(),
        });
    }
    pub fn comments_outside(&mut self, node: &SyntaxNode, offset: usize, content: &ByteRange) {
        if offset >= content.from && offset + node.len() <= content.to {
            return;
        }
        if matches!(node.kind(), K::LineComment | K::BlockComment) {
            if self.budget.charge(1) {
                self.trivia.push(ByteRange {
                    from: offset,
                    to: offset + node.len(),
                });
            }
        } else {
            let mut at = offset;
            for child in node.children() {
                self.comments_outside(child, at, content);
                at += child.len();
            }
        }
    }
}

pub(super) fn locate(node: &SyntaxNode, offset: usize, target: &SyntaxNode) -> Option<usize> {
    if std::ptr::eq(node, target) {
        return Some(offset);
    }
    let mut at = offset;
    for child in node.children() {
        if let Some(found) = locate(child, at, target) {
            return Some(found);
        }
        at += child.len();
    }
    None
}
pub(super) fn call_name(node: &SyntaxNode) -> Option<&str> {
    let ast::Expr::Ident(ident) = node.cast::<ast::FuncCall>()?.callee() else {
        return None;
    };
    Some(ident.get().as_str())
}
pub(super) fn call_body<'a>(node: &'a SyntaxNode, name: &str) -> Option<ast::Markup<'a>> {
    if call_name(node)? != name {
        return None;
    }
    let mut args = node.cast::<ast::FuncCall>()?.args().items();
    let ast::Arg::Pos(ast::Expr::ContentBlock(body)) = args.next()? else {
        return None;
    };
    if args.next().is_some() {
        return None;
    }
    Some(body.body())
}
fn literal_link(node: &SyntaxNode) -> Option<(String, ast::Markup<'_>)> {
    if call_name(node)? != "link" {
        return None;
    }
    let mut args = node.cast::<ast::FuncCall>()?.args().items();
    let ast::Arg::Pos(ast::Expr::Str(destination)) = args.next()? else {
        return None;
    };
    let ast::Arg::Pos(ast::Expr::ContentBlock(body)) = args.next()? else {
        return None;
    };
    if args.next().is_some() {
        return None;
    }
    let href = destination.get().to_string();
    let lower = href.to_ascii_lowercase();
    if !(lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("mailto:"))
        || href
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return None;
    }
    Some((href, body.body()))
}
pub(super) fn supported_rule(node: &SyntaxNode) -> bool {
    let Some(call) = node.cast::<ast::FuncCall>() else {
        return false;
    };
    let mut args = call.args().items();
    let Some(ast::Arg::Named(arg)) = args.next() else {
        return false;
    };
    arg.name().get().as_str() == "length"
        && arg.expr().to_untyped().kind() == K::Numeric
        && arg.expr().to_untyped().leaf_text().as_str() == "100%"
        && args.next().is_none()
}

pub(super) fn shadows_supported_calls(node: &SyntaxNode) -> bool {
    let supported = |name: &str| {
        matches!(
            name,
            "link"
                | "linebreak"
                | "quote"
                | "line"
                | "table"
                | "csv"
                | "calc"
                | "luma"
                | "rgb"
                | "left"
                | "center"
                | "right"
        )
    };
    if let Some(binding) = node.cast::<ast::LetBinding>() {
        return node.diagnosis().errors
            || binding
                .kind()
                .bindings()
                .iter()
                .any(|name| supported(name.get().as_str()));
    }
    if let Some(import) = node.cast::<ast::ModuleImport>() {
        if node.diagnosis().errors {
            return true;
        }
        return match import.imports() {
            Some(ast::Imports::Wildcard) => true,
            Some(ast::Imports::Items(items)) => items
                .iter()
                .any(|item| supported(item.bound_name().get().as_str())),
            None => import.new_name().map_or_else(
                || {
                    import
                        .bare_name()
                        .map_or(true, |name| supported(name.as_str()))
                },
                |name| supported(name.get().as_str()),
            ),
        };
    }
    false
}
