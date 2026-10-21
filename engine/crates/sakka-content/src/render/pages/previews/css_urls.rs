//! Rebase the relative URLs of a stylesheet that is inlined into a page it
//! was not written for.
//!
//! An inline `<style>` resolves relative URLs against the page's URL, not
//! against the file the CSS came from. Prefixing each relative `url()` and
//! `@import` target with that file's directory restores what the author
//! wrote. The rewrite is lexical: it skips comments and strings, inserts the
//! prefix and keeps every other byte, quoting and escapes included.
//!
//! Left as written: absolute and root-relative URLs, fragment-only references
//! (`url(#filter)` names an element of the page itself), query-only and empty
//! URLs, URLs that start with an escape, and the bare-string form of
//! `image-set()`.

/// Prefix every relative `url()` and `@import` target in `css` with
/// `directory`, which ends in `/` and holds nothing that can end a CSS string
/// or URL token.
pub(super) fn rebase(css: &str, directory: &str) -> String {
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
        if is_relative(&self.css[at..end]) {
            self.text.push_str(&self.css[self.copied..at]);
            self.text.push_str(self.directory);
            self.copied = at;
        }
    }

    fn finish(mut self) -> String {
        self.text.push_str(&self.css[self.copied..]);
        self.text
    }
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
mod tests {
    use super::*;

    const DIR: &str = "/static/themes/vanilla-base/";

    #[test]
    fn rebases_relative_imports_and_urls() {
        for (css, expected) in [
            (
                r#"@import url("interactions.css") layer(theme);"#,
                r#"@import url("/static/themes/vanilla-base/interactions.css") layer(theme);"#,
            ),
            (
                r#"@import 'print.css' print;"#,
                r#"@import '/static/themes/vanilla-base/print.css' print;"#,
            ),
            (
                "@IMPORT URL( fonts.css );",
                "@IMPORT URL( /static/themes/vanilla-base/fonts.css );",
            ),
            (
                "@font-face{src:url(fonts/inter.woff2)format(\"woff2\")}",
                "@font-face{src:url(/static/themes/vanilla-base/fonts/inter.woff2)format(\"woff2\")}",
            ),
            (
                ".x{background:url('img/a b.png'),url(\"./c.png\"),url(../d.png)}",
                ".x{background:url('/static/themes/vanilla-base/img/a b.png'),url(\"/static/themes/vanilla-base/./c.png\"),url(/static/themes/vanilla-base/../d.png)}",
            ),
        ] {
            assert_eq!(rebase(css, DIR), expected, "{css}");
        }
    }

    #[test]
    fn leaves_absolute_fragment_and_non_url_text_alone() {
        for css in [
            r##".goo{filter:url("#sakka-goo")}"##,
            ".x{background:url(/media/a.png)}",
            ".x{background:url(//cdn.example/a.png)}",
            ".x{background:url(https://example.com/a.png)}",
            ".x{background:url(data:image/svg+xml,%3Csvg%3E)}",
            ".x{background:url(\"\")}",
            ".x{background:url(?v=2)}",
            ".x{background:url(\\2f a.png)}",
            "/* url(a.png) @import 'b.css'; */",
            r#".x::before{content:"url(a.png)"}"#,
            ".x{background:my-url(a.png)}",
            "@importer 'a.css';",
            r#".x{grid-template-areas:"a"}@media print{.y{content:'z'}}"#,
        ] {
            assert_eq!(rebase(css, DIR), css, "{css}");
        }
    }

    #[test]
    fn a_bare_string_is_an_import_target_only_before_the_first_url() {
        let css = r#"@import url(a.css) supports(content:"b.css");.x{content:"c.css"}"#;
        assert_eq!(
            rebase(css, DIR),
            r#"@import url(/static/themes/vanilla-base/a.css) supports(content:"b.css");.x{content:"c.css"}"#
        );
    }

    #[test]
    fn escapes_and_unterminated_tokens_do_not_end_a_token_early() {
        assert_eq!(
            rebase(
                r#".x{background:url("a\"b.png")}.y{background:url(c.png)}"#,
                DIR
            ),
            r#".x{background:url("/static/themes/vanilla-base/a\"b.png")}.y{background:url(/static/themes/vanilla-base/c.png)}"#
        );
        assert_eq!(
            rebase(
                ".x{background:url(a\\)b.png)}.y{background:url(c.png)}",
                DIR
            ),
            ".x{background:url(/static/themes/vanilla-base/a\\)b.png)}.y{background:url(/static/themes/vanilla-base/c.png)}"
        );
        for css in [
            "/* unterminated url(a.png)",
            ".x{content:\"unterminated",
            "url(",
        ] {
            assert_eq!(rebase(css, DIR), css, "{css}");
        }
    }
}
