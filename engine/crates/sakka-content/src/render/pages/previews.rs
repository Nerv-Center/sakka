//! Isolated previews for theme cards, sections and hero styles.
use super::*;

/// A self-contained sample cover (an inline gradient) so preview tiles need no
/// media fixture and every theme renders comparably.
pub(super) const SAMPLE_CARD_COVER: &str = "data:image/svg+xml,%3Csvg%20xmlns='http://www.w3.org/2000/svg'%20width='480'%20height='320'%3E%3Cdefs%3E%3ClinearGradient%20id='g'%20x1='0'%20y1='0'%20x2='1'%20y2='1'%3E%3Cstop%20offset='0'%20stop-color='%233a7bd5'/%3E%3Cstop%20offset='1'%20stop-color='%233aa17e'/%3E%3C/linearGradient%3E%3C/defs%3E%3Crect%20width='480'%20height='320'%20fill='url(%23g)'/%3E%3C/svg%3E";

/// The sample space (`sb`) the card preview renders against. A self-contained
/// blog space with an inline-gradient cover, so a preview needs no media fixture
/// and every theme/style renders comparably. Shared by the catalog-style tile
/// and the editor's ad-hoc live preview.
pub(super) fn card_preview_sample_sb() -> serde_json::Value {
    serde_json::json!({
        "name": "Sample Space",
        "description": "A short tagline appears here",
        "base_path": "/sample",
        "space_type": "blog",
        "card_visual": { "kind": "cover", "src": SAMPLE_CARD_COVER },
        "card_label": "Featured",
        "accent_color": "",
        "post_count": 12,
        "latest_post": { "title": "A recent post", "date": "2026-06-15" },
    })
}

/// Wrap a rendered card into the self-contained preview page shared by the
/// catalog-style tile and the editor's live preview.
///
/// Inlines the theme's source CSS (rather than linking `/static/themes/<theme>/`,
/// which serves the BUILD OUTPUT — a freshly created or just-edited theme has no
/// stylesheet there yet and would render unstyled), defines the `#sakka-goo`
/// filter the `custom` style needs, and constrains/centers the `.space-grid` so
/// the card sits at a representative width. `extra_css` is appended *after* the
/// inlined theme CSS, so the editor can pass the in-progress card CSS and have it
/// override any saved rules for the same style.
/// Neutralize any `</style` sequence in CSS bound for an inline `<style>` block so
/// it cannot close the tag and break out into markup. `\3c` is the CSS escape for
/// `<`, so a rule still parses identically (a literal `</style>` inside a
/// `content: "…"` string round-trips) while the HTML parser never sees `</style`.
/// The preview inlines the theme's `style.css` + the in-progress card CSS; without
/// this, admin-authored CSS containing `</style>` injects DOM into the same-origin
/// preview page. The strict CSP blocks scripts, but the breakout is closed here at
/// the source rather than leaning on CSP alone.
pub(super) fn neutralize_style_close(css: &str) -> std::borrow::Cow<'_, str> {
    static STYLE_CLOSE_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)</(style)").expect("style close pattern is valid"));
    STYLE_CLOSE_RE.replace_all(css, r"\3c/$1")
}

/// Wrap `inner_html` into a minimal self-contained preview page.
///
/// Used by both the card and section preview paths. Card callers pass
/// `<div class=\"space-grid space-grid--{style}\">{card_html}</div>` as
/// `inner_html` so the card output is byte-identical to before; section callers
/// pass the rendered `section.html` fragment directly (it already emits its own
/// `.section.section--<style>` container).
///
/// Inlines the theme's source CSS rather than linking `/static/themes/<theme>/`
/// (which only exists after a build), defines the `#sakka-goo` filter, and
/// constrains the `.space-grid` for card previews. `extra_css` is appended after
/// the theme CSS so in-progress edits win.
pub(super) fn wrap_preview_page(
    inner_html: &str,
    style_css: &str,
    anim_css: &str,
    extra_css: &str,
) -> String {
    // The three CSS inputs are theme- or author-supplied; neutralize any `</style`
    // before inlining so it can't close the tag. The static blocks below are
    // engine-controlled and need no escaping.
    let style_css = neutralize_style_close(style_css);
    let anim_css = neutralize_style_close(anim_css);
    let extra_css = neutralize_style_close(extra_css);
    format!(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<style>{style_css}</style>\
<style>{anim_css}</style>\
<style>{extra_css}</style>\
<style>html,body{{margin:0;background:var(--bg,#f6f7f9)}}body{{padding:16px;box-sizing:border-box}}\
.space-grid{{display:block;width:100%}}</style></head><body>\
<svg style=\"position:absolute;width:0;height:0\" aria-hidden=\"true\">\
<filter id=\"sakka-goo\" color-interpolation-filters=\"sRGB\">\
<feGaussianBlur in=\"SourceGraphic\" stdDeviation=\"6\" result=\"b\"/>\
<feColorMatrix in=\"b\" type=\"matrix\" values=\"1 0 0 0 0  0 1 0 0 0  0 0 1 0 0  0 0 0 26 -13\" result=\"g\"/>\
<feComposite in=\"SourceGraphic\" in2=\"g\" operator=\"atop\"/></filter></svg>\
{inner_html}</body></html>"
    )
}

// Keep the old name as a thin shim so the existing card callers stay unchanged.
// Card previews still wrap the card in the `.space-grid` div; section previews
// bypass this and call `wrap_preview_page` directly with the section fragment.
pub(super) fn wrap_card_preview_page(
    style: &str,
    card_html: &str,
    style_css: &str,
    anim_css: &str,
    extra_css: &str,
) -> String {
    let inner = format!("<div class=\"space-grid space-grid--{style}\">{card_html}</div>");
    wrap_preview_page(&inner, style_css, anim_css, extra_css)
}

/// Read a theme's source `style.css`, with its local imports inlined as the
/// build publishes it, + `card-animations.css` for inlining into a preview
/// page. Missing files yield empty strings (an unbuilt/partial theme still
/// previews, just without those rules). Relative URLs are rebased with
/// [`rebase_theme_css`].
pub(super) fn read_theme_preview_css(themes_dir: &Path, theme: &str) -> (String, String) {
    let style = crate::render::theme_css::read_theme_style(themes_dir, theme)
        .map(|css| rebase_theme_css(&css, theme))
        .unwrap_or_default();
    let animations =
        std::fs::read_to_string(themes_dir.join(theme).join("static/card-animations.css"))
            .map(|css| rebase_theme_css(&css, theme))
            .unwrap_or_default();
    (style, animations)
}

/// Point the relative URLs of CSS written for `theme`'s `static/` directory at
/// the path the build publishes that directory under. Inlined into a preview,
/// they would otherwise resolve against the preview's own URL.
pub(super) fn rebase_theme_css(css: &str, theme: &str) -> String {
    let mut directory = String::from("/static/themes/");
    // Percent-encoded, so no theme name can end the CSS token it is written into.
    for byte in theme.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            directory.push(char::from(byte));
        } else {
            directory.push_str(&format!("%{byte:02X}"));
        }
    }
    directory.push('/');
    sakka_css::urls::rebase(css, &directory)
}

/// Render one sample card in `style` for the CMS picker's live preview tile: the
/// real `card.html` partial with a synthetic sample space, wrapped in a minimal
/// self-contained page that links the theme's CSS (and inlines the goo filter
/// the `custom` style needs). Each picker tile is an iframe of this, so a tile
/// is exactly the card a visitor would see. `theme` must already be a validated
/// slug (the caller's boundary); `style` is validated here against the catalog.
pub fn render_card_style_preview(themes_dir: &Path, theme: &str, style: &str) -> Result<String> {
    let card = build_card_catalog(themes_dir, theme)
        .remove(style)
        .ok_or_else(|| anyhow::anyhow!("unknown card style '{style}' for theme '{theme}'"))?;
    let engine = TemplateEngine::load_cached(themes_dir, theme)?;

    let mut ctx = Context::new();
    ctx.insert("site", &serde_json::json!({ "base_url": "" }));
    ctx.insert("card", &card);
    ctx.insert("sb", &card_preview_sample_sb());
    let card_html = engine.render(theme, "partials/cards/card.html", &ctx)?;

    let (style_css, anim_css) = read_theme_preview_css(themes_dir, theme);
    Ok(wrap_card_preview_page(
        style, &card_html, &style_css, &anim_css, "",
    ))
}

/// Render the editor's live preview from an **in-progress** card: the same
/// self-contained preview page as [`render_card_style_preview`], but driven by a
/// caller-supplied [`CardSpec`] + raw CSS rather than the theme's saved catalog.
///
/// The editor POSTs the current `{spec, css}` on every (debounced) change, so the
/// preview reflects unsaved edits — including a brand-new card that isn't on disk
/// yet. The spec's `style` is forced to `key` so the card root carries
/// `space-card--<key>` and the inlined CSS targets it; `card_css` is appended
/// after the theme's saved CSS so the in-progress rules win. The theme's source
/// `style.css`/`card-animations.css` are still inlined underneath so the card
/// inherits the theme's base look while the editor overrides the per-style block.
///
/// `theme` and `key` must already be validated slugs (the caller's boundary);
/// `CardSpec` deserialization enforces the source/region/effect allowlists.
pub fn render_card_preview_adhoc(
    themes_dir: &Path,
    theme: &str,
    key: &str,
    spec: &CardSpec,
    card_css: &str,
) -> Result<String> {
    let engine = TemplateEngine::load_cached(themes_dir, theme)?;

    // Force the style hook to the live key so the rendered card root is
    // `space-card--<key>` and the in-progress CSS (which targets that selector)
    // applies — independent of whatever `style` the editor happened to send.
    let mut card = spec.clone();
    card.style = key.to_string();

    let mut ctx = Context::new();
    ctx.insert("site", &serde_json::json!({ "base_url": "" }));
    ctx.insert("card", &card);
    ctx.insert("sb", &card_preview_sample_sb());
    let card_html = engine.render(theme, "partials/cards/card.html", &ctx)?;

    let (style_css, anim_css) = read_theme_preview_css(themes_dir, theme);
    // Append the in-progress card CSS after the theme's saved CSS so it overrides
    // any saved `.space-card--<key>` rules for the same style. Saving writes it
    // into the theme's stylesheet, so its URLs are rebased the same way.
    let card_css = rebase_theme_css(card_css, theme);
    Ok(wrap_card_preview_page(
        key, &card_html, &style_css, &anim_css, &card_css,
    ))
}

// ── Section preview (the section analogue of the card preview above) ─────────

/// 2–3 self-contained sample posts for the section preview: no media fixture
/// required — the cover is an inline gradient, so every theme renders comparably.
pub(super) fn section_preview_sample() -> serde_json::Value {
    serde_json::json!([
        {
            "url": "/b/blog/hello-world/",
            "cover": SAMPLE_CARD_COVER,
            "title": "Hello World",
            "summary": "A short summary of the first sample post.",
            "tags": ["rust", "web"],
            "date": "2026-06-15",
            "read_time": 3,
            "space_name": "Sample Blog",
        },
        {
            "url": "/b/blog/second-post/",
            "cover": SAMPLE_CARD_COVER,
            "title": "Second Post",
            "summary": "Another short summary for the section layout.",
            "tags": ["design"],
            "date": "2026-06-10",
            "read_time": 5,
            "space_name": "Sample Blog",
        },
        {
            "url": "/b/blog/third-post/",
            "cover": SAMPLE_CARD_COVER,
            "title": "Third Post",
            "summary": "A third sample entry so the grid has something to wrap.",
            "tags": ["css"],
            "date": "2026-06-01",
            "read_time": 2,
            "space_name": "Sample Blog",
        },
    ])
}

/// Sample `FeaturedItem` values for hero preview rendering (style/decorator pickers
/// and unit tests). Shape mirrors `FeaturedItem` (`cover`, `title`, `kicker`,
/// `link`, `date`, `summary`).
pub(super) fn hero_preview_sample() -> serde_json::Value {
    serde_json::json!([
        {
            "cover": SAMPLE_CARD_COVER,
            "title": "Hello World",
            "kicker": "rust",
            "link": "/b/blog/hello-world/",
            "date": "2026-06-15",
            "summary": "A short summary of the first sample post.",
        },
        {
            "cover": SAMPLE_CARD_COVER,
            "title": "Second Post",
            "kicker": "design",
            "link": "/b/blog/second-post/",
            "date": "2026-06-10",
            "summary": "Another short summary for the section layout.",
        },
        {
            "cover": SAMPLE_CARD_COVER,
            "title": "Third Post",
            "kicker": "css",
            "link": "/b/blog/third-post/",
            "date": "2026-06-01",
            "summary": "A third sample entry so the grid has something to wrap.",
        },
    ])
}

/// Render one sample section in `style` for the CMS picker's live preview tile:
/// the real `section.html` partial with synthetic sample posts, wrapped in a
/// minimal self-contained page. Each picker tile is an iframe of this, so a tile
/// shows exactly what a visitor would see. `theme` and `style` must already be
/// validated slugs (the caller's boundary); `style` is validated here against the
/// catalog.
pub fn render_section_style_preview(themes_dir: &Path, theme: &str, style: &str) -> Result<String> {
    let section_spec = build_section_catalog(themes_dir, theme)
        .remove(style)
        .ok_or_else(|| anyhow::anyhow!("unknown section style '{style}' for theme '{theme}'"))?;
    let engine = TemplateEngine::load_cached(themes_dir, theme)?;

    let slots = serde_json::to_value(&section_spec.slots)?;
    let mut ctx = Context::new();
    ctx.insert("site", &serde_json::json!({ "base_url": "" }));
    ctx.insert(
        "section",
        &serde_json::json!({
            "style": section_spec.style,
            "slots": slots,
            "posts": section_preview_sample(),
        }),
    );
    let section_html = engine.render(theme, "partials/section.html", &ctx)?;

    let (style_css, anim_css) = read_theme_preview_css(themes_dir, theme);
    Ok(wrap_preview_page(&section_html, &style_css, &anim_css, ""))
}

/// Render the editor's live preview from an **in-progress** section: the same
/// self-contained preview page as [`render_section_style_preview`], but driven by
/// a caller-supplied [`SectionSpec`] + raw CSS rather than the theme's saved
/// catalog.
///
/// The spec's `style` is forced to `key` so the section container carries
/// `section--<key>` and the inlined CSS targets it; `section_css` is appended
/// after the theme's saved CSS so in-progress rules win. `theme` and `key` must
/// already be validated slugs (the caller's boundary); `SectionSpec`
/// deserialization enforces the source/region/effect allowlists.
pub fn render_section_preview_adhoc(
    themes_dir: &Path,
    theme: &str,
    key: &str,
    spec: &SectionSpec,
    section_css: &str,
) -> Result<String> {
    let engine = TemplateEngine::load_cached(themes_dir, theme)?;

    // Force the style hook to the live key so the container is `section--<key>`
    // and the in-progress CSS (which targets that selector) applies.
    let mut section = spec.clone();
    section.style = key.to_string();

    let slots = serde_json::to_value(&section.slots)?;
    let mut ctx = Context::new();
    ctx.insert("site", &serde_json::json!({ "base_url": "" }));
    ctx.insert(
        "section",
        &serde_json::json!({
            "style": section.style,
            "slots": slots,
            "posts": section_preview_sample(),
        }),
    );
    let section_html = engine.render(theme, "partials/section.html", &ctx)?;

    let (style_css, anim_css) = read_theme_preview_css(themes_dir, theme);
    // Append the in-progress section CSS after the theme's saved CSS so it
    // overrides any saved `.section--<key>` rules for the same style. Saving
    // writes it into the theme's stylesheet, so its URLs are rebased the same way.
    let section_css = rebase_theme_css(section_css, theme);
    Ok(wrap_preview_page(
        &section_html,
        &style_css,
        &anim_css,
        &section_css,
    ))
}

/// Normalize a stored media reference into a template-ready `src`. A stored
/// value is either a bare local filename (needs the site's `/media/` mount
/// prepended) or already resolvable as-is: an absolute URL from an S3/CDN
/// media backend (`{backend_base_url}/{filename}`, e.g.
/// `https://cdn.example.com/x.png`) or a root-relative path. Mirrors the JS
/// `mediaUrl` passthrough in `static/backgrounds.js` and `mediaDisplayUrl` in
/// `web/src/composables/useMediaUrls.ts`. Tolerates a legacy
/// `media/`-prefixed stored value (stripped before the check, so it is never
/// re-prefixed into a 404ing `/media/media/…`). Empty input stays empty, so
/// an absent image doesn't turn into a bogus `/media/` src.
pub(super) fn normalize_media_src(value: &str) -> String {
    let stripped = value.strip_prefix("media/").unwrap_or(value);
    if stripped.is_empty()
        || stripped.starts_with("http://")
        || stripped.starts_with("https://")
        || stripped.starts_with('/')
    {
        stripped.to_string()
    } else {
        format!("/media/{stripped}")
    }
}

/// Rewrite a hero section's `hero_image` prop in place through
/// [`normalize_media_src`], so every prop-assembly path (home sections, space
/// sections, the hero-fragment preview) feeds `partials/hero.html` an
/// already-resolved mascot `src` and the template just renders it verbatim —
/// the same contract `item.cover` already has. A no-op when `hero_image` is
/// absent or not a string.
pub(super) fn normalize_hero_image_prop(props: &mut HashMap<String, serde_json::Value>) {
    if let Some(img) = props.get("hero_image").and_then(|v| v.as_str()) {
        let normalized = normalize_media_src(img);
        props.insert(
            "hero_image".to_string(),
            serde_json::Value::String(normalized),
        );
    }
}

/// Render the real `partials/hero.html` with a section's props + sample items,
/// returning the BARE hero fragment (no page wrapper) — the editor splices it
/// into its own preview doc. Generalizes the gallery preview to the full section
/// config (decorator / mascot / sidebar_bg / top_bar). `theme` must be a
/// validated slug; an unknown/empty `hero_style` falls back to any catalog hero.
pub fn render_hero_fragment(
    themes_dir: &Path,
    theme: &str,
    props: &serde_json::Value,
) -> Result<String> {
    let requested = props
        .get("hero_style")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let (style, mode, slots) = resolve_hero(requested, &build_hero_catalog(themes_dir, theme))
        .ok_or_else(|| anyhow::anyhow!("no hero styles for theme '{theme}'"))?;
    let engine = TemplateEngine::load_cached(themes_dir, theme)?;
    let mut props = props.clone();
    if let Some(obj) = props.as_object_mut()
        && let Some(img) = obj.get("hero_image").and_then(|v| v.as_str())
    {
        let normalized = normalize_media_src(img);
        obj.insert(
            "hero_image".to_string(),
            serde_json::Value::String(normalized),
        );
    }
    let mut ctx = Context::new();
    ctx.insert("site", &serde_json::json!({ "base_url": "" }));
    ctx.insert(
        "space",
        &serde_json::json!({ "name": "Sample Space", "base_path": "", "description": "" }),
    );
    ctx.insert("categories", &Vec::<serde_json::Value>::new());
    ctx.insert(
        "section",
        &serde_json::json!({
            "section_type": "hero", "style": style, "mode": mode,
            "slots": serde_json::to_value(&slots)?, "items": hero_preview_sample(),
            "props": props,
        }),
    );
    engine.render(theme, "partials/hero.html", &ctx)
}

/// Render one hero style against sample posts, self-contained, for picker tiles.
pub fn render_hero_style_preview(themes_dir: &Path, theme: &str, style: &str) -> Result<String> {
    // Guard: the gallery preview is for a KNOWN style; keep the strict error.
    if !build_hero_catalog(themes_dir, theme).contains_key(style) {
        anyhow::bail!("unknown hero style '{style}' for theme '{theme}'");
    }
    let props = serde_json::json!({ "hero_style": style, "decorator": "", "top_bar": false });
    let html = render_hero_fragment(themes_dir, theme, &props)?;
    let (style_css, anim_css) = read_theme_preview_css(themes_dir, theme);
    Ok(wrap_preview_page(&html, &style_css, &anim_css, ""))
}

/// Render the `rune` (or any) decorator wrapping a neutral focus hero, for the
/// decorator picker tiles.
pub fn render_hero_decorator_preview(themes_dir: &Path, theme: &str, key: &str) -> Result<String> {
    if !build_hero_decorator_catalog(themes_dir, theme).contains_key(key) {
        anyhow::bail!("unknown hero decorator '{key}' for theme '{theme}'");
    }
    let heroes = build_hero_catalog(themes_dir, theme);
    let (hstyle, spec) = heroes
        .iter()
        .find(|(_, s)| s.mode == crate::render::manifest::HeroMode::Focus)
        .or_else(|| heroes.iter().next())
        .map(|(k, s)| (k.clone(), s.clone()))
        .ok_or_else(|| anyhow::anyhow!("no hero style to preview decorator against"))?;
    let engine = TemplateEngine::load_cached(themes_dir, theme)?;
    let slots = serde_json::to_value(&spec.slots)?;
    let mode = spec.mode.as_str().to_string();
    let mut ctx = Context::new();
    ctx.insert("site", &serde_json::json!({ "base_url": "" }));
    ctx.insert(
        "space",
        &serde_json::json!({ "name": "Sample Space", "base_path": "", "description": "" }),
    );
    ctx.insert("categories", &Vec::<serde_json::Value>::new());
    ctx.insert(
        "section",
        &serde_json::json!({
            "section_type": "hero", "style": hstyle, "mode": mode,
            "slots": slots, "items": hero_preview_sample(),
            "props": { "decorator": key, "top_bar": true },
        }),
    );
    let html = engine.render(theme, "partials/hero.html", &ctx)?;
    let (style_css, anim_css) = read_theme_preview_css(themes_dir, theme);
    Ok(wrap_preview_page(&html, &style_css, &anim_css, ""))
}

/// Render the home page's spaces section for the theme editor's live preview: the
/// real `home_spaces.html` partial against a fixed set of sample spaces and the
/// theme's catalog, so the preview's space cards are byte-identical to what the
/// production home emits — there is no hand-written fixture left to drift. Returns
/// just the `<section class="home-spaces">` fragment, spliced into the preview page
/// by the CMS. The sample spaces carry no cover (`kind: "none"`), so each renders
/// the theme-skinned nameplate — what a freshly created space shows. `theme` must
/// already be a validated slug (the caller's boundary).
pub fn render_home_spaces_preview(themes_dir: &Path, theme: &str) -> Result<String> {
    let catalog = build_card_catalog(themes_dir, theme);
    let default_style = theme_default_card_style(themes_dir, theme);
    let engine = TemplateEngine::load_cached(themes_dir, theme)?;

    let sample = |name: &str, tagline: &str, space_type: &str, slug: &str, count: u64| {
        serde_json::json!({
            "name": name,
            "slug": slug,
            "description": tagline,
            "base_path": format!("/{slug}"),
            "space_type": space_type,
            "theme": "",
            "card_visual": { "kind": "none" },
            "card_label": "",
            "accent_color": "",
            "post_count": count,
            "latest_post": { "title": "A recent post", "date": "Mar 15, 2026" },
        })
    };
    let spaces = vec![
        sample(
            "Blog",
            "Thoughts on technology and design",
            "blog",
            "blog",
            12,
        ),
        sample(
            "Knowledge Base",
            "Documentation and guides",
            "wiki",
            "wiki",
            24,
        ),
        sample(
            "Field Notes",
            "Short-form notes and links",
            "notes",
            "notes",
            8,
        ),
    ];

    let mut ctx = Context::new();
    ctx.insert("site", &serde_json::json!({ "base_url": "" }));
    ctx.insert("card_style_default", &default_style);
    ctx.insert("catalog", &catalog);
    // No per-theme [card] overrides in the sample (sb.theme is empty), so every
    // card resolves through the container's chosen catalog style.
    ctx.insert("card_specs", &serde_json::json!({}));
    ctx.insert(
        "section",
        &serde_json::json!({
            "card_style": "",
            "spaces": spaces,
        }),
    );

    engine.render(theme, "partials/home_spaces.html", &ctx)
}

#[cfg(test)]
mod tests;
