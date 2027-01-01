//! Theme card, section and hero catalogs and their inherited styles.
use super::*;

/// Build the `card_specs` map for the home render context: theme name →
/// [`CardSpec`] for every installed theme that declares a `[card]` block.
///
/// The generic card partial reads `card_specs[sb.theme]` to render a space's
/// identity card with no theme-name hardcoding; a theme that declares no `[card]`
/// is simply absent from the map, so its spaces fall through to the cover/generic
/// cards. Manifests are read from `themes_dir` (the same source as token-layer
/// resolution); a missing or malformed manifest is skipped (a card is an
/// enhancement, never a hard dependency of the home page rendering).
pub(super) fn build_card_specs(
    themes_dir: &Path,
    graph: &ContentGraph,
) -> BTreeMap<String, CardSpec> {
    let mut specs = BTreeMap::new();
    for theme in graph.unique_themes() {
        if let Ok(Some(manifest)) = ThemeManifest::load(&themes_dir.join(theme))
            && let Some(card) = manifest.card
        {
            specs.insert(theme.to_string(), card);
        }
    }
    specs
}

/// Build the named CardSpec catalog for the home render context: loads the
/// default home theme's `[cards.*]` TOML blocks and returns the map. The home
/// template's uniform-style grid picks a spec from this map by the section's
/// `card_style` key.
///
/// Error-tolerant in the same spirit as [`build_card_specs`]: a missing or
/// malformed manifest returns an empty map rather than aborting the render.
/// Load a theme's manifest plus every manifest it inherits, ordered root-first so
/// a child theme's declarations override its parent's on merge. Cycle-guarded.
///
/// This is how an inheriting theme — which declares no `[cards.*]`/`[sections.*]`
/// of its own — picks up the built-ins from its base, the same base+delta
/// inheritance the DTCG token layers use. Without it a child-theme space resolves
/// an empty catalog and renders its sections/cards blank.
pub(super) fn load_manifest_chain(themes_dir: &Path, theme: &str) -> Vec<ThemeManifest> {
    let mut chain = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut current = Some(theme.to_string());
    while let Some(name) = current {
        // The style lists pass the name from their address on to here.
        if !crate::identifier::is_file_name(&name) {
            break;
        }
        if !seen.insert(name.clone()) {
            break; // inheritance cycle — stop walking
        }
        let Some(manifest) = ThemeManifest::load(&themes_dir.join(&name)).ok().flatten() else {
            break;
        };
        current = manifest.inherits.clone();
        chain.push(manifest);
    }
    chain.reverse(); // root-first, so a child theme overrides its parent on merge
    chain
}

pub(super) fn build_card_catalog(themes_dir: &Path, theme: &str) -> BTreeMap<String, CardSpec> {
    let mut catalog = BTreeMap::new();
    for manifest in load_manifest_chain(themes_dir, theme) {
        catalog.extend(manifest.cards);
    }
    catalog
}

/// The theme's default card style — the cascade root a container falls back to
/// when it sets no `card_style`. Read from `[components.cards].image_style` and
/// validated against the catalog: a catalog key is used as-is; a legacy chrome
/// value (none/banner/tint/cutout) or anything not in the catalog falls back to
/// `dominant`. So the theme declares its default, but the catalog stays the
/// single source of truth for what actually renders.
pub(super) fn theme_default_card_style(themes_dir: &Path, theme: &str) -> String {
    let Some(manifest) = ThemeManifest::load(&themes_dir.join(theme)).ok().flatten() else {
        return "dominant".to_string();
    };
    match manifest
        .components
        .get("cards")
        .and_then(|c| c.get("image_style"))
    {
        Some(key) if manifest.cards.contains_key(key) => key.clone(),
        _ => "dominant".to_string(),
    }
}

/// The named card styles a theme's catalog offers, for the CMS picker: every
/// `[cards.*]` key plus whether it renders a visual body (a `visual` slot) or is
/// text-only. The catalog is the single source of truth — the picker lists
/// exactly these, so a theme that ships a new style is offered automatically and
/// the render routes to it without a hardcoded mapping.
pub fn theme_card_styles(themes_dir: &Path, theme: &str) -> Vec<(String, bool)> {
    build_card_catalog(themes_dir, theme)
        .into_iter()
        .map(|(key, spec)| {
            let has_body = spec
                .slots
                .iter()
                .any(|slot| slot.source == CardSource::Visual);
            (key, has_body)
        })
        .collect()
}

/// One card style's `CardSpec` from the theme's `[cards.*]` catalog, or None.
pub fn theme_card_spec(themes_dir: &Path, theme: &str, key: &str) -> Option<CardSpec> {
    build_card_catalog(themes_dir, theme).remove(key)
}

/// The CSS block an authored/built-in card style owns in `static/style.css`,
/// or an empty string if the style has no marker block (e.g. an inline-only style).
/// Blocks in the files `style.css` imports are found too (see [`read_style_block`]).
pub fn read_card_css(themes_dir: &Path, theme: &str, key: &str) -> String {
    read_style_block(themes_dir, theme, "sakka-card", key)
}

// ── Post-section style catalog (Increment 3) — the section analogue of the card
//    catalog above. A `posts` section picks a style by `section_style`; the
//    generic `section.html` renders the container + per-post items from the spec.

/// The theme's `[sections.*]` catalog, resolved across the inheritance chain so a
/// child theme inherits its base's built-ins (see [`load_manifest_chain`]).
pub(super) fn build_section_catalog(
    themes_dir: &Path,
    theme: &str,
) -> BTreeMap<String, SectionSpec> {
    let mut catalog = BTreeMap::new();
    for manifest in load_manifest_chain(themes_dir, theme) {
        catalog.extend(manifest.sections);
    }
    catalog
}

/// One section style's `SectionSpec` from the `[sections.*]` catalog, or None.
pub fn theme_section_spec(themes_dir: &Path, theme: &str, key: &str) -> Option<SectionSpec> {
    build_section_catalog(themes_dir, theme).remove(key)
}

/// The named section styles a theme's catalog offers, for the CMS picker (every
/// `[sections.*]` key, sorted). The catalog is the single source of truth.
pub fn theme_section_styles(themes_dir: &Path, theme: &str) -> Vec<String> {
    build_section_catalog(themes_dir, theme)
        .into_keys()
        .collect()
}

/// The CSS block a section style owns in `static/style.css` (the
/// `/* >>> sakka-section:<key> */` block), or an empty string if none.
pub fn read_section_css(themes_dir: &Path, theme: &str, key: &str) -> String {
    read_style_block(themes_dir, theme, "sakka-section", key)
}

// ── Hero catalog (Inc 1) — the two-layer analogue of the section catalog. A
//    `hero` section picks an inner style (`[heroes.*]`) + an outer decorator
//    (`[hero_decorators.*]`); `partials/hero.html` renders them.

pub(super) fn build_hero_catalog(themes_dir: &Path, theme: &str) -> BTreeMap<String, HeroSpec> {
    let mut catalog = BTreeMap::new();
    for manifest in load_manifest_chain(themes_dir, theme) {
        catalog.extend(manifest.heroes);
    }
    catalog
}

pub(super) fn build_hero_decorator_catalog(
    themes_dir: &Path,
    theme: &str,
) -> BTreeMap<String, HeroDecoratorSpec> {
    let mut catalog = BTreeMap::new();
    for manifest in load_manifest_chain(themes_dir, theme) {
        catalog.extend(manifest.hero_decorators);
    }
    catalog
}

/// One hero style's `HeroSpec`, or None.
pub fn theme_hero_spec(themes_dir: &Path, theme: &str, key: &str) -> Option<HeroSpec> {
    build_hero_catalog(themes_dir, theme).remove(key)
}

/// Hero styles for the picker: `(key, mode)` where mode is `"carousel"`/`"focus"`.
pub fn theme_hero_styles(themes_dir: &Path, theme: &str) -> Vec<(String, String)> {
    build_hero_catalog(themes_dir, theme)
        .into_iter()
        .map(|(k, s)| (k, s.mode.as_str().to_string()))
        .collect()
}

/// Hero decorators for the picker: `(key, accepts_image)`.
pub fn theme_hero_decorators(themes_dir: &Path, theme: &str) -> Vec<(String, bool)> {
    build_hero_decorator_catalog(themes_dir, theme)
        .into_iter()
        .map(|(k, d)| (k, d.accepts_image))
        .collect()
}

/// The CSS block a hero style owns (`/* >>> sakka-hero:<key> */`), or "".
pub fn read_hero_css(themes_dir: &Path, theme: &str, key: &str) -> String {
    read_style_block(themes_dir, theme, "sakka-hero", key)
}

/// The CSS block a hero decorator owns (`/* >>> sakka-hero-deco:<key> */`), or "".
pub fn read_hero_deco_css(themes_dir: &Path, theme: &str, key: &str) -> String {
    read_style_block(themes_dir, theme, "sakka-hero-deco", key)
}

/// The body of the `/* >>> <kind>:<key> */` block that applies to `theme`, or
/// "". A block in the files the theme editor writes wins, because that is the
/// one a save replaces; otherwise the block is looked up in the bundled text of
/// the stylesheet the theme publishes, so an inherited block reads the same
/// whether or not the theme has been edited.
fn read_style_block(themes_dir: &Path, theme: &str, kind: &str, key: &str) -> String {
    use crate::render::theme_css;
    let open = format!("/* >>> {kind}:{key} */");
    let close = format!("/* <<< {kind}:{key} */");
    let extract = |css: &str| crate::render::card_blocks::extract_block(css, &open, &close);
    theme_css::own_style_files(themes_dir, theme)
        .unwrap_or_default()
        .iter()
        .find_map(|(_, css)| extract(css))
        .or_else(|| {
            theme_css::read_published_style(themes_dir, theme).and_then(|bundled| extract(&bundled))
        })
        .unwrap_or_default()
}
