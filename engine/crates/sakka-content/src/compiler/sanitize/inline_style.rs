//! Which declarations of a `style` attribute stay. A post may colour, align
//! and space its content and size its images and videos. It must not place
//! content over the page around it, so a property stays only when it is listed
//! here and its value is one the property's rule allows.
//!
//! What it does not do: check that a value is valid for its property. A
//! browser ignores a declaration it cannot read. Nor does it look at classes,
//! or at how an element with padding is laid out. The default theme clips the
//! element a post is in (`.post-body`) for what those can still draw outside
//! it; a theme with a stylesheet of its own has to do the same.

use cssparser::{Delimiter, ParseError, Parser, ParserInput, Token};

/// The deepest functions and brackets may nest in a kept value. The check
/// recurses into each, so this bounds the stack.
const MAX_VALUE_NESTING: u8 = 8;

/// The values a property may have.
#[derive(Clone, Copy)]
enum Allowed {
    /// Everything but a block in braces, which could end the declaration.
    AnyValue,
    /// Keywords. A length would move the text or draw outside its line.
    Keywords,
    /// Keywords and lengths of zero or more, written out. The sign of a
    /// function's result is not known here, and a negative margin pulls
    /// content over what is before it.
    Spacing,
    /// `none`, to remove the border a browser gives an iframe.
    NoBorder,
    /// A percentage up to 100%, so it never lifts a theme's own limit.
    UpToFullWidth,
}

impl Allowed {
    fn accepts(self, token: &Token<'_>) -> bool {
        match self {
            Self::AnyValue => true,
            Self::Keywords => matches!(token, Token::Ident(_)),
            Self::Spacing => match token {
                Token::Ident(_) => true,
                Token::Number { value, .. } | Token::Dimension { value, .. } => *value >= 0.0,
                Token::Percentage { unit_value, .. } => *unit_value >= 0.0,
                _ => false,
            },
            Self::NoBorder => {
                matches!(token, Token::Ident(keyword) if keyword.eq_ignore_ascii_case("none"))
            }
            Self::UpToFullWidth => {
                matches!(token, Token::Percentage { unit_value, .. } if (0.0..=1.0).contains(unit_value))
            }
        }
    }
}

/// The rule for `property` on `element`, `None` when it must go. `property` is
/// in lower case.
fn rule(element: &str, property: &str) -> Option<Allowed> {
    let media = matches!(element, "img" | "video" | "iframe");
    Some(match property {
        "color" | "background" | "background-color" => Allowed::AnyValue,
        // Alignment, and what Typst writes for text, lists, inline boxes and
        // equations.
        "text-align" | "text-decoration" | "font-variant-caps" | "list-style-type"
        | "white-space" | "display" | "math-shift" => Allowed::Keywords,
        "margin"
        | "margin-top"
        | "margin-right"
        | "margin-bottom"
        | "margin-left"
        | "margin-block"
        | "margin-block-start"
        | "margin-block-end"
        | "margin-inline"
        | "margin-inline-start"
        | "margin-inline-end" => Allowed::Spacing,
        "padding"
        | "padding-top"
        | "padding-right"
        | "padding-bottom"
        | "padding-left"
        | "padding-block"
        | "padding-block-start"
        | "padding-block-end"
        | "padding-inline"
        | "padding-inline-start"
        | "padding-inline-end" => Allowed::Spacing,
        // What the media and video helpers write.
        "width" | "height" | "object-fit" | "object-position" | "image-rendering"
        | "border-radius"
            if media =>
        {
            Allowed::AnyValue
        }
        "max-width" if media => Allowed::UpToFullWidth,
        "border" if media => Allowed::NoBorder,
        _ => return None,
    })
}

/// The declarations of `style` that may stay on `element`, as written and
/// separated by "; ". Empty when none may.
pub(super) fn filter(element: &str, style: &str) -> String {
    let mut input = ParserInput::new(style);
    let mut parser = Parser::new(&mut input);
    let mut kept = Vec::new();
    while !parser.is_exhausted() {
        // On an error the parser skips to the end of the declaration.
        let declaration = parser.parse_until_after(Delimiter::Semicolon, |declaration| {
            let start = declaration.position();
            let property = declaration.expect_ident()?.to_ascii_lowercase();
            declaration.expect_colon()?;
            match rule(element, &property) {
                Some(allowed) if value_is(declaration, allowed, 0) => {
                    Ok(declaration.slice_from(start).trim())
                }
                _ => Err(declaration.new_custom_error::<(), ()>(())),
            }
        });
        kept.extend(declaration);
    }
    kept.join("; ")
}

/// Whether `allowed` accepts every token up to the end of `value`, those
/// inside functions and brackets included.
fn value_is(value: &mut Parser<'_, '_>, allowed: Allowed, depth: u8) -> bool {
    loop {
        let opens_block = match value.next() {
            Err(_) => return true,
            Ok(Token::CurlyBracketBlock) => return false,
            Ok(token) if token.is_parse_error() || !allowed.accepts(token) => return false,
            Ok(token) => matches!(
                token,
                Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock
            ),
        };
        if opens_block {
            if depth == MAX_VALUE_NESTING {
                return false;
            }
            let inside = value.parse_nested_block(|block| {
                Ok::<_, ParseError<'_, ()>>(value_is(block, allowed, depth + 1))
            });
            if !matches!(inside, Ok(true)) {
                return false;
            }
        }
    }
}
