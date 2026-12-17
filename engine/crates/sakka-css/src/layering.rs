//! Put a theme stylesheet's rules that sit outside every layer into a named
//! layer, so they rank with the theme instead of above every layered sheet.
//!
//! A theme copied from the base theme keeps its rules in `@layer theme { }`
//! blocks, but its authors were told rules added outside a layer override
//! the theme. Once the engine's tokens and settings are layered too, such
//! rules would beat them all, whatever their order. [`wrap_loose_rules`]
//! wraps each run of top-level statements outside a layer in
//! `@layer <name> { }` and leaves everything else as written: `@layer`
//! statements and named blocks, and the `@charset`, `@import` and `@namespace`
//! statements a block cannot hold. An anonymous `@layer { }` is wrapped too: no
//! order statement can name it, so at the top level it would outrank them all.
//!
//! The scan is token-aware: comments, strings (including one a newline ends
//! early, as browsers end it), escapes and nested brackets are skipped, so
//! no `{`, `}` or `;` inside them splits a statement.
//!
//! A browser skips `<!--` and `-->` before a top-level rule, but inside a block
//! they make the next rule invalid. Between statements they stay outside every
//! wrapper, and a run of loose statements ends at one. Within a rule they are
//! part of the rule, as they are in a browser.

use crate::imports::{
    after_trivia, at_keyword, comment_end, html_marker_len, is_whitespace_char, skip_trivia,
};

/// The layer a theme's rules rank in.
pub const THEME_LAYER: &str = "theme";

/// The layers of a published stylesheet, lowest first. Custom CSS comes after
/// them, outside any layer.
pub const LAYER_ORDER: [&str; 4] = [
    THEME_LAYER,
    "sakka-tokens",
    "sakka-settings",
    "sakka-reader",
];

/// What a top-level statement is, for wrapping.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `@layer a, b;` or `@layer a { }`: already in a named layer.
    Layer,
    /// `@charset`, `@import` or `@namespace`: must stay outside any block.
    Statement,
    /// A `}` with no block open: copied as written, outside any wrapper.
    Stray,
    /// `<!--` or `-->` where a statement could start: copied as written, outside
    /// any wrapper.
    HtmlMarker,
    /// Any other rule: a style rule, `@media`, `@font-face`, `@keyframes`, or
    /// `@layer { }` with no name.
    Loose,
}

/// `css` with each run of its top-level statements that sit outside a layer
/// wrapped in `@layer <layer> { }`. Unchanged when every rule is layered.
pub fn wrap_loose_rules(css: &str, layer: &str) -> String {
    let statements = top_level_statements(css);
    if !statements.iter().any(|(_, kind)| *kind == Kind::Loose) {
        return css.to_owned();
    }
    let mut out = String::with_capacity(css.len() + 64);
    let mut copied = 0;
    let mut index = 0;
    while index < statements.len() {
        let (span, kind) = &statements[index];
        if *kind != Kind::Loose {
            index += 1;
            continue;
        }
        // The run of loose statements starting here.
        let mut end = span.end;
        let mut next = index + 1;
        while next < statements.len() && statements[next].1 == Kind::Loose {
            end = statements[next].0.end;
            next += 1;
        }
        out.push_str(&css[copied..span.start]);
        out.push_str(&format!("@layer {layer} {{\n"));
        out.push_str(&css[span.start..end]);
        out.push_str("\n}");
        copied = end;
        index = next;
    }
    out.push_str(&css[copied..]);
    out
}

/// `css` starting with a statement that fixes the rank of its layers, after any
/// `@charset` and ahead of its imports, unless its first statement already says
/// the same. Layers rank in the order first named, so a stylesheet that names no
/// `theme` layer would leave it to rank above the settings named before it.
///
/// A layer the stylesheet names itself keeps its place among the stylesheet's
/// layers and `theme`, all of them below the tokens, settings and reader layers:
/// named after [`LAYER_ORDER`] it would outrank those instead.
pub fn declare_layer_order(css: &str) -> String {
    let statements = top_level_statements(css);
    let text = |statement: &(std::ops::Range<usize>, Kind)| &css[statement.0.clone()];
    let after_charset = usize::from(
        statements
            .first()
            .is_some_and(|first| at_keyword(text(first), "charset").is_some()),
    );
    let at = statements[..after_charset]
        .last()
        .map_or(0, |charset| charset.0.end);

    let above_theme = &LAYER_ORDER[1..];
    let mut order: Vec<&str> = Vec::new();
    let mut named = std::collections::HashSet::new();
    for statement in &statements {
        for name in top_level_layers(text(statement)) {
            if !above_theme.contains(&name) && named.insert(name) {
                order.push(name);
            }
        }
    }
    if named.insert(THEME_LAYER) {
        order.push(THEME_LAYER);
    }
    order.extend(above_theme);

    let first_names = statements
        .get(after_charset)
        .filter(|first| {
            at_keyword(text(first), "layer")
                .is_some_and(|rest| layer_prelude(rest).len() == rest.len())
        })
        .map(|first| layer_names(at_keyword(text(first), "layer").unwrap_or_default()));
    if first_names.is_some_and(|names| names == order) {
        return css.to_owned();
    }
    let separator = if at == 0 { "" } else { "\n" };
    format!(
        "{}{separator}@layer {};\n{}",
        &css[..at],
        order.join(", "),
        &css[at..]
    )
}

/// `css` without the `<!--` and `-->` that start a top-level statement, for text
/// that is going inside a block.
pub fn without_html_markers(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut copied = 0;
    for (span, kind) in top_level_statements(css) {
        if kind == Kind::HtmlMarker {
            out.push_str(&css[copied..span.start]);
            copied = span.end;
        }
    }
    out.push_str(&css[copied..]);
    out
}

/// The top-level layers a statement names, `a` for `a.b`.
fn top_level_layers(statement: &str) -> Vec<&str> {
    let names = if let Some(rest) = at_keyword(statement, "layer") {
        layer_names(layer_prelude(rest))
    } else if let Some(rest) = at_keyword(statement, "import") {
        crate::imports::import_layer(rest).into_iter().collect()
    } else {
        Vec::new()
    };
    names
        .into_iter()
        .map(|name| name.split('.').next().unwrap_or(name))
        .collect()
}

/// The text of an `@layer` rule after the keyword, up to any block.
fn layer_prelude(rule: &str) -> &str {
    let bytes = rule.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'*') => i = comment_end(bytes, i + 2),
            b'{' => return &rule[..i],
            _ => i += 1,
        }
    }
    rule
}

/// The names in the prelude of an `@layer` rule, without an anonymous layer's
/// empty one or anything else that is no name.
fn layer_names(prelude: &str) -> Vec<&str> {
    let bytes = prelude.as_bytes();
    let mut names = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'*') => i = comment_end(bytes, i + 2),
            b',' => {
                names.extend(layer_name(&prelude[start..i]));
                i += 1;
                start = i;
            }
            _ => i += 1,
        }
    }
    names.extend(layer_name(&prelude[start..]));
    names
}

/// The name in one comma-separated part of an `@layer` prelude, comments aside.
fn layer_name(part: &str) -> Option<&str> {
    let part = after_trivia(part);
    let end = part
        .find(|c: char| is_whitespace_char(c) || c == '/')
        .unwrap_or(part.len());
    let (name, rest) = part.split_at(end);
    (after_trivia(rest).is_empty() && crate::imports::is_layer_name(name)).then_some(name)
}

/// The span and kind of each top-level statement of `css`, without the
/// whitespace and comments between them.
fn top_level_statements(css: &str) -> Vec<(std::ops::Range<usize>, Kind)> {
    let bytes = css.as_bytes();
    let mut statements = Vec::new();
    let mut i = skip_trivia(bytes, 0);
    while i < bytes.len() {
        let start = i;
        let kind = if bytes[i] == b'}' {
            i += 1;
            Kind::Stray
        } else if let Some(length) = html_marker_len(bytes, i) {
            i += length;
            Kind::HtmlMarker
        } else {
            i = statement_end(bytes, i);
            let text = &css[start..i];
            if let Some(rest) = at_keyword(text, "layer") {
                let prelude = layer_prelude(rest);
                let anonymous = prelude.len() < rest.len() && layer_names(prelude).is_empty();
                if anonymous { Kind::Loose } else { Kind::Layer }
            } else if ["charset", "import", "namespace"]
                .iter()
                .any(|keyword| at_keyword(text, keyword).is_some())
            {
                Kind::Statement
            } else {
                Kind::Loose
            }
        };
        statements.push((start..i, kind));
        i = skip_trivia(bytes, i);
    }
    statements
}

/// End of the statement starting at `i`: after its `;` (at-rule statement)
/// or after the `}` closing its block, or the end of `bytes`.
fn statement_end(bytes: &[u8], mut i: usize) -> usize {
    // Brackets open in the prelude, and blocks open once the rule's block began.
    let mut brackets = 0usize;
    let mut blocks = 0usize;
    let at_rule = bytes[i] == b'@';
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = comment_end(bytes, i + 2);
                continue;
            }
            quote @ (b'"' | b'\'') => {
                i = string_end(bytes, i + 1, quote);
                continue;
            }
            b'\\' => i += 1,
            b'(' | b'[' => brackets += 1,
            b')' | b']' => brackets = brackets.saturating_sub(1),
            b'{' => blocks += 1,
            b'}' => {
                blocks = blocks.saturating_sub(1);
                if blocks == 0 {
                    return i + 1;
                }
            }
            b';' if at_rule && blocks == 0 && brackets == 0 => return i + 1,
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

/// Index after the string whose contents start at `i`. An unescaped newline
/// ends the string early, as it does in a browser; so does the end of input.
fn string_end(bytes: &[u8], mut i: usize, quote: u8) -> usize {
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'\n' | b'\r' | b'\x0c' => return i,
            b if b == quote => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
}

#[cfg(test)]
mod tests;
