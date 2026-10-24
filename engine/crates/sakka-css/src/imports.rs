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
//! Left as written, because a block cannot carry them: remote, rooted and
//! `data:` URLs, imports without a layer or with a media or supports
//! condition, and a local import that comes before one of those (inlining it
//! would put a block ahead of an `@import`, which browsers then ignore). A
//! file that holds such an import is itself left as an import, since a block
//! cannot contain an `@import`.
//!
//! The rewrite is textual: everything else keeps its bytes, comments
//! included. Relative `url()`s in a file from a subfolder are rewritten
//! against the root (see [`crate::urls::rebase`]), so they still name the
//! file the author meant once the rules sit in the entry stylesheet. A bundle
//! larger than [`MAX_BUNDLE_BYTES`] is refused.
//!
//! [`layer_unlayered_sheet`] puts a stylesheet that uses no layers at all
//! into one, keeping its leading imports in front.

/// Why a stylesheet could not be bundled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// The file at this path imports itself, directly or through others.
    Cycle(String),
    /// The loader has no file at this path.
    Missing(String),
    /// The bundle would grow past this many bytes.
    TooLarge(usize),
}


impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cycle(path) => write!(f, "CSS import cycle at {path}"),
            Self::Missing(path) => write!(f, "imported CSS file not found: {path}"),
            Self::TooLarge(limit) => write!(f, "bundled CSS would exceed {limit} bytes"),
        }
    }
}

impl std::error::Error for ImportError {}

/// Upper bound on a bundle's size. Vanilla-base bundles to about 145 KB; a
/// bundle a hundred times that is no working stylesheet, while files that
/// import each other repeatedly could otherwise grow exponentially and
/// exhaust memory during a build or a preview.
pub const MAX_BUNDLE_BYTES: usize = 16 * 1024 * 1024;

/// Replace each leading local layered `@import` of `css` with the imported
/// file wrapped in `@layer <name> { ... }`, recursively. `load` returns the
/// text of a path relative to the root `css` sits in, such as
/// `style/cards.css`, or `None` when there is no such file.
pub fn inline_local_imports(
    css: &str,
    load: &dyn Fn(&str) -> Option<String>,
) -> Result<String, ImportError> {
    let mut bundler = Bundler {
        load,
        loaded: std::collections::HashMap::new(),
        stack: Vec::new(),
        size: css.len(),
    };
    // Only a nested file can fail to bundle; the top level keeps what it must.
    Ok(bundler
        .bundle(css, false)?
        .unwrap_or_else(|| css.to_owned()))
}

/// The root-relative paths of the local layered imports among the leading
/// statements of `css`, the text of the file at root-relative `path`, in
/// import order. These are the imports [`inline_local_imports`] would inline;
/// a path that climbs out of the root is left out.
pub fn local_import_paths(css: &str, path: &str) -> Vec<String> {
    let directory = parent_dir(path);
    leading_statements(css)
        .iter()
        .filter_map(|statement| match statement {
            Statement::Import {
                local: Some((target, _)),
                ..
            } => resolve(&format!("{directory}{target}")),
            _ => None,
        })
        .collect()
}

/// `css` with everything after its leading `@charset` and `@import`
/// statements wrapped in `@layer <layer> { ... }`, when the sheet uses no
/// layer at all: no `@layer` rule and no `@import ... layer`. None when it
/// does, since its author already chose where its rules go.
///
/// A stylesheet written before its theme used layers would otherwise beat
/// every layered sheet after it, whatever their order. Its leading imports
/// stay outside the block, where an `@import` must be; the files they load
/// stay unlayered.
pub fn layer_unlayered_sheet(css: &str, layer: &str) -> Option<String> {
    let statements = leading_statements(css);
    let layered_import = statements.iter().any(|statement| match statement {
        Statement::Import { span, .. } => {
            let text = css[span.clone()].to_ascii_lowercase();
            text.contains("layer(") || text.trim_end_matches(';').trim_end().ends_with(" layer")
        }
        _ => false,
    });
    if layered_import || has_layer_rule(css) {
        return None;
    }
    let split = statements.last().map_or(0, |statement| statement.span().end);
    let (head, body) = css.split_at(split);
    let head = if head.is_empty() {
        String::new()
    } else {
        format!("{head}\n")
    };
    Some(format!("{head}@layer {layer} {{\n{body}\n}}\n"))
}

/// Whether `css` holds an `@layer` rule anywhere, outside comments and strings.
fn has_layer_rule(css: &str) -> bool {
    let bytes = css.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'*') => i = comment_end(bytes, i + 2),
            quote @ (b'"' | b'\'') => i = string_end(bytes, i + 1, quote).unwrap_or(bytes.len()),
            b'\\' => i += 2,
            b'@' if at_keyword(&css[i..], "layer").is_some() => return true,
            _ => i += 1,
        }
    }
    false
}

struct Bundler<'a> {
    load: &'a dyn Fn(&str) -> Option<String>,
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
            let Statement::Import { local, .. } = statement else {
                inlined.push(None);
                continue;
            };
            let Some((target, layer)) = local else {
                inlined.push(None);
                continue;
            };
            let path = resolve(target).ok_or_else(|| ImportError::Missing((*target).to_owned()))?;
            if self.stack.contains(&path) {
                return Err(ImportError::Cycle(path));
            }
            let text = self.text(&path)?;
            self.size += text.len()
                + layer.len()
                + "@layer  {

}"
                .len();
            if self.size > MAX_BUNDLE_BYTES {
                return Err(ImportError::TooLarge(MAX_BUNDLE_BYTES));
            }
            self.stack.push(path);
            let inner = self.bundle(&text, true)?;
            self.stack.pop();
            inlined.push(inner.map(|inner| {
                format!(
                    "@layer {layer} {{
{inner}
}}"
                )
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
                Statement::Import { .. } if index >= first_inlined => inlined[index].clone(),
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
    /// targets rewritten against the root, where its rules will sit.
    fn text(&mut self, path: &str) -> Result<std::rc::Rc<str>, ImportError> {
        if let Some(text) = self.loaded.get(path) {
            return Ok(text.clone());
        }
        let text = (self.load)(path).ok_or_else(|| ImportError::Missing(path.to_owned()))?;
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
        /// `(relative path, layer name)` when the import can be inlined.
        local: Option<(&'a str, &'a str)>,
    },
}

impl Statement<'_> {
    fn span(&self) -> std::ops::Range<usize> {
        match self {
            Self::Charset { span } | Self::Layer { span } | Self::Import { span, .. } => {
                span.clone()
            }
        }
    }
}

/// The `@charset`, `@layer` statement and `@import` rules before the first
/// other rule. Whitespace and comments between them are not part of a span.
fn leading_statements(css: &str) -> Vec<Statement<'_>> {
    let bytes = css.as_bytes();
    let mut statements = Vec::new();
    let mut i = 0;
    loop {
        i = skip_trivia(bytes, i);
        let start = i;
        let Some(end) = statement_end(bytes, i) else {
            break;
        };
        let text = &css[start..end];
        let statement = if let Some(rest) = at_keyword(text, "import") {
            Statement::Import {
                span: start..end,
                local: local_import(rest),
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
fn at_keyword<'a>(text: &'a str, keyword: &str) -> Option<&'a str> {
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

/// `(path, layer)` of an import prelude that is exactly a relative `.css`
/// target followed by `layer(<name>)`.
fn local_import(prelude: &str) -> Option<(&str, &str)> {
    let rest = prelude.trim_start_matches(is_whitespace_char);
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
        let rest = rest
            .trim_start_matches(is_whitespace_char)
            .strip_prefix(')')?;
        (target, rest)
    } else {
        quoted(rest, *rest.as_bytes().first()?)?
    };
    let rest = rest.trim_start_matches(is_whitespace_char);
    let rest = strip_prefix_ignore_case(rest, "layer(")?;
    let (layer, rest) = rest.split_once(')')?;
    let layer = layer.trim_matches(is_whitespace_char);
    let is_layer_name = !layer.is_empty()
        && layer.split('.').all(|part| {
            part.bytes()
                .next()
                .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_' || b == b'-')
                && part.bytes().all(is_name)
        });
    (is_layer_name && rest.trim_matches(is_whitespace_char).is_empty() && is_local(target))
        .then_some((target, layer))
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

fn skip_trivia(bytes: &[u8], mut i: usize) -> usize {
    loop {
        match bytes.get(i) {
            Some(&b) if is_whitespace(b) => i += 1,
            Some(b'/') if bytes.get(i + 1) == Some(&b'*') => i = comment_end(bytes, i + 2),
            _ => return i,
        }
    }
}

fn comment_end(bytes: &[u8], from: usize) -> usize {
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

fn is_whitespace_char(c: char) -> bool {
    u8::try_from(c).is_ok_and(is_whitespace)
}

fn is_name(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b >= 0x80
}

#[cfg(test)]
mod tests;
