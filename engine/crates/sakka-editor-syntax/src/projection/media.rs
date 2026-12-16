//! Media blocks: top-level `#media(...)` and `#youtube(...)` calls that the
//! writing view may show and edit.
//!
//! A call is proved only when a `sakka.typ` import binds its name unrenamed,
//! no later binding or assignment replaces it, and every argument is a literal
//! from a fixed list. Each argument carries the byte ranges an editor needs to
//! change or remove it without touching the others. This module does not
//! resolve media paths or check that a file exists, and it never accepts
//! `#image`: the compiler resolves only `sakka.typ` and CSV data files, so an
//! image path there fails to compile. Anything it cannot prove stays source.
use crate::ByteRange;
use serde::{Deserialize, Serialize};
use typst_syntax::{
    SyntaxKind as K, SyntaxNode,
    ast::{self, AstNode},
};

const SAKKA_MODULE: &str = "sakka.typ";
const CALLS: [&str; 2] = ["media", "youtube"];
const VIDEO_EXTENSIONS: [&str; 5] = [".mp4", ".webm", ".mov", ".ogg", ".ogv"];

/// One proved media call and the source ranges of its arguments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaDetails {
    /// The function the source calls.
    pub call: MediaCall,
    /// What the call shows.
    pub kind: MediaKind,
    /// The first, positional argument.
    pub source: MediaSource,
    /// Named arguments in source order.
    pub arguments: Vec<MediaArgument>,
    /// End of the last argument, where a new `, name: value` goes.
    pub append_at: usize,
}

/// The `sakka.typ` functions that draw media.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaCall {
    /// `#media(path, ..)`.
    Media,
    /// `#youtube(url-or-id, ..)`.
    Youtube,
}

/// What a media call shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaKind {
    /// A `#media` path without a video extension.
    Image,
    /// A `#media` path ending in a video extension, in any case.
    Video,
    /// A `#youtube` call.
    Youtube,
}

/// The string literal naming the media.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSource {
    /// The decoded string.
    pub value: String,
    /// The literal including its quotes.
    pub value_range: ByteRange,
}

/// One named argument with a literal value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaArgument {
    /// The argument name.
    pub name: ArgumentName,
    /// `name: value`.
    pub range: ByteRange,
    /// The value expression alone.
    pub value_range: ByteRange,
    /// The argument with the comma and whitespace before it.
    pub remove_range: ByteRange,
    /// The literal value.
    pub value: MediaValue,
}

/// Named arguments the view can edit; `#youtube` takes only the sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArgumentName {
    /// Alternative text.
    Alt,
    /// Caption below the media.
    Caption,
    /// Marks the image as decorative.
    Decorative,
    /// Width.
    Width,
    /// Height.
    Height,
    /// Object fit.
    Fit,
    /// Image scaling.
    Scaling,
    /// Horizontal alignment.
    Align,
}

/// A literal argument value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MediaValue {
    /// A decoded string literal.
    String {
        /// The decoded text.
        value: String,
    },
    /// A percentage such as `50%`.
    Ratio {
        /// The number before `%`.
        percent: f64,
    },
    /// An absolute or font-relative length.
    Length {
        /// The number before the unit.
        value: f64,
        /// The unit.
        unit: LengthUnit,
    },
    /// `auto`.
    Auto,
    /// `none`.
    None,
    /// `left`, `center` or `right`.
    Align {
        /// The alignment.
        value: Alignment,
    },
    /// A content block of plain text.
    Content {
        /// The text, with each source whitespace run shown as one space.
        text: String,
    },
    /// `true` or `false`.
    Bool {
        /// The value.
        value: bool,
    },
}

/// Length units the view understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LengthUnit {
    /// Points.
    Pt,
    /// Millimetres.
    Mm,
    /// Centimetres.
    Cm,
    /// Inches.
    In,
    /// Font size.
    Em,
}

/// Horizontal alignments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Alignment {
    /// `left`.
    Left,
    /// `center`.
    Center,
    /// `right`.
    Right,
}

/// The first top-level `#import "sakka.typ"` (renamed module or not) with an
/// item list or `*`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SakkaImport {
    /// The whole import, including its `#`.
    pub range: ByteRange,
    /// The byte after the last item, where an added name goes.
    pub items_end: usize,
    /// Names imported under their own name, in source order.
    pub names: Vec<String>,
    /// Whether the import is `*`.
    pub wildcard: bool,
}

/// Which media names are bound to `sakka.typ` at the current top-level position.
#[derive(Debug, Default)]
pub(super) struct MediaScope {
    bound: [bool; 2],
    /// The first reportable `sakka.typ` import.
    pub import: Option<SakkaImport>,
    /// Start of the first top-level expression that binds a media name otherwise.
    pub insertion_end: Option<usize>,
}

impl MediaScope {
    /// Record the names a top-level expression binds. `from` includes its `#`;
    /// `start` is where the expression node itself begins.
    pub fn observe(&mut self, node: &SyntaxNode, from: usize, start: usize) {
        if let Some(import) = sakka_import(node) {
            self.import_sakka(node, import, from, start);
            return;
        }
        for (index, shadowed) in shadowed(node).into_iter().enumerate() {
            if shadowed {
                self.shadow(index, from);
            }
        }
    }

    fn import_sakka(
        &mut self,
        node: &SyntaxNode,
        import: ast::ModuleImport<'_>,
        from: usize,
        start: usize,
    ) {
        // Typst binds a renamed module first, then the items, so
        // `as media: media` still leaves `media` bound to sakka.typ's function.
        if let Some(module) = import.new_name()
            && let Some(index) = CALLS.iter().position(|call| call == module.get())
        {
            self.shadow(index, from);
        }
        let mut names = Vec::new();
        let (wildcard, items_end) = match import.imports() {
            Some(ast::Imports::Wildcard) => {
                self.bound = [true; 2];
                (true, end_of(node, start, |child| child.kind() == K::Star))
            }
            Some(ast::Imports::Items(items)) => {
                for item in items.iter() {
                    let name = item.bound_name().get().as_str();
                    let unrenamed = matches!(item, ast::ImportItem::Simple(_))
                        && item.path().iter().count() == 1;
                    if unrenamed {
                        names.push(name.to_owned());
                    }
                    if let Some(index) = CALLS.iter().position(|call| *call == name) {
                        if unrenamed {
                            self.bound[index] = true;
                        } else {
                            self.shadow(index, from);
                        }
                    }
                }
                let items_start =
                    start + offset_of(node, items.to_untyped()).expect("import items are a child");
                let items_end = end_of(items.to_untyped(), items_start, |child| {
                    matches!(child.kind(), K::ImportItemPath | K::RenamedImportItem)
                });
                (false, items_end)
            }
            None => return,
        };
        if self.import.is_none()
            && let Some(items_end) = items_end
        {
            self.import = Some(SakkaImport {
                range: ByteRange {
                    from,
                    to: start + node.len(),
                },
                items_end,
                names,
                wildcard,
            });
        }
    }

    fn shadow(&mut self, index: usize, from: usize) {
        self.bound[index] = false;
        self.insertion_end.get_or_insert(from);
    }
}

/// Prove a standalone top-level call starting at `start` is a media block.
pub(super) fn standalone(
    node: &SyntaxNode,
    start: usize,
    scope: &MediaScope,
) -> Option<MediaDetails> {
    if node.diagnosis().errors {
        return None;
    }
    let call = node.cast::<ast::FuncCall>()?;
    let ast::Expr::Ident(callee) = call.callee() else {
        return None;
    };
    let index = CALLS.iter().position(|name| name == callee.get())?;
    if !scope.bound[index] {
        return None;
    }
    let call_kind = if index == 0 {
        MediaCall::Media
    } else {
        MediaCall::Youtube
    };
    let args = call.args().to_untyped();
    if contains_comment(args) {
        return None;
    }
    let mut at = start + offset_of(node, args)?;
    let mut source = None;
    let mut arguments: Vec<MediaArgument> = Vec::new();
    let mut previous_end = at;
    for child in args.children() {
        let from = at;
        at += child.len();
        let Some(arg) = child.cast::<ast::Arg>() else {
            continue;
        };
        let range = ByteRange { from, to: at };
        match arg {
            ast::Arg::Pos(ast::Expr::Str(value)) if source.is_none() => {
                source = Some(MediaSource {
                    value: value.get().to_string(),
                    value_range: range,
                });
            }
            ast::Arg::Named(named) if source.is_some() => {
                let name = argument_name(named.name().get(), call_kind)?;
                if arguments.iter().any(|argument| argument.name == name) {
                    return None;
                }
                let expr = named.expr();
                let value = argument_value(name, expr)?;
                let value_from = from + offset_of(child, expr.to_untyped())?;
                arguments.push(MediaArgument {
                    name,
                    range: range.clone(),
                    value_range: ByteRange {
                        from: value_from,
                        to: value_from + expr.to_untyped().len(),
                    },
                    remove_range: ByteRange {
                        from: previous_end,
                        to: at,
                    },
                    value,
                });
            }
            _ => return None,
        }
        previous_end = at;
    }
    let source = source?;
    let kind = match call_kind {
        MediaCall::Youtube => MediaKind::Youtube,
        MediaCall::Media => {
            let path = source.value.to_ascii_lowercase();
            if VIDEO_EXTENSIONS
                .iter()
                .any(|extension| path.ends_with(extension))
            {
                MediaKind::Video
            } else {
                MediaKind::Image
            }
        }
    };
    Some(MediaDetails {
        call: call_kind,
        kind,
        source,
        arguments,
        append_at: previous_end,
    })
}

fn argument_name(name: &str, call: MediaCall) -> Option<ArgumentName> {
    let name = match name {
        "width" => ArgumentName::Width,
        "height" => ArgumentName::Height,
        _ if call == MediaCall::Youtube => return None,
        "alt" => ArgumentName::Alt,
        "caption" => ArgumentName::Caption,
        "decorative" => ArgumentName::Decorative,
        "fit" => ArgumentName::Fit,
        "scaling" => ArgumentName::Scaling,
        "align" => ArgumentName::Align,
        _ => return None,
    };
    Some(name)
}

fn argument_value(name: ArgumentName, expr: ast::Expr<'_>) -> Option<MediaValue> {
    use ArgumentName as N;
    let value = match (name, expr) {
        (N::Decorative, ast::Expr::Bool(value)) => MediaValue::Bool { value: value.get() },
        (N::Decorative, _) => return None,
        (_, ast::Expr::Str(value)) => MediaValue::String {
            value: value.get().to_string(),
        },
        (N::Caption | N::Scaling, ast::Expr::None(_)) => MediaValue::None,
        (N::Caption, ast::Expr::ContentBlock(block)) => MediaValue::Content {
            text: plain_text(block.body())?,
        },
        (N::Width | N::Height, ast::Expr::Auto(_)) => MediaValue::Auto,
        (N::Width | N::Height, ast::Expr::Numeric(numeric)) => {
            let (value, unit) = numeric.get();
            if !value.is_finite() {
                return None;
            }
            let unit = match unit {
                ast::Unit::Percent => return Some(MediaValue::Ratio { percent: value }),
                ast::Unit::Pt => LengthUnit::Pt,
                ast::Unit::Mm => LengthUnit::Mm,
                ast::Unit::Cm => LengthUnit::Cm,
                ast::Unit::In => LengthUnit::In,
                ast::Unit::Em => LengthUnit::Em,
                ast::Unit::Fr | ast::Unit::Deg | ast::Unit::Rad => return None,
            };
            MediaValue::Length { value, unit }
        }
        (N::Align, ast::Expr::Ident(ident)) => MediaValue::Align {
            value: match ident.get().as_str() {
                "left" => Alignment::Left,
                "center" => Alignment::Center,
                "right" => Alignment::Right,
                _ => return None,
            },
        },
        _ => return None,
    };
    Some(value)
}

// Only text, single-line spaces, smart quotes, escapes and shorthands (`...`,
// `--`, `---`, `-` before a number, `~`, `-?`), each read as the character
// Typst shows for it; anything else is formatting or code the view would drop.
fn plain_text(markup: ast::Markup<'_>) -> Option<String> {
    let mut text = String::new();
    for node in markup.to_untyped().children() {
        match node.kind() {
            K::Text | K::SmartQuote => text.push_str(node.leaf_text()),
            K::Space if !text.ends_with(' ') => text.push(' '),
            K::Space => {}
            K::Escape => text.push(node.cast::<ast::Escape>()?.get()),
            K::Shorthand => text.push(node.cast::<ast::Shorthand>()?.get()),
            _ => return None,
        }
    }
    Some(text)
}

fn sakka_import(node: &SyntaxNode) -> Option<ast::ModuleImport<'_>> {
    let import = node.cast::<ast::ModuleImport>()?;
    let ast::Expr::Str(path) = import.source() else {
        return None;
    };
    (!node.diagnosis().errors && path.get() == SAKKA_MODULE).then_some(import)
}

// Any binding of a media name anywhere inside a top-level expression counts:
// a binding nested in a heading or list item still lands in the top-level scope,
// and an assignment anywhere, even in a closure or block, can replace an
// imported name in the top scope.
fn shadowed(node: &SyntaxNode) -> [bool; 2] {
    let mut found = [false; 2];
    let mut bind = |name: Option<&str>| {
        for (index, call) in CALLS.iter().enumerate() {
            if name.is_none_or(|name| name == *call) {
                found[index] = true;
            }
        }
    };
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        if let Some(binding) = node.cast::<ast::LetBinding>() {
            if node.diagnosis().errors {
                bind(None);
            } else {
                for name in binding.kind().bindings() {
                    bind(Some(name.get()));
                }
            }
        } else if assigns(node) {
            // The whole left side, including a field or index base, counts.
            let mut targets: Vec<_> = node.children().take(1).collect();
            while let Some(target) = targets.pop() {
                if let Some(ident) = target.cast::<ast::Ident>() {
                    bind(Some(ident.get()));
                }
                targets.extend(target.children());
            }
        } else if let Some(import) = node.cast::<ast::ModuleImport>() {
            if node.diagnosis().errors {
                bind(None);
            }
            match import.imports() {
                Some(ast::Imports::Wildcard) => bind(None),
                Some(ast::Imports::Items(items)) => {
                    for item in items.iter() {
                        bind(Some(item.bound_name().get()));
                    }
                }
                None => {}
            }
            if let Some(name) = import.new_name() {
                bind(Some(name.get()));
            } else if import.imports().is_none() {
                match import.bare_name() {
                    Ok(name) => bind(Some(&name)),
                    Err(_) => bind(None),
                }
            }
        }
        stack.extend(node.children());
    }
    found
}

// `=`, a compound assignment, or a destructuring assignment.
fn assigns(node: &SyntaxNode) -> bool {
    use ast::BinOp as B;
    match node.kind() {
        K::DestructAssignment => true,
        K::Binary => node.cast::<ast::Binary>().is_some_and(|binary| {
            matches!(
                binary.op(),
                B::Assign | B::AddAssign | B::SubAssign | B::MulAssign | B::DivAssign
            )
        }),
        _ => false,
    }
}

fn contains_comment(node: &SyntaxNode) -> bool {
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        if matches!(node.kind(), K::LineComment | K::BlockComment) {
            return true;
        }
        stack.extend(node.children());
    }
    false
}

fn offset_of(parent: &SyntaxNode, child: &SyntaxNode) -> Option<usize> {
    let mut at = 0;
    for node in parent.children() {
        if std::ptr::eq(node, child) {
            return Some(at);
        }
        at += node.len();
    }
    None
}

fn end_of(node: &SyntaxNode, start: usize, wanted: impl Fn(&SyntaxNode) -> bool) -> Option<usize> {
    let mut at = start;
    let mut end = None;
    for child in node.children() {
        at += child.len();
        if wanted(child) {
            end = Some(at);
        }
    }
    end
}
