//! Rebase the relative URLs of a stylesheet that is inlined into a page it
//! was not written for.
//!
//! An inline `<style>`, or a stylesheet another one is inlined into, resolves
//! relative URLs against its own location, not against the file the CSS came
//! from. Prefixing each relative `url()` and `@import` target with that
//! file's directory, and folding the `.` and `..` segments that leaves,
//! restores what the author wrote. The rewrite is lexical: it skips comments
//! and strings, rewrites only the URL text and keeps every other byte,
//! quoting and escapes included.
//!
//! Left as written: absolute and root-relative URLs, fragment-only references
//! (`url(#filter)` names an element of the page itself), query-only and empty
//! URLs, URLs that start with an escape, and the bare-string form of
//! `image-set()`.

/// Prefix every relative `url()` and `@import` target in `css` with
/// `directory`, which ends in `/` and holds nothing that can end a CSS string
/// or URL token, and fold the result's `.` and `..` segments.
pub fn rebase(css: &str, directory: &str) -> String {
    let bytes = css.as_bytes();
    let mut out = Output {
        css,
        directory,
        text: String::with_capacity(css.len()),
        copied: 0,
    };
    // Inside an `@import` prelude, before its target: a string there is a URL.
    let mut import = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'*') => i = comment_end(bytes, i + 2),
            quote @ (b'"' | b'\'') => {
                let (end, next) = string_end(bytes, i + 1, quote);
                if std::mem::take(&mut import) {
                    out.target(i + 1, end);
                }
                i = next;
            }
            b'@' if word_at(bytes, i + 1, b"import") => {
                import = true;
                i += 1 + b"import".len();
            }
            b'u' | b'U'
                if bytes
                    .get(i..i + 4)
                    .is_some_and(|word| word.eq_ignore_ascii_case(b"url("))
                    && !(i > 0 && is_ident(bytes[i - 1])) =>
            {
                import = false;
                let mut start = i + 4;
                while bytes.get(start).is_some_and(|&b| is_whitespace(b)) {
                    start += 1;
                }
                let (end, next) = match bytes.get(start) {
                    Some(&quote @ (b'"' | b'\'')) => {
                        start += 1;
                        string_end(bytes, start, quote)
                    }
                    _ => unquoted_url_end(bytes, start),
                };
                out.target(start, end);
                i = next;
            }
            b';' | b'{' | b'}' => {
                import = false;
                i += 1;
            }
            _ => i += 1,
        }
    }
    out.finish()
}

struct Output<'a> {
    css: &'a str,
    directory: &'a str,
    text: String,
    /// End of the input already copied to `text`.
    copied: usize,
}

impl Output<'_> {
    /// Prefix the URL in `css[start..end]` with the directory when relative.
    fn target(&mut self, start: usize, end: usize) {
        let leading = self.css.as_bytes()[start..end]
            .iter()
            .take_while(|&&b| is_whitespace(b))
            .count();
        let at = start + leading;
        let url = &self.css[at..end];
        let url = url.trim_end_matches(|c: char| u8::try_from(c).is_ok_and(is_whitespace));
        if !is_relative(url) {
            return;
        }
        self.text.push_str(&self.css[self.copied..at]);
        if url.contains('\\') {
            // An escape may hide a `/` or `.`: prefix without folding.
            self.text.push_str(self.directory);
            self.copied = at;
        } else {
            self.text
                .push_str(&fold(&format!("{}{url}", self.directory)));
            self.copied = at + url.len();
        }
    }

    fn finish(mut self) -> String {
        self.text.push_str(&self.css[self.copied..]);
        self.text
    }
}

/// `url` with its `.` and `..` path segments folded away; a `..` above the
/// start of a relative path is kept. The query and fragment are left as is.
fn fold(url: &str) -> String {
    let split = url.find(['?', '#']).unwrap_or(url.len());
    let (path, rest) = url.split_at(split);
    let rooted = path.starts_with('/');
    let directory = path.ends_with('/') || path.ends_with("/.") || path.ends_with("/..");
    let mut parts: Vec<&str> = Vec::new();
    let mut above = 0;
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() && !rooted {
                    above += 1;
                }
            }
            part => parts.push(part),
        }
    }
    let mut out = String::with_capacity(url.len());
    if rooted {
        out.push('/');
    }
    out.push_str(&"../".repeat(above));
    out.push_str(&parts.join("/"));
    if directory && !parts.is_empty() {
        out.push('/');
    }
    out.push_str(rest);
    out
}

/// A path relative to the stylesheet: not empty, not rooted, not a fragment
/// or query of the page, and without a scheme. A leading backslash is left
/// alone: browsers read it as `/`, and it may start an escape.
fn is_relative(url: &str) -> bool {
    let Some(&first) = url.as_bytes().first() else {
        return false;
    };
    if matches!(first, b'/' | b'\\' | b'#' | b'?') {
        return false;
    }
    let scheme_end = url
        .bytes()
        .position(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')));
    !(first.is_ascii_alphabetic() && scheme_end.is_some_and(|end| url.as_bytes()[end] == b':'))
}

/// `(end of contents, index after the token)` for a string whose contents
/// start at `i`. An unescaped newline ends it unterminated, as in CSS.
fn string_end(bytes: &[u8], mut i: usize, quote: u8) -> (usize, usize) {
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'\n' | b'\r' | b'\x0c' => return (i, i),
            b if b == quote => return (i, i + 1),
            _ => i += 1,
        }
    }
    (bytes.len(), bytes.len())
}

/// `(end of contents, index after the token)` for an unquoted `url(` whose
/// contents start at `i`.
fn unquoted_url_end(bytes: &[u8], mut i: usize) -> (usize, usize) {
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b')' => return (i, i + 1),
            _ => i += 1,
        }
    }
    (bytes.len(), bytes.len())
}

fn comment_end(bytes: &[u8], from: usize) -> usize {
    bytes[from..]
        .windows(2)
        .position(|pair| pair == b"*/")
        .map_or(bytes.len(), |at| from + at + 2)
}

/// `word` (ASCII, any case) at `at`, not continued by more identifier bytes.
fn word_at(bytes: &[u8], at: usize, word: &[u8]) -> bool {
    bytes
        .get(at..at + word.len())
        .is_some_and(|found| found.eq_ignore_ascii_case(word))
        && !bytes.get(at + word.len()).is_some_and(|&b| is_ident(b))
}

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'\\') || !b.is_ascii()
}

fn is_whitespace(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c')
}

#[cfg(test)]
mod tests;
