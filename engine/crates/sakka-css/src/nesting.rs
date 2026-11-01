//! Bound how deep blocks and parentheses nest in what reaches the CSS parser.
//!
//! The parser recurses into every `{`, `(` and `[`, and a stack overflow
//! cannot be caught. [`nested_too_deep`] finds input past either limit first, so
//! each caller can treat it the way it treats a stylesheet that does not parse.
//! The check bounds those two depths only. It does not bound the size or cost of
//! what the parser builds within them.
//!
//! Parentheses have a lower limit, because they cost time before they cost
//! stack: a value that fails to parse as `calc()` or `min()`, or holds a `var()`,
//! is tried again at each level, and the time doubles with each one.
//!
//! The check walks the tokens of the parser's own tokenizer, so what it counts
//! as a block is what the parser enters: a comment, a string, a URL token, or a
//! closer that matches nothing means here what it means there. Its own recursion
//! stops at the limit, and a block it does not enter is skipped without recursing.

use cssparser::{ParseError, Parser, ParserInput, Token};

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

/// Whether blocks in `css` nest deeper than [`MAX_NESTING_DEPTH`], or
/// parentheses and functions deeper than [`MAX_PAREN_DEPTH`].
pub(crate) fn nested_too_deep(css: &str) -> bool {
    let mut input = ParserInput::new(css);
    walk_blocks(&mut Parser::new(&mut input), 0, 0).is_err()
}

/// Enter each block in `parser`, which is `depth` blocks deep with `parens` of
/// them parentheses or functions. An error means a limit was passed.
fn walk_blocks<'i>(
    parser: &mut Parser<'i, '_>,
    depth: usize,
    parens: usize,
) -> Result<(), ParseError<'i, ()>> {
    while let Ok(token) = parser.next_including_whitespace_and_comments() {
        let parens = match token {
            Token::Function(_) | Token::ParenthesisBlock => parens + 1,
            Token::SquareBracketBlock | Token::CurlyBracketBlock => parens,
            _ => continue,
        };
        let depth = depth + 1;
        if depth > MAX_NESTING_DEPTH || parens > MAX_PAREN_DEPTH {
            return Err(parser.new_custom_error(()));
        }
        parser.parse_nested_block(|nested| walk_blocks(nested, depth, parens))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
