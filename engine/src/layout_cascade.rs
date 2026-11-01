//! Layout cascade resolution: instance override → theme default → builtin.
//!
//! Pure functions shared by the builder (which resolves once per theme) and
//! the layout API (which resolves for the default theme), so the two can
//! never disagree about what a value means.

use sakka_content::render::manifest::LayoutDefaults;
use sakka_db::settings::LayoutOverrides;
use serde::Serialize;

pub const BUILTIN_MAX_WIDTH: i64 = 48;
pub const BUILTIN_STICKY_NAV: bool = false;
pub const BUILTIN_GRID_MIN_WIDTH: i64 = 16;
pub const BUILTIN_POST_WIDTH: i64 = 42;
pub const BUILTIN_TOC: &str = "floating";
pub const BUILTIN_SHOW_TAGS: bool = true;
pub const BUILTIN_SHOW_DATE: bool = true;
pub const BUILTIN_SHOW_AUTHOR: bool = true;

/// Where a resolved value came from — the visible-source leg of the cascade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Instance,
    Theme,
    Builtin,
}

/// The effective layout for one theme, after the cascade.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct EffectiveLayout {
    pub max_width: i64,
    pub sticky_nav: bool,
    pub grid_min_width: i64,
    pub grid_max_columns: i64,
    pub post_width: i64,
    pub post_follows_page: bool,
    pub toc: String,
    pub show_tags: bool,
    pub show_date: bool,
    pub show_author: bool,
}

/// Per-field provenance, parallel to [`EffectiveLayout`].
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct LayoutSources {
    pub max_width: Source,
    pub sticky_nav: Source,
    pub grid_min_width: Source,
    pub grid_max_columns: Source,
    pub post_width: Source,
    pub post_follows_page: Source,
    pub toc: Source,
    pub show_tags: Source,
    pub show_date: Source,
    pub show_author: Source,
}

fn leg<T>(ov: Option<T>, theme: Option<T>, builtin: T) -> (T, Source) {
    if let Some(v) = ov {
        return (v, Source::Instance);
    }
    if let Some(v) = theme {
        return (v, Source::Theme);
    }
    (builtin, Source::Builtin)
}

pub fn resolve_layout(
    ov: &LayoutOverrides,
    theme: Option<&LayoutDefaults>,
) -> (EffectiveLayout, LayoutSources) {
    let (max_width, s_mw) = leg(
        ov.max_width,
        theme.and_then(|l| l.max_width),
        BUILTIN_MAX_WIDTH,
    );
    let (sticky_nav, s_sn) = leg(
        ov.sticky_nav,
        theme.and_then(|l| l.sticky_nav),
        BUILTIN_STICKY_NAV,
    );
    let (grid_min_width, s_gw) = leg(
        ov.grid_min_width,
        theme.and_then(|l| l.grid_min_width),
        BUILTIN_GRID_MIN_WIDTH,
    );
    // Keep existing uncapped grids and independent body widths unchanged.
    let (grid_max_columns, s_gc) = leg(
        ov.grid_max_columns.filter(|v| (0..=6).contains(v)),
        theme
            .and_then(|l| l.grid_max_columns)
            .filter(|v| (0..=6).contains(v)),
        0,
    );
    let (post_follows_page, s_pf) = leg(
        ov.post_follows_page,
        theme.and_then(|l| l.post_follows_page),
        false,
    );
    let (post_width, s_pw) = leg(
        ov.post_width,
        theme.and_then(|l| l.post_width),
        BUILTIN_POST_WIDTH,
    );
    let (toc, s_toc) = leg(
        ov.toc.clone(),
        theme.and_then(|l| l.toc.clone()),
        BUILTIN_TOC.to_string(),
    );
    let (show_tags, s_tags) = leg(
        ov.show_tags,
        theme.and_then(|l| l.show_tags),
        BUILTIN_SHOW_TAGS,
    );
    let (show_date, s_date) = leg(
        ov.show_date,
        theme.and_then(|l| l.show_date),
        BUILTIN_SHOW_DATE,
    );
    // show_author has no theme leg: no theme renders an author (dormant key).
    let (show_author, s_author) = leg(ov.show_author, None, BUILTIN_SHOW_AUTHOR);

    (
        EffectiveLayout {
            max_width,
            sticky_nav,
            grid_min_width,
            grid_max_columns,
            post_follows_page,
            post_width,
            toc,
            show_tags,
            show_date,
            show_author,
        },
        LayoutSources {
            max_width: s_mw,
            sticky_nav: s_sn,
            grid_min_width: s_gw,
            grid_max_columns: s_gc,
            post_follows_page: s_pf,
            post_width: s_pw,
            toc: s_toc,
            show_tags: s_tags,
            show_date: s_date,
            show_author: s_author,
        },
    )
}

/// The CSS block the builder appends for one theme — extracted pure so the
/// emission is testable without a filesystem. It sits in the `sakka-settings`
/// layer: it beats the theme and its tokens, and loses to the reader's own
/// settings and the site's custom CSS. With sticky nav on, a fallback header
/// background follows in `theme.base`.
pub fn layout_css(l: &EffectiveLayout) -> String {
    let body_width = if l.post_follows_page {
        "100%".to_owned()
    } else {
        format!("{}rem", l.post_width)
    };
    let mut css = format!(
        "\n/* layout vars — auto-generated */\n\
         @layer sakka-settings {{\n\
         :root {{\n\
         \t--max-width: {}rem;\n\
         \t--grid-min-width: {}rem;\n\
         \t--post-width: {};\n\
         }}\n",
        l.max_width, l.grid_min_width, body_width
    );
    if l.grid_max_columns > 0 {
        // Only regular space-card grids: section-specific arrangements own
        // their columns and spans. The gap variable is shared with the base grid.
        css.push_str(&format!(
            ".space-grid:not(.space-grid--minimal):not([data-layout]), .space-grid:not(.space-grid--minimal)[data-layout=\"cards\"] {{ grid-template-columns: repeat(auto-fill, minmax(min(100%, max(var(--grid-min-width, 16rem), calc((100% - {} * var(--grid-gap, 1rem)) / {}))), 1fr)); }}\n",
            l.grid_max_columns - 1, l.grid_max_columns
        ));
    }
    if l.sticky_nav {
        // Stick the HEADER, not the nav: the nav is the header's only child,
        // so sticky on it has zero travel and never engages. The header's
        // background stays the theme's (`.sakka-site-header` in shell.css, or
        // a skin's), which keeps content from showing through as it scrolls.
        // The old class name stays for themes whose own base.html predates the
        // standard names.
        css.push_str(
            ".sakka-site-header, .site-header { position: sticky; top: 0; z-index: 100; }\n",
        );
    }
    css.push_str(&format!(
        ".post-body {{ max-width: var(--post-width, {}rem); }}\n",
        l.post_width
    ));
    if l.toc == "none" {
        css.push_str(".toc-float { display: none !important; }\n");
    }
    if !l.show_tags {
        css.push_str(".post-header .tags { display: none !important; }\n");
    }
    if !l.show_date {
        css.push_str(".post-header .post-meta time { display: none !important; }\n");
    }
    if !l.show_author {
        css.push_str(".post-header .post-author { display: none !important; }\n");
    }
    css.push_str("}\n");
    if l.sticky_nav {
        // A sticky header needs a background, or the page shows through it as
        // it scrolls. Copies of older themes have no rule for it, so give one
        // in the base sublayer: every rule a theme writes directly in its
        // layer still wins.
        css.push_str(
            "@layer theme.base { .sakka-site-header, .site-header { background-color: var(--nav-bg, var(--bg)); } }\n",
        );
    }
    css
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme_posture() -> LayoutDefaults {
        LayoutDefaults {
            max_width: Some(60),
            sticky_nav: Some(true),
            grid_min_width: None,
            grid_max_columns: None,
            post_follows_page: None,
            post_width: None,
            toc: Some("none".into()),
            show_tags: Some(false),
            show_date: None,
        }
    }

    #[test]
    fn builtin_when_nothing_set() {
        let (l, s) = resolve_layout(&LayoutOverrides::default(), None);
        assert_eq!(l.max_width, BUILTIN_MAX_WIDTH);
        assert_eq!(s.max_width, Source::Builtin);
        assert_eq!(l.toc, "floating");
        assert!(l.show_tags);
    }

    #[test]
    fn theme_default_fills_unset_fields() {
        let (l, s) = resolve_layout(&LayoutOverrides::default(), Some(&theme_posture()));
        assert_eq!(l.max_width, 60);
        assert_eq!(s.max_width, Source::Theme);
        assert!(l.sticky_nav);
        assert!(!l.show_tags);
        // the theme didn't declare grid_min_width → builtin
        assert_eq!(l.grid_min_width, BUILTIN_GRID_MIN_WIDTH);
        assert_eq!(s.grid_min_width, Source::Builtin);
    }

    #[test]
    fn instance_override_wins_over_theme() {
        let ov = LayoutOverrides {
            max_width: Some(72),
            ..Default::default()
        };
        let (l, s) = resolve_layout(&ov, Some(&theme_posture()));
        assert_eq!(l.max_width, 72);
        assert_eq!(s.max_width, Source::Instance);
        // untouched fields still inherit from the theme
        assert!(l.sticky_nav);
        assert_eq!(s.sticky_nav, Source::Theme);
    }

    /// The header's colour is the theme's: the settings layer beats every
    /// theme rule, so a background here would hide a skin's header colour.
    #[test]
    fn sticky_header_leaves_the_background_to_the_theme() {
        let (l, _) = resolve_layout(&LayoutOverrides::default(), Some(&theme_posture()));
        let css = layout_css(&l);
        let rule = css
            .lines()
            .find(|line| line.starts_with(".sakka-site-header, .site-header {"))
            .expect("sticky rule");
        assert_eq!(
            rule,
            ".sakka-site-header, .site-header { position: sticky; top: 0; z-index: 100; }"
        );
        // A fallback for themes without a header background, below every rule
        // a theme writes directly in its layer, and outside the settings block.
        let fallback = "@layer theme.base { .sakka-site-header, .site-header { background-color: var(--nav-bg, var(--bg)); } }\n";
        assert!(css.ends_with(fallback), "{css}");
    }

    #[test]
    fn no_header_fallback_without_sticky_nav() {
        let (l, _) = resolve_layout(&LayoutOverrides::default(), None);
        assert!(!l.sticky_nav);
        assert!(!layout_css(&l).contains("theme.base"));
    }

    #[test]
    fn css_reflects_resolved_values() {
        let (l, _) = resolve_layout(&LayoutOverrides::default(), Some(&theme_posture()));
        let css = layout_css(&l);
        assert!(css.contains("--max-width: 60rem"));
        assert!(css.contains(".sakka-site-header, .site-header { position: sticky"));
        assert!(css.contains(".post-header .tags { display: none"));
        assert!(css.contains(".toc-float { display: none"));
        assert!(
            !css.contains(".post-meta time { display: none"),
            "show_date stays visible"
        );
    }
}
