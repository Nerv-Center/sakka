//! Append resolved component properties to built theme styles.

use crate::builder::enrichment::merge_component_cfg;
use anyhow::Result;
use std::path::Path;

/// The rules of each figure style, as written in the theme's `post.css`: what
/// follows the figure in the selector, and the declarations.
const FIGURE_STYLES: &[(&str, &[(&str, &str)])] = &[
    (
        "shadow",
        &[
            (
                "",
                "box-shadow: 0 4px 16px rgb(0 0 0 / 12%), 0 1px 4px rgb(0 0 0 / 8%); \
                 border-radius: var(--radius); overflow: hidden; background: var(--card-bg);",
            ),
            (" figcaption", "padding: 0.5rem 0.75rem;"),
        ],
    ),
    (
        "polaroid",
        &[
            (
                "",
                "background: #fff; padding: 0.75rem 0.75rem 0; \
                 box-shadow: 0 2px 12px rgb(0 0 0 / 10%); transform: rotate(-1deg); \
                 color: #222; --code-bg: #f4f4f4;",
            ),
            (" img", "border-radius: 0;"),
            (
                " figcaption",
                "padding: 0.75rem 0 1rem; font-family: var(--font-serif); \
                 font-style: italic; color: #555;",
            ),
        ],
    ),
    (
        "editorial",
        &[
            ("", "border: 1px solid var(--border); padding: 1rem;"),
            (
                " figcaption",
                "margin-top: 0.75rem; padding-top: 0.5rem; border-top: 1px solid var(--border); \
                 font-family: var(--font-serif); font-size: 0.8rem;",
            ),
        ],
    ),
    (
        "vintage",
        &[
            (
                "",
                "padding: 0.6rem; background: linear-gradient(145deg, \
                 var(--color-vintage-grad-start, #f5f0e8), var(--color-vintage-grad-mid, #e8e0d0), \
                 var(--color-vintage-grad-end, #f2ece2)); \
                 border: 2px solid var(--color-vintage-border, #c4b89c); \
                 box-shadow: inset 0 0 40px rgb(0 0 0 / 8%), inset 0 0 4px rgb(0 0 0 / 4%), \
                 0 2px 8px rgb(0 0 0 / 10%); position: relative; \
                 color: #3a3226; --code-bg: #e8e0d0;",
            ),
            (
                "::before",
                "content: ''; position: absolute; inset: 0; pointer-events: none; \
                 background: radial-gradient(ellipse at center, transparent 50%, \
                 rgb(0 0 0 / 8%) 100%); z-index: 1;",
            ),
            (
                " img",
                "filter: sepia(0.2); border-radius: 0; border: 1px solid rgb(0 0 0 / 10%);",
            ),
            (
                " figcaption",
                "color: var(--color-vintage-caption, #7a6e5a); font-family: var(--font-serif); \
                 font-style: italic; margin-top: 0.6rem; letter-spacing: 0.01em;",
            ),
        ],
    ),
];

/// Rules that give figures in post bodies and prose the site's figure style.
///
/// They select the plain element, so a setting reaches compiled posts with no
/// recompile, and they skip a figure that names its own style. Only a name in
/// [`FIGURE_STYLES`] gives rules: the stored text never reaches the stylesheet,
/// and anything else, `none` included, gives nothing.
fn figure_style_css(style: &str) -> String {
    let Some((_, rules)) = FIGURE_STYLES.iter().find(|(name, _)| *name == style) else {
        return String::new();
    };
    let named = FIGURE_STYLES
        .iter()
        .map(|(name, _)| format!(".figure-{name}, .sakka-figure--{name}"))
        .collect::<Vec<_>>()
        .join(", ");
    rules
        .iter()
        .map(|(suffix, declarations)| {
            format!(
                ":is(.sakka-prose, .post-body) figure:not({named}){suffix} {{ {declarations} }}\n"
            )
        })
        .collect()
}

/// Read component config from DB and append CSS custom properties to the
/// built static/style.css. Idempotent — safe to call on every build.
/// `themes_dir` is the project themes directory (manifests provide each
/// theme's layout posture defaults).
pub(in crate::builder) async fn append_component_vars(
    output_dir: &Path,
    themes_dir: &Path,
    pool: &sakka_db::Pool,
    default_theme: &str,
) -> Result<()> {
    use crate::api::components::pattern_to_css;
    use sakka_db::settings as s;

    // Helper: extract string field from JSON blob or use code default
    let v = |cfg: &serde_json::Value, key: &str, default: &str| -> String {
        cfg.get(key)
            .and_then(|v| v.as_str())
            .unwrap_or(default)
            .to_string()
    };

    // ── Layout cascade ────────────────────────────────────────────────
    // One shared instance-override snapshot; each theme below resolves its
    // own posture (instance override → its manifest [layout] → builtin), so
    // no theme inherits another theme's look by accident.
    let layout_ov = s::build::layout_overrides(pool).await?;

    // ── Per-theme component vars ─────────────────────────────────────
    // Every theme the build publishes a stylesheet for: the assigned ones, the
    // default, and every theme folder, so an unassigned theme previews in the
    // editor with its own component settings. A theme without a built
    // stylesheet is skipped below.
    let default_theme = default_theme.to_string();
    let all_assignments = sakka_db::theme_assignments::get_all(pool).await?;
    let mut themes: std::collections::BTreeSet<String> =
        all_assignments.into_iter().map(|(_, t)| t).collect();
    themes.insert(default_theme.clone());
    // A themes folder that can't be listed (or read to the end) is logged, and
    // the build goes on with the themes found so far.
    match tokio::fs::read_dir(themes_dir).await {
        Ok(mut entries) => loop {
            match entries.next_entry().await {
                Ok(Some(entry)) => {
                    if entry.file_type().await.is_ok_and(|t| t.is_dir())
                        && let Ok(name) = entry.file_name().into_string()
                        && !name.starts_with('.')
                    {
                        themes.insert(name);
                    }
                }
                Ok(None) => break,
                Err(error) => {
                    tracing::warn!("Reading {} failed: {error}", themes_dir.display());
                    break;
                }
            }
        },
        Err(error) => tracing::warn!("Reading {} failed: {error}", themes_dir.display()),
    }

    // Every theme's stored component settings, in one query: theme -> name -> config.
    let mut stored: std::collections::HashMap<
        String,
        std::collections::HashMap<String, serde_json::Value>,
    > = std::collections::HashMap::new();
    for (theme, name, config) in
        sakka_db::theme_configs::get_all_in_scope(pool, "component").await?
    {
        stored.entry(theme).or_default().insert(name, config);
    }

    // Generate CSS for each theme from its own component configs.
    let generate_component_css = |spoiler_cfg: &serde_json::Value,
                                  carousel_cfg: &serde_json::Value,
                                  compare_cfg: &serde_json::Value,
                                  figure_cfg: &serde_json::Value,
                                  cards_cfg: &serde_json::Value,
                                  shape_cfg: &serde_json::Value,
                                  buttons_cfg: &serde_json::Value,
                                  has_dark_mode: bool|
     -> String {
        let blur = v(spoiler_cfg, "blur_amount", "10");
        let bg = v(spoiler_cfg, "placeholder_bg", "#111111");
        let fg = v(spoiler_cfg, "placeholder_fg", "#ffffff");
        let pattern = v(spoiler_cfg, "placeholder_pattern", "none");
        let image = v(spoiler_cfg, "placeholder_image", "");
        let placeholder_image = pattern_to_css(&pattern, &image);

        let cr_speed = v(carousel_cfg, "transition_speed", "300");
        let cr_height = v(carousel_cfg, "max_height", "500");
        let cr_fit = v(carousel_cfg, "object_fit", "contain");
        let cr_arrows = v(carousel_cfg, "show_arrows", "true");
        let cr_dots = v(carousel_cfg, "show_dots", "true");

        let cm_color = v(compare_cfg, "handle_color", "#ffffff");
        let cm_width = v(compare_cfg, "handle_width", "3");
        let cm_labels = v(compare_cfg, "show_labels", "true");

        // Global shape (was cards.shape, now its own component)
        let shape_preset = v(shape_cfg, "preset", "soft");
        // Fall back: if shape component not configured, check old cards.shape for compat
        let shape_preset = if shape_preset == "soft" {
            let legacy = v(cards_cfg, "shape", "");
            if legacy.is_empty() {
                shape_preset
            } else {
                legacy
            }
        } else {
            shape_preset
        };

        let cd_depth = v(cards_cfg, "depth", "subtle");
        let cd_borders = v(cards_cfg, "borders", "hairline");
        let cd_image = v(cards_cfg, "image_style", "dominant");

        let btn_depth = v(buttons_cfg, "depth", "subtle");
        let btn_borders = v(buttons_cfg, "borders", "hairline");

        let (card_radius, card_radius_sm, card_radius_lg) =
            crate::component_chrome::shape_radii(&shape_preset);
        let shadows = crate::component_chrome::card_shadows(&cd_depth);
        let (card_shadow, card_shadow_lg) = shadows.light;
        let card_border = crate::component_chrome::chrome_border(&cd_borders);
        let btn_shadow = crate::component_chrome::button_shadow(&btn_depth);
        let btn_border = crate::component_chrome::chrome_border(&btn_borders);

        // The site's settings sit in their own layer: after the theme and its
        // tokens, before the reader's settings and the site's custom CSS.
        let mut css = format!(
            "\n/* component vars — auto-generated */\n\
             @layer sakka-settings {{\n\
             :root {{\n\
             \t--spoiler-blur: {blur}px;\n\
             \t--spoiler-placeholder-bg: {bg};\n\
             \t--spoiler-placeholder-fg: {fg};\n\
             \t--spoiler-placeholder-image: {placeholder_image};\n\
             \t--carousel-transition: {cr_speed}ms;\n\
             \t--carousel-max-height: {cr_height}px;\n\
             \t--carousel-object-fit: {cr_fit};\n\
             \t--compare-handle-color: {cm_color};\n\
             \t--compare-handle-width: {cm_width}px;\n\
             \t--radius: {card_radius};\n\
             \t--radius-sm: {card_radius_sm};\n\
             \t--radius-lg: {card_radius_lg};\n\
             \t--shadow: {card_shadow};\n\
             \t--shadow-lg: {card_shadow_lg};\n\
             \t--card-border: {card_border};\n\
             \t--card-image-style: {cd_image};\n\
             \t--btn-shadow: {btn_shadow};\n\
             \t--btn-border: {btn_border};\n\
             }}\n"
        );
        // A theme with a dark mode gets dark card shadows where its token
        // colours turn dark: the :root values above would otherwise mask the
        // theme's own dark shadows.
        if has_dark_mode && let Some((dark, dark_lg)) = shadows.dark {
            css.push_str(&sakka_content::render::tokens::dark_mode_rules(&[
                format!("  --shadow: {dark};"),
                format!("  --shadow-lg: {dark_lg};"),
            ]));
        }
        if cr_arrows == "false" {
            css.push_str(".carousel-prev, .carousel-next { display: none !important; }\n");
        }
        if cr_dots == "false" {
            css.push_str(".carousel-dots { display: none !important; }\n");
        }
        if cm_labels == "false" {
            css.push_str(".compare-label, .sakka-compare-label { display: none !important; }\n");
        }
        css.push_str(&figure_style_css(&v(figure_cfg, "style", "none")));
        css.push_str("}\n");
        css
    };

    use tokio::io::AsyncWriteExt;

    for theme in &themes {
        // The theme's manifest provides both its layout posture and its
        // component-chrome defaults (the middle leg of each cascade).
        let manifest =
            sakka_content::render::manifest::ThemeManifest::load(&themes_dir.join(theme))
                .ok()
                .flatten();
        let mc = manifest
            .as_ref()
            .map(|m| m.components.clone())
            .unwrap_or_default();

        let own = stored.get(theme.as_str());
        let cfg = |name: &str| {
            merge_component_cfg(
                own.and_then(|configs| configs.get(name))
                    .unwrap_or(&serde_json::Value::Null),
                mc.get(name),
            )
        };
        let spoiler_cfg = cfg("spoiler");
        let carousel_cfg = cfg("carousel");
        let compare_cfg = cfg("compare");
        let figure_cfg = cfg("figure");
        let cards_cfg = cfg("cards");
        let shape_cfg = cfg("shape");
        let buttons_cfg = cfg("buttons");

        let component_css = generate_component_css(
            &spoiler_cfg,
            &carousel_cfg,
            &compare_cfg,
            &figure_cfg,
            &cards_cfg,
            &shape_cfg,
            &buttons_cfg,
            theme_has_dark_mode(themes_dir, theme),
        );

        // This theme's resolved layout posture.
        let manifest_layout = manifest.and_then(|m| m.layout);
        let (effective, _) =
            crate::layout_cascade::resolve_layout(&layout_ov, manifest_layout.as_ref());
        let theme_layout_css = crate::layout_cascade::layout_css(&effective);
        let full_css = format!("{theme_layout_css}{component_css}");

        if *theme == default_theme {
            // Default theme → /static/style.css
            let style_path = output_dir.join("static").join("style.css");
            if style_path.exists() {
                let mut file = tokio::fs::OpenOptions::new()
                    .append(true)
                    .open(&style_path)
                    .await?;
                file.write_all(full_css.as_bytes()).await?;
            }
        }
        // All themes (including default) → /static/themes/{name}/style.css
        let theme_style = output_dir
            .join("static")
            .join("themes")
            .join(theme)
            .join("style.css");
        if theme_style.exists() {
            let mut file = tokio::fs::OpenOptions::new()
                .append(true)
                .open(&theme_style)
                .await?;
            file.write_all(full_css.as_bytes()).await?;
        }
    }

    Ok(())
}

/// Whether `theme`'s tokens give it a dark mode (some token has a dark value),
/// so its token sheet emits dark rules. A theme whose tokens cannot be read
/// counts as light-only.
fn theme_has_dark_mode(themes_dir: &Path, theme: &str) -> bool {
    use sakka_content::render::{manifest, tokens};
    manifest::resolve_token_layers(themes_dir, theme)
        .and_then(|(base, delta)| tokens::token_dark_values(&base, delta.as_deref()))
        .is_ok_and(|dark| !dark.is_empty())
}

#[cfg(test)]
mod tests;
