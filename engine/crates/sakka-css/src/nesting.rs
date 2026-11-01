//! Keep input nested too deep away from the CSS parser.
//!
//! The parser recurses into every `{`, `(` and `[`, and a stack overflow
//! cannot be caught: one stylesheet would take the whole server down.
//! [`nested_too_deep`] finds such input without recursing, so each caller can
//! treat it the way it treats a stylesheet that does not parse.
//!
//! Parentheses have a lower limit, because they cost time before they cost
//! stack: a value that fails to parse as `calc()` or `min()`, or holds a `var()`,
//! is tried again at each level, and the time doubles with each one.
//!
//! It reads tokens as the parser does, because anything it mistakes for a
//! comment or a string is nesting it does not count: an unquoted `url(`, whose
//! text may hold `/*`, ends at its `)`, and an escape can spell `url` or hide a
//! newline in a string.

/// How deep brackets of any kind may nest. Measured with `@media`, the most
/// expensive level, in `sakka build` on the 1 MiB main thread of Windows: a
/// debug build overflows at 36 levels, a release build at 266. Stylesheets in
/// use nest under ten; a bundled import adds one level for each file.
pub(crate) const MAX_NESTING_DEPTH: usize = 32;

/// How deep parentheses may nest. One release-build declaration takes 0.8 ms to
/// fail at 10 levels, 70 ms at 16 and 1.4 s at 20. Of 1,381 stylesheets measured
/// none went past 4; 10 leaves room for eight levels of `calc()`, `var()` or
/// `:is()`, one function around them and one `var()` inside.
pub(crate) const MAX_PAREN_DEPTH: usize = 10;

/// Whether brackets in `css` nest deeper than [`MAX_NESTING_DEPTH`], or
/// parentheses deeper than [`MAX_PAREN_DEPTH`], outside comments, strings and
/// unquoted URLs.
pub(crate) fn nested_too_deep(css: &str) -> bool {
    let bytes = css.as_bytes();
    let mut depth = 0usize;
    let mut parens = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = crate::imports::comment_end(bytes, i + 2);
            }
            quote @ (b'"' | b'\'') => i = string_end(bytes, i + 1, quote),
            b'{' | b'(' | b'[' => {
                depth += 1;
                parens += usize::from(bytes[i] == b'(');
                if depth > MAX_NESTING_DEPTH || parens > MAX_PAREN_DEPTH {
                    return true;
                }
                i += 1;
            }
            b'}' | b')' | b']' => {
                depth = depth.saturating_sub(1);
                if bytes[i] == b')' {
                    parens = parens.saturating_sub(1);
                }
                i += 1;
            }
            // The name after these is part of their token, so `@url(` opens a
            // plain bracket.
            b'@' | b'#' => i = name_end(bytes, i + 1).0,
            b if is_name_start(bytes, i, b) => {
                let (end, is_url) = name_end(bytes, i);
                i = if is_url
                    && bytes.get(end) == Some(&b'(')
                    && !opens_quoted_argument(bytes, end + 1)
                {
                    unquoted_url_end(bytes, end + 1)
                } else {
                    end
                };
            }
            _ => i += 1,
        }
    }
    false
}

/// Index after the string whose contents start at `i`. An unescaped newline
/// ends it early, as it does in a browser; `\` with CR LF escapes both bytes.
fn string_end(bytes: &[u8], mut i: usize, quote: u8) -> usize {
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if bytes[i + 1..].starts_with(b"\r\n") => i += 3,
            b'\\' => i += 2,
            b'\n' | b'\r' | b'\x0c' => return i,
            b if b == quote => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
}

/// Whether a name or an escape starts at `i`, where the byte is `b`.
fn is_name_start(bytes: &[u8], i: usize, b: u8) -> bool {
    crate::imports::is_name(b) || (b == b'\\' && is_escape(bytes, i))
}

/// Whether the `\` at `i` escapes something: before a newline or at the end of
/// input it does not.
fn is_escape(bytes: &[u8], i: usize) -> bool {
    bytes
        .get(i + 1)
        .is_some_and(|next| !matches!(next, b'\n' | b'\r' | b'\x0c'))
}

/// End of the name starting at `i`, and whether it spells `url` in any case
/// once its escapes are decoded.
fn name_end(bytes: &[u8], mut i: usize) -> (usize, bool) {
    const URL: &[u8] = b"url";
    // How much of `url` the name has matched so far; None once it cannot.
    let mut matched = Some(0usize);
    let mut advance = |decoded: Option<u8>| {
        matched = matched.and_then(|at| {
            let same = decoded.is_some_and(|byte| {
                URL.get(at)
                    .is_some_and(|expected| byte.eq_ignore_ascii_case(expected))
            });
            same.then_some(at + 1)
        });
    };
    while let Some(&b) = bytes.get(i) {
        if crate::imports::is_name(b) {
            advance(Some(b));
            i += 1;
        } else if b == b'\\' && is_escape(bytes, i) {
            let (decoded, next) = escape(bytes, i + 1);
            advance(decoded);
            i = next;
        } else {
            break;
        }
    }
    (i, matched == Some(URL.len()))
}

/// The ASCII byte an escape whose body starts at `i` decodes to, if it does,
/// and the index after it: up to six hex digits and one whitespace, or else
/// one byte taken literally.
fn escape(bytes: &[u8], mut i: usize) -> (Option<u8>, usize) {
    let start = i;
    let mut value = 0u32;
    while i < start + 6 && bytes.get(i).is_some_and(u8::is_ascii_hexdigit) {
        value = value * 16 + char::from(bytes[i]).to_digit(16).unwrap_or(0);
        i += 1;
    }
    if i == start {
        return (Some(bytes[i]).filter(u8::is_ascii), i + 1);
    }
    if bytes[i..].starts_with(b"\r\n") {
        i += 2;
    } else if bytes.get(i).is_some_and(|b| is_whitespace(*b)) {
        i += 1;
    }
    (u8::try_from(value).ok().filter(u8::is_ascii), i)
}

/// Whether the first thing from `i` on, past whitespace, is a quote: then
/// `url(` is a plain function holding a string.
fn opens_quoted_argument(bytes: &[u8], mut i: usize) -> bool {
    while bytes.get(i).is_some_and(|b| is_whitespace(*b)) {
        i += 1;
    }
    matches!(bytes.get(i), Some(b'"' | b'\''))
}

/// Index after the `)` that ends an unquoted URL whose text starts at `i`.
fn unquoted_url_end(bytes: &[u8], mut i: usize) -> usize {
    while let Some(&b) = bytes.get(i) {
        match b {
            b'\\' => i += 2,
            b')' => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
}

fn is_whitespace(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c')
}

#[cfg(test)]
mod tests;
