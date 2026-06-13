use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use anyhow::{anyhow, Result};
use tera::{Context, Tera};

pub struct TemplateEngine {
    engines: HashMap<String, Tera>,
}

impl TemplateEngine {
    pub fn load(themes_dir: &Path, theme_names: &[&str]) -> Result<Self> {
        let mut engines = HashMap::new();

        for name in theme_names {
            let theme_path = themes_dir.join(name);
            if !theme_path.exists() {
                return Err(anyhow!("Theme directory not found: {}", theme_path.display()));
            }

            // Build Tera manually so template names always use forward slashes.
            // Tera::new() uses OS path separators which breaks {% include %}
            // on Windows (registers "partials\x.html" but include uses "partials/x.html").
            // Collect all templates first, then batch-add them.
            // add_raw_template() validates inheritance immediately and fails if
            // a child is added before its parent. add_raw_templates() defers
            // chain resolution until all templates are loaded.
            //
            // Template merging order: base first, then child — so child entries
            // override base entries by rel-name key. BTreeMap is used so iteration
            // order is deterministic (easier to reason about and test).
            let mut template_map: BTreeMap<String, String> = BTreeMap::new();

            // If this theme inherits a base, load the base templates first.
            if let Some(base_name) = theme_inherits(&theme_path) {
                let base_path = themes_dir.join(&base_name);
                if !base_path.exists() {
                    return Err(anyhow!(
                        "Theme '{}' inherits '{}' but base directory not found: {}",
                        name,
                        base_name,
                        base_path.display()
                    ));
                }
                for path in collect_html_files(&base_path) {
                    let rel = path
                        .strip_prefix(&base_path)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace('\\', "/");
                    let content = std::fs::read_to_string(&path)
                        .map_err(|e| anyhow!("Failed to read {}: {}", path.display(), e))?;
                    template_map.insert(rel, content);
                }
            }

            // Walk the theme's own templates, overriding any base entries.
            for path in collect_html_files(&theme_path) {
                let rel = path
                    .strip_prefix(&theme_path)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let content = std::fs::read_to_string(&path)
                    .map_err(|e| anyhow!("Failed to read {}: {}", path.display(), e))?;
                template_map.insert(rel, content);
            }

            let mut tera = Tera::default();
            let refs: Vec<(&str, &str)> =
                template_map.iter().map(|(n, c)| (n.as_str(), c.as_str())).collect();
            tera.add_raw_templates(refs)
                .map_err(|e| anyhow!("Failed to load templates in theme '{}': {}", name, e))?;

            engines.insert(name.to_string(), tera);
        }

        Ok(TemplateEngine { engines })
    }

    pub fn render(&self, theme: &str, template: &str, context: &Context) -> Result<String> {
        let engine = self
            .engines
            .get(theme)
            .ok_or_else(|| anyhow!("Theme not found: {}", theme))?;
        Ok(engine.render(template, context)?)
    }

    pub fn has_template(&self, theme: &str, template: &str) -> bool {
        self.engines
            .get(theme)
            .map(|t| t.get_template_names().any(|n| n == template))
            .unwrap_or(false)
    }
}

/// Read a theme's parent from `<theme_dir>/theme.toml`'s `inherits` key, if any.
///
/// Returns `None` when the file is absent, unreadable, unparseable, or has no
/// `inherits` key — i.e. a missing key is intentionally indistinguishable from
/// a missing file so callers don't need to distinguish the cases.
///
/// Deliberately lenient: a malformed manifest degrades to "no parent" rather
/// than aborting template loading. The strict, validating loader that *does*
/// surface manifest errors is [`super::manifest::ThemeManifest::load`].
pub fn theme_inherits(theme_dir: &Path) -> Option<String> {
    super::manifest::ThemeManifest::load(theme_dir)
        .ok()
        .flatten()
        .and_then(|m| m.inherits)
}

/// Recursively collect all `.html` files under a directory.
fn collect_html_files(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut result = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                result.extend(collect_html_files(&path));
            } else if path.extension().and_then(|e| e.to_str()) == Some("html") {
                result.push(path);
            }
        }
    }
    result
}

#[cfg(test)]
mod render_tests {
    use super::*;
    use tera::Context;

    /// Build the `card_specs` map from the REAL scaffold manifests — the same
    /// data the home render context threads in production (see
    /// `pages::build_card_specs`). Keyed by theme name.
    fn scaffold_card_specs(
        themes_dir: &std::path::Path,
    ) -> std::collections::BTreeMap<String, crate::render::manifest::CardSpec> {
        use crate::render::manifest::ThemeManifest;
        let mut specs = std::collections::BTreeMap::new();
        for theme in ["terminal", "editorial", "codex"] {
            let m = ThemeManifest::load(&themes_dir.join(theme))
                .unwrap()
                .unwrap();
            specs.insert(theme.to_string(), m.card.expect("identity theme ships a [card]"));
        }
        specs
    }

    /// Renders `partials/home_spaces.html` through the real Tera engine on the
    /// real scaffold and asserts the card-as-data dispatch: each identity theme
    /// renders the ONE generic card (`partials/cards/card.html`) with its
    /// declared style + slots, the plain (no-theme) space falls through to the
    /// cover/generic card, and none of the retired bespoke-partial markup
    /// survives.
    #[test]
    fn home_spaces_dispatches_theme_cards() {
        let manifest_dir = env!("CARGO_MANIFEST_DIR");
        let themes_dir = std::path::Path::new(manifest_dir)
            .join("../../scaffold/themes");
        let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"])
            .expect("failed to load vanilla-base theme");

        let ctx_value = serde_json::json!({
            "site": { "base_url": "" },
            "card_specs": scaffold_card_specs(&themes_dir),
            "section": { "spaces": [
                {
                    "name": "Kernel Notes",
                    "slug": "kernel",
                    "base_path": "/b/kernel",
                    "description": "systems log",
                    "post_count": 3,
                    "space_type": "blog",
                    "theme": "terminal",
                    "cover": "",
                    "cover_display": "dominant",
                    "latest_post": null
                },
                {
                    "name": "Field Dispatch",
                    "slug": "dispatch",
                    "base_path": "/b/dispatch",
                    "description": "essays",
                    "post_count": 5,
                    "space_type": "blog",
                    "theme": "editorial",
                    "cover": "",
                    "cover_display": "dominant",
                    "latest_post": { "title": "On small counties", "date": "2026-04-24" }
                },
                {
                    "name": "Codex of Azeroth",
                    "slug": "codex",
                    "base_path": "/w/codex",
                    "description": "lore",
                    "post_count": 9,
                    "space_type": "wiki",
                    "theme": "codex",
                    "cover": "",
                    "cover_display": "dominant",
                    "latest_post": null
                },
                {
                    "name": "Plain Blog",
                    "slug": "plain",
                    "base_path": "/b/plain",
                    "description": "nothing special",
                    "post_count": 1,
                    "space_type": "blog",
                    "theme": "",
                    "cover": "",
                    "cover_display": "dominant",
                    "latest_post": null
                }
            ]}
        });
        let ctx = Context::from_serialize(&ctx_value)
            .expect("failed to build tera context");

        let out = engine
            .render("vanilla-base", "partials/home_spaces.html", &ctx)
            .expect("render failed");

        // Each identity card class appears exactly once (driven by card_specs).
        assert_eq!(
            out.matches("space-card--terminal").count(),
            1,
            "expected exactly one terminal card; got:\n{out}"
        );
        assert_eq!(
            out.matches("space-card--editorial").count(),
            1,
            "expected exactly one editorial card; got:\n{out}"
        );
        assert_eq!(
            out.matches("space-card--codex").count(),
            1,
            "expected exactly one codex card; got:\n{out}"
        );

        // Exactly three spaces carry data-archetype (plain falls back to generic).
        assert_eq!(
            out.matches("data-archetype=\"").count(),
            3,
            "expected 3 data-archetype attributes (plain gets none); got:\n{out}"
        );

        // The generic partial drives every identity card: slots surface as
        // `data-source` spans, and the declared content fields render.
        assert!(
            out.contains(r#"data-source="name""#),
            "card.html should emit a name slot; got:\n{out}"
        );
        assert!(
            out.contains(r#"data-source="base_path""#),
            "terminal declares a base_path (chrome) slot; got:\n{out}"
        );
        assert!(
            out.contains(r#"data-source="post_count""#),
            "identity cards declare a post_count slot; got:\n{out}"
        );
        // Codex declares corners + divider — the generic partial emits them.
        assert!(
            out.contains("card-corner--tl") && out.contains("card-divider"),
            "codex card should emit corner + divider decoration; got:\n{out}"
        );

        // None of the retired bespoke-partial markup survives anywhere.
        for stale in [
            "term-chrome", "term-dot", "term-path", "term-body", "term-cmd",
            "term-title", "term-hash", "term-desc", "term-gt", "term-footer", "term-count",
            "ed-kicker", "ed-rule", "ed-title", "ed-desc", "ed-footer", "ed-count", "ed-latest",
            "codex-crest", "codex-inner", "codex-title", "codex-desc",
            "codex-divider", "codex-orn", "codex-meta",
        ] {
            assert!(
                !out.contains(stale),
                "retired bespoke markup `{stale}` leaked into the generic card output:\n{out}"
            );
        }

        // The plain space rendered via the generic (cover/fallback) branch.
        assert!(
            out.contains("Plain Blog"),
            "plain space name missing from output"
        );
        // The fallback `<a>` carries exactly `space-card sakka-card` (no
        // `space-card--<style>` modifier — that's the themed-card signature from
        // card.html), so the trailing quote pins this to the generic branch.
        assert!(
            out.contains(r#"class="space-card sakka-card""#),
            "generic space-card class missing (plain blog should use the fallback branch)"
        );

        // Sanity: all four space names appear in the output.
        assert!(out.contains("Kernel Notes"), "Kernel Notes missing");
        assert!(out.contains("Field Dispatch"), "Field Dispatch missing");
        assert!(out.contains("Codex of Azeroth"), "Codex of Azeroth missing");
    }

    /// The custom composable card: `cover_display="custom"` wins over the theme
    /// identity card and composes three independent axes (Background / Title /
    /// Description) from the `cc` blob — a video background + goo title on one,
    /// an image background + plain title + shown description on the other.
    #[test]
    fn home_spaces_custom_card_composes_axes() {
        let manifest_dir = env!("CARGO_MANIFEST_DIR");
        let themes_dir = std::path::Path::new(manifest_dir)
            .join("../../scaffold/themes");
        let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"])
            .expect("failed to load vanilla-base theme");

        let ctx_value = serde_json::json!({
            "site": { "base_url": "" },
            "card_specs": scaffold_card_specs(&themes_dir),
            "section": { "spaces": [
                {
                    "name": "The Reel",
                    "slug": "reel",
                    "base_path": "/b/reel",
                    "description": "should stay hidden",
                    "post_count": 4,
                    "space_type": "blog",
                    "theme": "terminal",
                    "cover": "poster.jpg",
                    "cover_video": "loop.webm",
                    "cover_display": "custom",
                    "cc": { "background": "video", "title": "goo", "description": "hidden", "frame": "none" },
                    "latest_post": { "title": "A field guide to things that move", "date": "2026-06-12" }
                },
                {
                    "name": "Field Notes",
                    "slug": "field",
                    "base_path": "/b/field",
                    "description": "A field journal",
                    "post_count": 2,
                    "space_type": "blog",
                    "theme": "",
                    "cover": "grass.jpg",
                    "cover_video": "",
                    "cover_display": "custom",
                    "cc": { "background": "image", "title": "plain", "description": "below", "frame": "none" },
                    "latest_post": { "title": "Why the best playlists still tell a story", "date": "2026-06-10" }
                }
            ]}
        });
        let ctx = Context::from_serialize(&ctx_value)
            .expect("failed to build tera context");
        let out = engine
            .render("vanilla-base", "partials/home_spaces.html", &ctx)
            .expect("render failed");

        // Both spaces render via the custom branch, overriding the theme card.
        assert_eq!(
            out.matches("space-card--custom").count(),
            2,
            "expected two custom cards; got:\n{out}"
        );
        assert!(
            !out.contains("space-card--terminal"),
            "cover_display=custom must win over the theme identity card; got:\n{out}"
        );

        // Card 1 — video background + goo title: the axis classes, a looping muted
        // video sourced from cover_video with the image cover as poster, the goo span.
        assert!(
            out.contains("cc-bg-video") && out.contains("cc-title-goo"),
            "video + goo axis classes missing; got:\n{out}"
        );
        assert!(
            out.contains(r#"src="/media/loop.webm""#) && out.contains("loop muted playsinline"),
            "video background should render a looping muted video; got:\n{out}"
        );
        assert!(
            out.contains(r#"poster="/media/poster.jpg""#),
            "the image cover should be the video poster; got:\n{out}"
        );
        assert!(
            out.contains("space-card-cc-title") && out.contains("A field guide to things that move"),
            "the entry title should sit in the goo title span; got:\n{out}"
        );

        // Card 2 — image background + plain title + shown (below) description.
        assert!(
            out.contains("cc-bg-image") && out.contains("cc-title-plain") && out.contains("cc-desc-below"),
            "image + plain + below-desc axis classes missing; got:\n{out}"
        );
        assert!(
            out.contains(r#"src="/media/grass.jpg""#),
            "image background should render the cover img; got:\n{out}"
        );
        assert!(
            out.contains("A field journal"),
            "a shown (below) description should render; got:\n{out}"
        );

        // The description=hidden card must not leak its description text.
        assert!(
            !out.contains("should stay hidden"),
            "a hidden description must not render; got:\n{out}"
        );
        assert!(out.contains("Field Notes"), "subblog reference name missing");
    }

    /// The generic card resolves each slot's source over the fixed enum and
    /// surfaces only the declared public fields — and suppresses an empty value
    /// (no description / no latest post → no empty span). Also exercises Tera's
    /// `card_specs[sb.theme]` map indexing and the per-`data-type` count noun.
    #[test]
    fn generic_card_resolves_sources_and_suppresses_empties() {
        let manifest_dir = env!("CARGO_MANIFEST_DIR");
        let themes_dir = std::path::Path::new(manifest_dir)
            .join("../../scaffold/themes");
        let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"])
            .expect("failed to load vanilla-base theme");

        let ctx_value = serde_json::json!({
            "site": { "base_url": "https://x.test" },
            "card_specs": scaffold_card_specs(&themes_dir),
            "section": { "spaces": [
                {
                    // editorial space with NO description and NO latest_post:
                    // those slots must render nothing (no empty spans).
                    "name": "Bare Essay",
                    "slug": "bare",
                    "base_path": "/b/bare",
                    "description": "",
                    "post_count": 0,
                    "space_type": "notes",
                    "theme": "editorial",
                    "cover": "",
                    "cover_display": "dominant",
                    "latest_post": null
                }
            ]}
        });
        let ctx = Context::from_serialize(&ctx_value).unwrap();
        let out = engine
            .render("vanilla-base", "partials/home_spaces.html", &ctx)
            .expect("render failed");

        // The card root + the name slot render.
        assert!(out.contains("space-card--editorial"), "editorial card missing:\n{out}");
        assert!(out.contains("Bare Essay"), "name slot missing:\n{out}");
        // href is composed from site.base_url + base_path (map indexing worked).
        // Tera autoescapes `/` to `&#x2F;` inside the .html attribute — the same
        // escaping the former bespoke partials produced; assert the escaped form.
        assert!(
            out.contains("href=\"https:&#x2F;&#x2F;x.test&#x2F;b&#x2F;bare/\""),
            "href should compose base_url + base_path (Tera-escaped):\n{out}"
        );
        // Empty description → no desc span; null latest → no latest_title span.
        assert!(
            !out.contains(r#"data-source="description""#),
            "empty description must not emit a desc span:\n{out}"
        );
        assert!(
            !out.contains(r#"data-source="latest_title""#),
            "absent latest_post must not emit a latest_title span:\n{out}"
        );
        // post_count == 0 STILL renders (the count is meaningful at zero).
        assert!(
            out.contains(r#"data-source="post_count""#),
            "post_count slot (even 0) must render:\n{out}"
        );
        assert!(out.contains(">0<"), "the zero count value must render:\n{out}");
    }
}

#[cfg(test)]
mod inheritance_tests {
    use super::*;
    use std::fs;
    use tera::Context;

    /// Build a temporary directory tree for theme inheritance tests.
    ///
    /// Layout created under `tmp_root`:
    ///   base/home.html      → "BASE-HOME"
    ///   base/shared.html    → "BASE-SHARED"
    ///   child/theme.toml    → `inherits = "base"`
    ///   child/shared.html   → "CHILD-SHARED"
    fn setup_fixture(tmp_root: &std::path::Path) {
        let base = tmp_root.join("base");
        let child = tmp_root.join("child");
        fs::create_dir_all(&base).unwrap();
        fs::create_dir_all(&child).unwrap();

        fs::write(base.join("home.html"), "BASE-HOME").unwrap();
        fs::write(base.join("shared.html"), "BASE-SHARED").unwrap();

        fs::write(child.join("theme.toml"), "inherits = \"base\"\n").unwrap();
        fs::write(child.join("shared.html"), "CHILD-SHARED").unwrap();
    }

    fn tmp_dir(suffix: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("sakka_theme_inherit_test_{suffix}_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    // ------------------------------------------------------------------
    // theme_inherits

    #[test]
    fn theme_inherits_returns_some_for_child() {
        let root = tmp_dir("inherits_child");
        setup_fixture(&root);
        let child_dir = root.join("child");
        assert_eq!(theme_inherits(&child_dir), Some("base".to_string()));
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn theme_inherits_returns_none_for_base() {
        let root = tmp_dir("inherits_base");
        setup_fixture(&root);
        let base_dir = root.join("base");
        assert_eq!(theme_inherits(&base_dir), None);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn theme_inherits_returns_none_when_no_toml() {
        let root = tmp_dir("inherits_no_toml");
        let dir = root.join("bare");
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(theme_inherits(&dir), None);
        fs::remove_dir_all(&root).ok();
    }

    // ------------------------------------------------------------------
    // load + render with inheritance

    #[test]
    fn inherited_template_falls_back_to_base() {
        let root = tmp_dir("load_inherit");
        setup_fixture(&root);

        let engine = TemplateEngine::load(&root, &["base", "child"])
            .expect("load should succeed");
        let ctx = Context::new();

        // child has no home.html — must fall back to base's copy.
        let out = engine
            .render("child", "home.html", &ctx)
            .expect("render child/home.html should succeed");
        assert_eq!(out.trim(), "BASE-HOME", "child should inherit home.html from base");

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn child_template_overrides_base() {
        let root = tmp_dir("load_override");
        setup_fixture(&root);

        let engine = TemplateEngine::load(&root, &["base", "child"])
            .expect("load should succeed");
        let ctx = Context::new();

        // child has its own shared.html — it must win over base's copy.
        let out = engine
            .render("child", "shared.html", &ctx)
            .expect("render child/shared.html should succeed");
        assert_eq!(out.trim(), "CHILD-SHARED", "child's shared.html must override base");

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn base_theme_is_unaffected_by_inheritance() {
        let root = tmp_dir("load_base_unchanged");
        setup_fixture(&root);

        let engine = TemplateEngine::load(&root, &["base", "child"])
            .expect("load should succeed");
        let ctx = Context::new();

        // base loads its own templates; child's overrides must not bleed back.
        let out = engine
            .render("base", "shared.html", &ctx)
            .expect("render base/shared.html should succeed");
        assert_eq!(out.trim(), "BASE-SHARED", "base must not be affected by child's override");

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn child_has_template_from_base() {
        let root = tmp_dir("has_template_inherit");
        setup_fixture(&root);

        let engine = TemplateEngine::load(&root, &["base", "child"])
            .expect("load should succeed");

        // home.html is registered for child (inherited from base).
        assert!(
            engine.has_template("child", "home.html"),
            "child should report home.html as available (inherited)"
        );
        // shared.html is registered for child (own file).
        assert!(
            engine.has_template("child", "shared.html"),
            "child should report shared.html as available (own)"
        );

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn missing_base_dir_returns_error() {
        let root = tmp_dir("missing_base");
        // Create only child with an inherits pointing to a non-existent base.
        let child = root.join("child");
        fs::create_dir_all(&child).unwrap();
        fs::write(child.join("theme.toml"), "inherits = \"ghost-base\"\n").unwrap();
        fs::write(child.join("page.html"), "CHILD").unwrap();

        let result = TemplateEngine::load(&root, &["child"]);
        assert!(result.is_err(), "load must fail when inherited base dir is missing");

        fs::remove_dir_all(&root).ok();
    }

    /// End-to-end lock on the REAL scaffold: terminal (which inherits vanilla-base)
    /// resolves every inheritance layer — token base+delta, template fallback to
    /// base — while keeping its own curated editable manifest (the manifest is
    /// per-theme by design, NOT inherited). Guards the whole keystone against a
    /// future refactor silently breaking one layer.
    #[test]
    fn terminal_inherits_across_layers_on_real_scaffold() {
        use crate::render::manifest::{resolve_token_layers, ThemeManifest};
        let scaffold =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");

        // Tokens: base = vanilla-base set, delta = terminal's own.
        let (base, delta) = resolve_token_layers(&scaffold, "terminal").unwrap();
        assert!(delta.is_some(), "terminal carries a delta layer");
        assert!(base.contains("\"paper\""), "base is the vanilla-base token set");

        // Templates: terminal inherits the base templates it does not override.
        let engine = TemplateEngine::load(&scaffold, &["vanilla-base", "terminal"]).unwrap();
        assert!(
            engine.has_template("terminal", "base.html"),
            "terminal inherits base.html from vanilla-base"
        );

        // Manifest: per-theme by design — terminal curates its OWN editable surface.
        let manifest = ThemeManifest::load(&scaffold.join("terminal")).unwrap().unwrap();
        assert_eq!(manifest.inherits.as_deref(), Some("vanilla-base"));
        assert!(
            manifest.editable.contains_key("color.accent"),
            "terminal declares its own editable surface"
        );
    }
}
