//! Inline a stylesheet's local layered `@import`s, so a theme split across
//! several files still reaches the browser as one stylesheet.
//!
//! Only the leading `@import` statements of a file are read, as in CSS: an
//! `@import` after the first rule is not an import. Each import of a relative
//! `.css` path into a named layer, `@import url("x.css") layer(name);` or
//! `@import "x.css" layer(name);`, becomes `@layer name { <x.css> }`, and the
//! imported file's own imports are inlined the same way. Paths resolve
//! against the importing file's directory, inside a root the loader serves;
//! a path that climbs out of that root is reported missing, never loaded.
//!
//! An import with no layer of its own, or with the bare `layer` keyword, ranks
//! with the file that holds it. So in an imported file its rules join the
//! enclosing block, and in the entry stylesheet they go into the default layer
//! the caller names: rules outside every layer would beat all the layered sheets
//! of a page, and so would an anonymous layer, which no order statement can name.
//!
//! Left as imports, because a block cannot carry them: remote, rooted and
//! `data:` URLs, imports with a media or supports condition, and a local import
//! that comes before one of those (inlining it would put a block ahead of an
//! `@import`, which browsers then ignore). A file that holds such an import is
//! itself left as an import, since a block cannot contain an `@import`. Those
//! left in the entry stylesheet with no layer name get the default layer, and
//! the browser ranks what they load with it.
//!
//! The rewrite is textual: everything else keeps its bytes, comments
//! included. Relative `url()`s in a file from a subfolder are rewritten
//! against the root (see [`crate::urls::rebase`]), so they still name the
//! file the author meant once the rules sit in the entry stylesheet. A bundle
//! larger than [`MAX_BUNDLE_BYTES`], or imports nested deeper than
//! [`MAX_IMPORT_DEPTH`], are refused.

/// Why a stylesheet could not be bundled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// The file at this path imports itself, directly or through others.
    Cycle(String),
    /// The loader has no file at this path.
    Missing(String),
    /// The bundle would grow past this many bytes.
    TooLarge(usize),
    /// Files import each other more than this many levels deep.
    TooDeep(usize),
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cycle(path) => write!(f, "CSS import cycle at {path}"),
            Self::Missing(path) => write!(f, "imported CSS file not found: {path}"),
            Self::TooLarge(limit) => write!(f, "bundled CSS would exceed {limit} bytes"),
            Self::TooDeep(limit) => write!(f, "CSS imports nest more than {limit} levels deep"),
        }
    }
}

impl std::error::Error for ImportError {}

/// Upper bound on a bundle's size. Vanilla-base bundles to about 235 KB of
/// source and a child theme of it to about 275 KB; a bundle many times that
/// is no working stylesheet, while files that import each other repeatedly
/// could otherwise grow exponentially. A site build of a bundle at this cap
/// grew peak memory by about 30 MiB on Linux, the freed blocks glibc keeps
/// included.
pub const MAX_BUNDLE_BYTES: usize = 4 * 1024 * 1024;

/// How many files deep imports may nest. Theme stylesheets split one or two
/// levels. Each level is a block around the imported rules, so this stays well
/// inside the nesting the parser is given, which leaves room for the rules.
pub const MAX_IMPORT_DEPTH: usize = 16;

/// Replace each leading local `@import` of `css` with the imported file
/// wrapped in `@layer <name> { ... }`, recursively, where an import with no
/// layer takes `default_layer`. `load` returns the text of a path relative to
/// the root `css` sits in, such as `style/cards.css`, or `None` when there is no
/// such file.
pub fn inline_local_imports(
    css: &str,
    default_layer: &str,
    load: &dyn Fn(&str) -> Option<String>,
) -> Result<String, ImportError> {
    let mut bundler = Bundler {
        load,
        default_layer,
        loaded: std::collections::HashMap::new(),
        stack: Vec::new(),
        size: css.len(),
    };
    // Only a nested file can fail to bundle; the top level keeps what it must.
    Ok(bundler
        .bundle(css, false)?
        .unwrap_or_else(|| css.to_owned()))
}

/// `css` with `layer(<default_layer>)` added to each leading `@import` that has
/// no layer, for a stylesheet published with its imports as written.
pub fn layer_unlayered_imports(css: &str, default_layer: &str) -> String {
    let statements = leading_statements(css);
    let mut out = String::with_capacity(css.len());
    let mut copied = 0;
    for statement in &statements {
        if let Some(layered) = statement.with_layer(css, default_layer) {
            let span = statement.span();
            out.push_str(&css[copied..span.start]);
            out.push_str(&layered);
            copied = span.end;
        }
    }
    out.push_str(&css[copied..]);
    out
}

/// The root-relative paths of the local imports among the leading statements of
/// `css`, the text of the file at root-relative `path`, in import order. These
/// are the imports [`inline_local_imports`] would inline; a path that climbs out
/// of the root is left out.
pub fn local_import_paths(css: &str, path: &str) -> Vec<String> {
    let directory = parent_dir(path);
    leading_statements(css)
        .iter()
        .filter_map(|statement| {
            let (target, _) = statement.inlinable()?;
            resolve(&format!("{directory}{target}"))
        })
        .collect()
}

struct Bundler<'a> {
    load: &'a dyn Fn(&str) -> Option<String>,
    /// The layer of an import in the entry stylesheet that names none.
    default_layer: &'a str,
    /// Each file's text, rebased to the root, read once however often imported.
    loaded: std::collections::HashMap<String, std::rc::Rc<str>>,
    /// The files being inlined, outermost first.
    stack: Vec<String>,
    /// Bytes the bundle holds so far, counting every inlined copy.
    size: usize,
}

impl Bundler<'_> {
    /// Bundle `css`, whose URLs and import targets are relative to the root.
    /// Inside a block (`nested`) every import must be inlined; `None` means
    /// one cannot be.
    fn bundle(&mut self, css: &str, nested: bool) -> Result<Option<String>, ImportError> {
        let statements = leading_statements(css);
        // The inlined text of each import, or None for one that stays as written.
        let mut inlined: Vec<Option<String>> = Vec::with_capacity(statements.len());
        for statement in &statements {
            let Some((target, layer)) = statement.inlinable() else {
                inlined.push(None);
                continue;
            };
            let path = resolve(target).ok_or_else(|| ImportError::Missing(target.to_owned()))?;
            if self.stack.contains(&path) {
                return Err(ImportError::Cycle(path));
            }
            if self.stack.len() == MAX_IMPORT_DEPTH {
                return Err(ImportError::TooDeep(MAX_IMPORT_DEPTH));
            }
            let text = self.text(&path)?;
            // In a block, an import with no layer stays in the block's layer.
            let layer = layer.or((!nested).then_some(self.default_layer));
            self.size += text.len() + layer.map_or(0, |layer| layer.len()) + "@layer  {\n\n}".len();
            if self.size > MAX_BUNDLE_BYTES {
                return Err(ImportError::TooLarge(MAX_BUNDLE_BYTES));
            }
            self.stack.push(path);
            let inner = self.bundle(&text, true)?;
            self.stack.pop();
            inlined.push(inner.map(|inner| match layer {
                Some(layer) => format!("@layer {layer} {{\n{inner}\n}}"),
                None => inner,
            }));
        }

        let kept = |index: usize| {
            matches!(statements[index], Statement::Import { .. }) && inlined[index].is_none()
        };
        if nested && (0..statements.len()).any(kept) {
            return Ok(None);
        }
        // Inline only after the last import that stays: nothing may precede it.
        let first_inlined = (0..statements.len())
            .rev()
            .find(|&i| kept(i))
            .map_or(0, |i| i + 1);

        let mut out = String::with_capacity(css.len());
        let mut copied = 0;
        for (index, statement) in statements.iter().enumerate() {
            let span = statement.span();
            let replacement = match statement {
                // An imported file's @charset means nothing inside a block.
                Statement::Charset { .. } if nested => Some(String::new()),
                Statement::Import { .. } if index >= first_inlined && inlined[index].is_some() => {
                    inlined[index].clone()
                }
                Statement::Import { .. } => statement.with_layer(css, self.default_layer),
                _ => None,
            };
            if let Some(replacement) = replacement {
                out.push_str(&css[copied..span.start]);
                out.push_str(&replacement);
                copied = span.end;
            }
        }
        out.push_str(&css[copied..]);
        Ok(Some(out))
    }

    /// The text of the file at `path`, with its relative URLs and import
    /// targets rewritten against the root, where its rules will sit, and without
    /// the top-level `<!--` and `-->` that a block cannot hold.
    fn text(&mut self, path: &str) -> Result<std::rc::Rc<str>, ImportError> {
        if let Some(text) = self.loaded.get(path) {
            return Ok(text.clone());
        }
        let text = (self.load)(path).ok_or_else(|| ImportError::Missing(path.to_owned()))?;
        let text = crate::layering::without_html_markers(&text);
        let directory = parent_dir(path);
        let text: std::rc::Rc<str> = if directory.is_empty() {
            text.into()
        } else {
            crate::urls::rebase(&text, directory).into()
        };
        self.loaded.insert(path.to_owned(), text.clone());
        Ok(text)
    }
}

/// One leading statement of a stylesheet, by byte span.
enum Statement<'a> {
    Charset {
        span: std::ops::Range<usize>,
    },
    /// `@layer a, b;`
    Layer {
        span: std::ops::Range<usize>,
    },
    Import {
        span: std::ops::Range<usize>,
        /// None when the prelude is not one this module can read.
        prelude: Option<ImportPrelude<'a>>,
    },
}

/// What an `@import` asks for.
struct ImportPrelude<'a> {
    target: &'a str,
    /// Where the target ends, from the start of the statement.
    target_end: usize,
    /// Where the layer ends, from the start of the statement.
    layer_end: usize,
    layer: ImportLayer<'a>,
    /// Whether a media or supports condition follows.
    conditional: bool,
}

enum ImportLayer<'a> {
    None,
    Named(&'a str),
    /// The bare `layer` keyword.
    Anonymous,
    /// `layer()` with a name not understood.
    Other,
}

impl Statement<'_> {
    fn span(&self) -> std::ops::Range<usize> {
        match self {
            Self::Charset { span } | Self::Layer { span } | Self::Import { span, .. } => {
                span.clone()
            }
        }
    }

    /// `(relative path, layer name if any)` when this import can be inlined.
    fn inlinable(&self) -> Option<(&str, Option<&str>)> {
        let Self::Import {
            prelude: Some(prelude),
            ..
        } = self
        else {
            return None;
        };
        if prelude.conditional || !is_local(prelude.target) {
            return None;
        }
        match prelude.layer {
            ImportLayer::None | ImportLayer::Anonymous => Some((prelude.target, None)),
            ImportLayer::Named(layer) => Some((prelude.target, Some(layer))),
            ImportLayer::Other => None,
        }
    }

    /// The text of this statement, part of `css`, with `layer(<layer>)` after
    /// its target, in place of a bare `layer`. None when it is no import, or
    /// already names a layer.
    fn with_layer(&self, css: &str, layer: &str) -> Option<String> {
        let Self::Import {
            span,
            prelude: Some(prelude),
        } = self
        else {
            return None;
        };
        let resume = match prelude.layer {
            ImportLayer::None => prelude.target_end,
            ImportLayer::Anonymous => prelude.layer_end,
            ImportLayer::Named(_) | ImportLayer::Other => return None,
        };
        Some(format!(
            "{} layer({layer}){}",
            &css[span.start..span.start + prelude.target_end],
            &css[span.start + resume..span.end]
        ))
    }
}

/// The `@charset`, `@layer` statement and `@import` rules before the first
/// other rule. Whitespace, comments, `<!--` and `-->` between them are not part
/// of a span.
fn leading_statements(css: &str) -> Vec<Statement<'_>> {
    let bytes = css.as_bytes();
    let mut statements = Vec::new();
    let mut i = 0;
    loop {
        i = skip_trivia(bytes, i);
        if let Some(length) = html_marker_len(bytes, i) {
            i += length;
            continue;
        }
        let start = i;
        let Some(end) = statement_end(bytes, i) else {
            break;
        };
        let text = &css[start..end];
        let statement = if let Some(rest) = at_keyword(text, "import") {
            Statement::Import {
                span: start..end,
                prelude: import_prelude(
                    rest,
                    text.len() - rest.len() - usize::from(text.ends_with(';')),
                ),
            }
        } else if at_keyword(text, "charset").is_some() {
            Statement::Charset { span: start..end }
        } else if at_keyword(text, "layer").is_some() {
            Statement::Layer { span: start..end }
        } else {
            break;
        };
        statements.push(statement);
        i = end;
    }
    statements
}

/// `text` without its `;` and its `@keyword` prefix, when it starts with that
/// at-keyword (ASCII case-insensitive) followed by a non-name character.
pub(crate) fn at_keyword<'a>(text: &'a str, keyword: &str) -> Option<&'a str> {
    let rest = text.strip_prefix('@')?;
    let head = rest.get(..keyword.len())?;
    if !head.eq_ignore_ascii_case(keyword) {
        return None;
    }
    let rest = &rest[keyword.len()..];
    if rest.bytes().next().is_some_and(is_name) {
        return None;
    }
    Some(rest.strip_suffix(';').unwrap_or(rest))
}

/// End (after the `;`) of the at-rule statement starting at `i`, or None when
/// what starts there is not a `;`-terminated at-rule statement.
fn statement_end(bytes: &[u8], mut i: usize) -> Option<usize> {
    if bytes.get(i) != Some(&b'@') {
        return None;
    }
    let mut depth = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = comment_end(bytes, i + 2);
                continue;
            }
            quote @ (b'"' | b'\'') => {
                i = string_end(bytes, i + 1, quote)?;
                continue;
            }
            b'\\' => i += 1,
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth = depth.checked_sub(1)?,
            b'{' | b'}' => return None,
            b';' if depth == 0 => return Some(i + 1),
            _ => {}
        }
        i += 1;
    }
    None
}

/// Read an import prelude, the text after `@import`, which starts `offset`
/// bytes into the statement. None when it is not a target and an optional layer
/// and conditions.
fn import_prelude(prelude: &str, offset: usize) -> Option<ImportPrelude<'_>> {
    let rest = after_trivia(prelude);
    let (target, rest) = if let Some(rest) = strip_prefix_ignore_case(rest, "url(") {
        let rest = rest.trim_start_matches(is_whitespace_char);
        let (target, rest) = match rest.as_bytes().first() {
            Some(&quote @ (b'"' | b'\'')) => quoted(rest, quote)?,
            _ => {
                let end = rest.find(')')?;
                (
                    rest[..end].trim_end_matches(is_whitespace_char),
                    &rest[end..],
                )
            }
        };
        (target, after_trivia(rest).strip_prefix(')')?)
    } else {
        quoted(rest, *rest.as_bytes().first()?)?
    };
    let target_end = offset + prelude.len() - rest.len();
    let rest = after_trivia(rest);
    let (layer, conditions) = if let Some(named) = strip_prefix_ignore_case(rest, "layer(") {
        let named = after_trivia(named);
        let name_end = named
            .find(|c: char| is_whitespace_char(c) || matches!(c, ')' | '/'))
            .unwrap_or(named.len());
        let (name, after_name) = named.split_at(name_end);
        match after_trivia(after_name).strip_prefix(')') {
            Some(conditions) if is_layer_name(name) => (ImportLayer::Named(name), conditions),
            Some(conditions) => (ImportLayer::Other, conditions),
            None => (ImportLayer::Other, named.split_once(')')?.1),
        }
    } else if let Some(conditions) = strip_prefix_ignore_case(rest, "layer")
        .filter(|after| !after.bytes().next().is_some_and(is_name))
    {
        (ImportLayer::Anonymous, conditions)
    } else {
        (ImportLayer::None, rest)
    };
    Some(ImportPrelude {
        target,
        target_end,
        layer_end: offset + prelude.len() - conditions.len(),
        layer,
        conditional: !after_trivia(conditions).is_empty(),
    })
}

/// `text` from its first byte that is no whitespace or comment.
pub(crate) fn after_trivia(text: &str) -> &str {
    &text[skip_trivia(text.as_bytes(), 0)..]
}

/// The layer named by an import prelude, the text after `@import`.
pub(crate) fn import_layer(prelude: &str) -> Option<&str> {
    match import_prelude(prelude, 0)?.layer {
        ImportLayer::Named(name) => Some(name),
        _ => None,
    }
}

pub(crate) fn is_layer_name(name: &str) -> bool {
    !name.is_empty()
        && name.split('.').all(|part| {
            part.bytes()
                .next()
                .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_' || b == b'-')
                && part.bytes().all(is_name)
        })
}

/// The contents of the string starting at `text[0]` and what follows it.
fn quoted(text: &str, quote: u8) -> Option<(&str, &str)> {
    if !matches!(quote, b'"' | b'\'') {
        return None;
    }
    let end = text[1..].find(char::from(quote))? + 1;
    Some((&text[1..end], &text[end + 1..]))
}

/// A plain relative `.css` path: no scheme, root, query, fragment or escape.
fn is_local(target: &str) -> bool {
    let plain = !target.is_empty()
        && !target.starts_with('/')
        && !target.contains(['\\', ':', '?', '#', '\n', '\r', '"', '\''])
        && !target.chars().any(char::is_whitespace);
    plain
        && target
            .rsplit_once('.')
            .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("css"))
}

/// `target` with `.` and `..` segments folded, or None when `..` climbs
/// above the root.
fn resolve(target: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The directory part of `path`, ending in `/`, or "" at the root.
fn parent_dir(path: &str) -> &str {
    path.rfind('/').map_or("", |slash| &path[..=slash])
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

pub(crate) fn skip_trivia(bytes: &[u8], mut i: usize) -> usize {
    loop {
        match bytes.get(i) {
            Some(&b) if is_whitespace(b) => i += 1,
            Some(b'/') if bytes.get(i + 1) == Some(&b'*') => i = comment_end(bytes, i + 2),
            _ => return i,
        }
    }
}

/// The length of the `<!--` or `-->` at `i`. A browser skips these before a
/// top-level rule, and nowhere else.
pub(crate) fn html_marker_len(bytes: &[u8], i: usize) -> Option<usize> {
    let rest = bytes.get(i..)?;
    if rest.starts_with(b"<!--") {
        Some(4)
    } else if rest.starts_with(b"-->") {
        Some(3)
    } else {
        None
    }
}

pub(crate) fn comment_end(bytes: &[u8], from: usize) -> usize {
    bytes[from..]
        .windows(2)
        .position(|pair| pair == b"*/")
        .map_or(bytes.len(), |at| from + at + 2)
}

/// Index after the string whose contents start at `i`; None if unterminated.
fn string_end(bytes: &[u8], mut i: usize, quote: u8) -> Option<usize> {
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'\n' | b'\r' | b'\x0c' => return None,
            b if b == quote => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

fn is_whitespace(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c')
}

pub(crate) fn is_whitespace_char(c: char) -> bool {
    u8::try_from(c).is_ok_and(is_whitespace)
}

fn is_name(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b >= 0x80
}

#[cfg(test)]
mod tests;
