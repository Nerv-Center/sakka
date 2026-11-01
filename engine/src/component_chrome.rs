//! CSS values of the theme component settings (Shape, Cards, Buttons) that the
//! build writes into each theme's stylesheet and the admin previews draw with.
//! Shared by the builder and the API, so both show the same values; it holds
//! no I/O and knows nothing of either layer.

/// The `--radius`, `--radius-sm` and `--radius-lg` values of a Shape preset.
/// Unknown presets get the `soft` values, the default.
pub(crate) fn shape_radii(preset: &str) -> (&'static str, &'static str, &'static str) {
    match preset {
        "sharp" => ("0", "0", "0"),
        "rounded" => ("0.75rem", "0.375rem", "1rem"),
        _ => ("0.5rem", "0.25rem", "0.75rem"),
    }
}

/// The `--shadow` and `--shadow-lg` values of a Cards depth.
pub(crate) struct CardShadows {
    pub(crate) light: (&'static str, &'static str),
    /// For a dark page: darker, so the shadow still shows on a dark
    /// background. None when the depth has no shadow.
    pub(crate) dark: Option<(&'static str, &'static str)>,
}

/// The card shadows of a Cards depth. Unknown depths get `subtle`, whose
/// values are the base theme's own `--shadow` and `--shadow-lg`.
pub(crate) fn card_shadows(depth: &str) -> CardShadows {
    match depth {
        "flat" => CardShadows {
            light: ("none", "none"),
            dark: None,
        },
        "elevated" => CardShadows {
            light: ("0 2px 8px rgb(0 0 0 / 12%)", "0 8px 24px rgb(0 0 0 / 18%)"),
            dark: Some(("0 2px 8px rgb(0 0 0 / 40%)", "0 8px 24px rgb(0 0 0 / 50%)")),
        },
        _ => CardShadows {
            light: ("0 1px 3px rgb(0 0 0 / 8%)", "0 4px 12px rgb(0 0 0 / 12%)"),
            dark: Some(("0 1px 3px rgb(0 0 0 / 30%)", "0 4px 12px rgb(0 0 0 / 40%)")),
        },
    }
}

/// The `--btn-shadow` value of a Buttons depth. Unknown depths get `subtle`.
pub(crate) fn button_shadow(depth: &str) -> &'static str {
    match depth {
        "flat" => "none",
        "raised" => "0 2px 4px rgb(0 0 0 / 12%)",
        _ => "0 1px 2px rgb(0 0 0 / 8%)",
    }
}

/// The border value of a Cards or Buttons `borders` setting. Unknown values
/// get `hairline`.
pub(crate) fn chrome_border(borders: &str) -> &'static str {
    match borders {
        "none" => "none",
        "visible" => "1px solid var(--border)",
        _ => "1px solid color-mix(in srgb, var(--border) 50%, transparent)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_settings_get_the_defaults() {
        assert_eq!(shape_radii("pill"), shape_radii("soft"));
        assert_eq!(button_shadow(""), button_shadow("subtle"));
        assert_eq!(card_shadows("").light, card_shadows("subtle").light);
        assert_eq!(chrome_border("thick"), chrome_border("hairline"));
    }

    #[test]
    fn flat_cards_have_no_shadow_in_either_mode() {
        let flat = card_shadows("flat");
        assert_eq!(flat.light, ("none", "none"));
        assert!(flat.dark.is_none());
    }

    #[test]
    fn sharp_corners_have_no_radius() {
        assert_eq!(shape_radii("sharp"), ("0", "0", "0"));
    }
}
