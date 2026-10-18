//! Validate literal resource strings in unparsed CSS.
//! Resource variables fail closed because the browser cascade can supply values
//! outside this stylesheet. Plain text and layout variables stay unrestricted.

use crate::{is_external_url, is_static_svg_reference};
use lightningcss::properties::custom::{Token, TokenList, TokenOrValue};

pub(crate) fn safe(tokens: &TokenList<'_>, svg: bool) -> bool {
    Check {
        svg,
        budget: 16_384,
    }
    .tokens(tokens, false, 0)
}

struct Check {
    svg: bool,
    budget: usize,
}

impl Check {
    fn tokens(&mut self, tokens: &TokenList<'_>, resource: bool, depth: usize) -> bool {
        if depth > 64 {
            return false;
        }
        let svg = self.svg;
        let allowed = |value: &str| {
            if svg {
                is_static_svg_reference(value)
            } else {
                !is_external_url(value)
            }
        };
        let mut raw_context = Vec::new();
        let mut resource = resource;
        for token in &tokens.0 {
            if self.budget == 0 {
                return false;
            }
            self.budget -= 1;
            match token {
                TokenOrValue::Url(url) if !allowed(url.url.as_ref()) => return false,
                TokenOrValue::Token(Token::UnquotedUrl(value)) if !allowed(value.as_ref()) => {
                    return false;
                }
                TokenOrValue::Token(Token::String(value))
                    if resource && !allowed(value.as_ref()) =>
                {
                    return false;
                }
                TokenOrValue::Token(Token::Function(name)) => {
                    if resource && computed_function(name.as_ref()) {
                        return false;
                    }
                    raw_context.push(resource);
                    resource = resource_context(name.as_ref(), resource);
                }
                TokenOrValue::Token(Token::CloseParenthesis) => {
                    if let Some(parent) = raw_context.pop() {
                        resource = parent;
                    }
                }
                TokenOrValue::Function(function) => {
                    if resource && computed_function(function.name.as_ref()) {
                        return false;
                    }
                    if !self.tokens(
                        &function.arguments,
                        resource_context(function.name.as_ref(), resource),
                        depth + 1,
                    ) {
                        return false;
                    }
                }
                TokenOrValue::Var(var) => {
                    if let Some(fallback) = &var.fallback
                        && !self.tokens(fallback, resource, depth + 1)
                    {
                        return false;
                    }
                    if resource {
                        return false;
                    }
                }
                TokenOrValue::Env(env) => {
                    if resource {
                        return false;
                    }
                    if let Some(fallback) = &env.fallback
                        && !self.tokens(fallback, false, depth + 1)
                    {
                        return false;
                    }
                }
                _ => {}
            }
        }
        true
    }
}

fn computed_function(name: &str) -> bool {
    name.starts_with("--")
        || ["var", "env", "attr"]
            .iter()
            .any(|candidate| name.eq_ignore_ascii_case(candidate))
}

fn resource_context(name: &str, parent: bool) -> bool {
    if name.eq_ignore_ascii_case("type") {
        return false; // image-set type("image/png") is a MIME type, not a URL.
    }
    parent
        || ["image-set", "-webkit-image-set", "image", "src", "url"]
            .iter()
            .any(|candidate| name.eq_ignore_ascii_case(candidate))
}
