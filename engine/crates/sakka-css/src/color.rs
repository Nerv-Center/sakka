//! Convert concrete CSS colors into numeric sRGB. Never emit or execute CSS.

/// Return RGBA bytes for a bounded, concrete sRGB color, or no value.
pub fn parse_srgba(value: &str) -> Option<[u8; 4]> {
    use lightningcss::{traits::Parse, values::color::CssColor};

    if value.len() > 256 || crate::nesting::past_parser_limits(value) {
        return None;
    }
    let value = value.trim();
    if value.contains('(') {
        let function = value.split_once('(')?.0.to_ascii_lowercase();
        if !matches!(function.as_str(), "rgb" | "rgba" | "hsl" | "hsla" | "hwb")
            || value.bytes().filter(|b| *b == b'(').count() != 1
        {
            return None;
        }
    }
    match CssColor::parse_string(value).ok()? {
        CssColor::RGBA(color) => Some([color.red, color.green, color.blue, color.alpha]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concrete_colors_become_channels() {
        for (value, expected) in [
            ("#abc", [170, 187, 204, 255]),
            ("#12345680", [18, 52, 86, 128]),
            ("rebeccapurple", [102, 51, 153, 255]),
            ("rgb(255 0 0 / 50%)", [255, 0, 0, 128]),
            ("hsl(120 100% 50%)", [0, 255, 0, 255]),
            ("transparent", [0, 0, 0, 0]),
        ] {
            assert_eq!(parse_srgba(value), Some(expected), "{value}");
        }
    }

    #[test]
    fn rejects_resources_context_and_trailing_css() {
        for value in [
            "url(https://example.invalid/image)",
            "var(--accent)",
            "currentColor",
            "CanvasText",
            "inherit",
            "#ffffff; background:red",
            "red blue",
            "</style><script>alert(1)</script>",
            "expression(alert(1))",
            "@import 'evil.css'",
            "light-dark(white, black)",
            "color(display-p3 1 0 0)",
            "rgb(calc(1 + 2) 0 0)",
            "alpha(from red / 50%)",
            "",
        ] {
            assert_eq!(parse_srgba(value), None, "{value}");
        }
        assert_eq!(parse_srgba(&" ".repeat(257)), None);
    }
}
