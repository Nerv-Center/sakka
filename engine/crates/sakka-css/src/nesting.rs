//! Bound what a stylesheet can cost the CSS parser, before the parser sees it.
//!
//! [`past_parser_limits`] finds input past any limit first, so each caller can
//! treat it the way it treats a stylesheet that does not parse. Each limit has
//! its own job:
//!
//! - Nesting depth bounds the stack: the parser recurses into every `{`, `(` and
//!   `[`.
//! - Parenthesis depth bounds retries: a value that fails to parse as `calc()` or
//!   `min()`, or holds a `var()`, is tried again at each level, and the time at
//!   most doubles with each one. `atan2()` counts as four levels.
//! - Terms per block bound the depth of a parsed sum, which has no brackets for
//!   the other limits to count.
//! - Cost keeps total time linear in the input. Each byte costs more the deeper
//!   it is read, for the retries around it, and comments and whitespace count as
//!   any other byte.
//!
//! The check does not cover work that is linear per byte: a larger stylesheet
//! still takes longer, at up to about 1 s per MiB in a release build, and
//! about 1.8 s on `scan`, which parses twice.
//!
//! The check walks the tokens of the parser's own tokenizer, so what it counts
//! as a block is what the parser enters: a comment, a string, a URL token, or a
//! closer that matches nothing means here what it means there. A `+` in any of
//! those, in a name, or as the sign of a number is not a term. Its own recursion
//! stops at the limit, a block it does not enter is skipped without recursing,
//! and the walk ends as soon as the running cost passes the limit.

use cssparser::{ParseError, Parser, ParserInput, Token};

/// How deep brackets of any kind may nest. Measured with `@media`, the most
/// expensive level, in `sakka build` on the 1 MiB main thread of Windows: a
/// debug build has room for 35 levels, a release build for 265. Stylesheets in
/// use nest under ten; a bundled import adds one level for each file.
pub(crate) const MAX_NESTING_DEPTH: usize = 32;

/// How deep parentheses may nest. One release-build declaration takes 0.8 ms to
/// fail at 10 levels, 70 ms at 16 and 1.4 s at 20. Of 1,381 stylesheets measured
/// none went past 4. On a short sheet the cost limit leaves room for one bare value
/// of 10 levels; a value with more at each level needs a longer sheet.
pub(crate) const MAX_PAREN_DEPTH: usize = 10;

/// How many `+`, `-`, `*` or `/` tokens one block may hold between two commas,
/// inside a parenthesis or function. This bounds the depth of a parsed sum. Of
/// 997 stylesheets measured none held more than 7. Ten levels of 32 are 320
/// terms in one path and fit a 1 MiB stack in a debug build.
/// The parser adds a sum to a sum side by side, so a path stays that long however
/// many sums a block adds. The cost limit allows ten such levels on a sheet of
/// 30,435 B with each term spelled `x+`, and of 95,907 B with `1px + `.
pub(crate) const MAX_TERMS_PER_BLOCK: u64 = 32;

/// The cost any stylesheet may reach, whatever its size. One short rule holding
/// one bare value of ten levels of `calc()` costs 9,219, and must pass on a short
/// sheet. Of 997 stylesheets measured, the highest cost on one up to 4 KiB was
/// 5,282.
pub(crate) const BASE_COST: u64 = 12 * 1024;

/// What each byte of the stylesheet adds to the limit, so the worst parse stays
/// linear in the input. Of 997 stylesheets measured, none over 4 KiB cost more than
/// 2.1 per byte. In a release build, sheets built to spend the whole limit take at
/// worst 3.4 ms at 1 KiB, 63 ms at 64 KiB and 990 ms at 1 MiB, and on `scan`, which
/// parses twice, 6.5 ms, 127 ms and 1.8 s.
pub(crate) const COST_PER_BYTE: u64 = 5;

/// Whether `css` is past any limit: blocks nested deeper than
/// [`MAX_NESTING_DEPTH`], parentheses and functions deeper than
/// [`MAX_PAREN_DEPTH`], more than [`MAX_TERMS_PER_BLOCK`] terms between commas, or
/// a cost over [`BASE_COST`] plus [`COST_PER_BYTE`] for each byte.
pub(crate) fn past_parser_limits(css: &str) -> bool {
    let limit = BASE_COST + COST_PER_BYTE * css.len() as u64;
    let mut input = ParserInput::new(css);
    walk_blocks(&mut Parser::new(&mut input), 0, 0, &mut 0, limit).is_err()
}

/// Enter each block in `parser`, which is `depth` blocks deep with `parens` of
/// them parentheses or functions, adding to the running `cost`: each byte read
/// here, shifted left by `parens`. An error means a limit was passed. A closer is
/// charged to the block around it. The term count is this block's own: a nested
/// block starts from zero and this one carries on after it. A comma starts it
/// again, since each argument is parsed on its own.
fn walk_blocks<'i>(
    parser: &mut Parser<'i, '_>,
    depth: usize,
    parens: usize,
    cost: &mut u64,
    limit: u64,
) -> Result<(), ParseError<'i, ()>> {
    let mut charged_to = parser.position().byte_index();
    let charge = |parser: &Parser<'i, '_>, cost: &mut u64, charged_to: &mut usize| {
        let read_to = parser.position().byte_index();
        *cost += ((read_to - *charged_to) as u64) << parens;
        *charged_to = read_to;
    };
    let mut terms = 0;
    while let Ok(token) = parser.next_including_whitespace_and_comments() {
        let inner_parens = match token {
            Token::Delim('+' | '-' | '*' | '/') if parens > 0 => {
                terms += 1;
                None
            }
            Token::Comma => {
                terms = 0;
                None
            }
            // Counts as four levels; see the module comment.
            Token::Function(name) if name.eq_ignore_ascii_case("atan2") => Some(parens + 4),
            Token::Function(_) | Token::ParenthesisBlock => Some(parens + 1),
            Token::SquareBracketBlock | Token::CurlyBracketBlock => Some(parens),
            _ => None,
        };
        charge(parser, cost, &mut charged_to);
        if terms > MAX_TERMS_PER_BLOCK || *cost > limit {
            return Err(parser.new_custom_error(()));
        }
        let Some(inner_parens) = inner_parens else {
            continue;
        };
        let depth = depth + 1;
        if depth > MAX_NESTING_DEPTH || inner_parens > MAX_PAREN_DEPTH {
            return Err(parser.new_custom_error(()));
        }
        parser.parse_nested_block(|nested| {
            let walked = walk_blocks(nested, depth, inner_parens, cost, limit);
            charged_to = nested.position().byte_index();
            walked
        })?;
    }
    charge(parser, cost, &mut charged_to);
    if *cost > limit {
        return Err(parser.new_custom_error(()));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
