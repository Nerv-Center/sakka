use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

use anyhow::{anyhow, Result};
use tera::{Context, Tera};

pub struct TemplateEngine {
    engines: HashMap<String, Tera>,
}

impl TemplateEngine {
    /// Load and parse a single theme's templates (resolving its `inherits`
    /// base, if any) into a standalone Tera instance. Shared by [`load`]
    /// (every theme is mandatory) and [`load_lenient`] (a non-default
    /// theme's failure here is caught and excluded rather than fatal).
    ///
    /// [`load`]: Self::load
    /// [`load_lenient`]: Self::load_lenient
    fn load_one(themes_dir: &Path, name: &str) -> Result<Tera> {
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

        Ok(tera)
    }

    pub fn load(themes_dir: &Path, theme_names: &[&str]) -> Result<Self> {
        let mut engines = HashMap::new();
        for name in theme_names {
            let tera = Self::load_one(themes_dir, name)?;
            engines.insert(name.to_string(), tera);
        }
        Ok(TemplateEngine { engines })
    }

    /// Like [`load`](Self::load), but a theme whose templates fail to load
    /// (missing directory, a missing inherited base, or a Tera parse error)
    /// is EXCLUDED from the result instead of failing the whole call —
    /// *unless* it's `default_theme`, which stays fatal: there would be
    /// nothing left to fall back content onto.
    ///
    /// Each excluded name is logged at ERROR level (naming the theme and the
    /// underlying cause — Tera's `Display` carries the offending file/line)
    /// and returned as a `(theme, reason)` pair in the second tuple element,
    /// so the caller can both re-point any content assigned to it at
    /// `default_theme` (see
    /// [`crate::content::graph::ContentGraph::clear_unavailable_themes`]) and
    /// surface *why* to whoever triggered the build — a caller that only
    /// logs `excluded` and returns `{"status": "ok"}` leaves an admin no way
    /// to notice a theme silently vanished short of tailing server logs.
    pub fn load_lenient(
        themes_dir: &Path,
        theme_names: &[&str],
        default_theme: &str,
    ) -> Result<(Self, Vec<(String, String)>)> {
        let mut engines = HashMap::new();
        let mut excluded = Vec::new();
        for name in theme_names {
            match Self::load_one(themes_dir, name) {
                Ok(tera) => {
                    engines.insert(name.to_string(), tera);
                }
                Err(e) if *name == default_theme => {
                    return Err(e.context(format!(
                        "default theme '{default_theme}' failed to load"
                    )));
                }
                Err(e) => {
                    let reason = e.to_string();
                    eprintln!("ERROR: theme '{name}' failed to load and is excluded from the build: {reason}");
                    excluded.push((name.to_string(), reason));
                }
            }
        }
        Ok((TemplateEngine { engines }, excluded))
    }

    /// Like [`load`](Self::load) for a single theme, but reuses a cached parsed
    /// engine while the theme's template files are unchanged. The live-preview
    /// endpoints render on a per-keystroke debounce; without this each request
    /// re-reads and re-parses every `.html` in the theme (and its inherited
    /// base). The cache is self-invalidating: it keys on a signature over each
    /// template file's path + mtime + size, so any edit/add/remove rebuilds it —
    /// no write-site invalidation hooks to keep in sync. The build path keeps
    /// using [`load`](Self::load) (one-shot, always fresh).
    pub fn load_cached(themes_dir: &Path, theme: &str) -> Result<Arc<Self>> {
        let key = format!("{}\0{}", themes_dir.display(), theme);
        let sig = template_signature(themes_dir, theme);
        if let Some(c) = ENGINE_CACHE.lock().unwrap().get(&key) {
            if c.signature == sig {
                return Ok(Arc::clone(&c.engine));
            }
        }
        let engine = Arc::new(Self::load(themes_dir, &[theme])?);
        ENGINE_CACHE
            .lock()
            .unwrap()
            .insert(key, CachedEngine { signature: sig, engine: Arc::clone(&engine) });
        Ok(engine)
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

/// One cached, parsed engine plus the signature it was valid for.
struct CachedEngine {
    signature: u64,
    engine: Arc<TemplateEngine>,
}

/// Cache of parsed engines for [`TemplateEngine::load_cached`], keyed by
/// `themes_dir` + theme so two instances (or test temp dirs) that share a theme
/// NAME never collide.
static ENGINE_CACHE: LazyLock<Mutex<HashMap<String, CachedEngine>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// A signature over every template file (`theme` + its inherited base): each
/// file's relative path, mtime, and size. Any add / remove / content edit
/// changes it, so a cached engine is reused only while the templates are
/// untouched. Walking + statting is far cheaper than re-reading and re-parsing
/// every template, which is the cost this avoids on a cache hit.
fn template_signature(themes_dir: &Path, theme: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let theme_path = themes_dir.join(theme);
    let mut roots = vec![theme_path.clone()];
    if let Some(base) = theme_inherits(&theme_path) {
        roots.push(themes_dir.join(base));
    }
    let mut entries: Vec<(String, u64, u64)> = Vec::new();
    for root in &roots {
        for path in collect_html_files(root) {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let (mtime, size) = std::fs::metadata(&path)
                .map(|m| {
                    let mt = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_nanos() as u64)
                        .unwrap_or(0);
                    (mt, m.len())
                })
                .unwrap_or((0, 0));
            entries.push((rel, mtime, size));
        }
    }
    // Deterministic regardless of directory-walk order.
    entries.sort();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    entries.hash(&mut hasher);
    hasher.finish()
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
    /// container's uniform card_style, and none of the retired bespoke-partial
    /// markup survives.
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
            "catalog": serde_json::to_value(
                crate::render::manifest::ThemeManifest::load(&themes_dir.join("vanilla-base"))
                    .unwrap().unwrap().cards,
            ).unwrap(),
            "card_style_default": "dominant",
            "section": { "card_style": "standard", "spaces": [
                {
                    "name": "Kernel Notes",
                    "slug": "kernel",
                    "base_path": "/b/kernel",
                    "description": "systems log",
                    "post_count": 3,
                    "space_type": "blog",
                    "theme": "terminal",
                    "cover": "",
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
                    "card_label": "",
                    "accent_color": "",
                    "card_visual": { "kind": "cover", "src": "/media/plain.jpg" },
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

        // Every card now routes through the universal partial: the three identity
        // themes via their [card], the plain space via the catalog's dominant
        // CardSpec — so all four carry data-archetype.
        assert_eq!(
            out.matches("data-archetype=\"").count(),
            4,
            "expected 4 data-archetype attributes (every card routes via the partial); got:\n{out}"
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

        // The plain (un-themed) space falls through to the container's uniform
        // card_style — here `standard` (the dominant card), its body the cover.
        assert!(
            out.contains("Plain Blog"),
            "plain space name missing from output"
        );
        assert!(
            out.contains("space-card--dominant"),
            "plain space should render the uniform card_style (standard -> dominant):\n{out}"
        );

        // Sanity: all four space names appear in the output.
        assert!(out.contains("Kernel Notes"), "Kernel Notes missing");
        assert!(out.contains("Field Dispatch"), "Field Dispatch missing");
        assert!(out.contains("Codex of Azeroth"), "Codex of Azeroth missing");
    }

    /// The container's `card_style` renders the whole grid uniformly: every
    /// un-themed space gets the SAME style class, while each tile's body is that
    /// space's own face (cover / og:card / video) — uniform shape, differentiated
    /// content. (Replaces the retired per-space `custom` card.)
    #[test]
    fn home_spaces_uniform_card_style() {
        let manifest_dir = env!("CARGO_MANIFEST_DIR");
        let themes_dir = std::path::Path::new(manifest_dir)
            .join("../../scaffold/themes");
        let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"])
            .expect("failed to load vanilla-base theme");

        // card_style = gallery; three un-themed spaces with three different faces.
        let ctx_value = serde_json::json!({
            "site": { "base_url": "" },
            "card_specs": scaffold_card_specs(&themes_dir),
            "catalog": serde_json::to_value(
                crate::render::manifest::ThemeManifest::load(&themes_dir.join("vanilla-base"))
                    .unwrap().unwrap().cards,
            ).unwrap(),
            "card_style_default": "dominant",
            "section": {
                "card_style": "gallery",
                "spaces": [
                    {
                        "name": "Photo Blog", "slug": "photo", "base_path": "/b/photo",
                        "description": "pictures", "post_count": 7, "space_type": "blog",
                        "theme": "", "card_label": "", "accent_color": "",
                        "card_visual": { "kind": "cover", "src": "/media/p.jpg" }
                    },
                    {
                        "name": "Text Blog", "slug": "text", "base_path": "/b/text",
                        "description": "words", "post_count": 4, "space_type": "blog",
                        "theme": "", "card_label": "", "accent_color": "",
                        "card_visual": { "kind": "og", "src": "/b/text/og-image.png" }
                    },
                    {
                        "name": "Motion Blog", "slug": "motion", "base_path": "/b/motion",
                        "description": "clips", "post_count": 2, "space_type": "blog",
                        "theme": "", "card_label": "", "accent_color": "",
                        "card_visual": { "kind": "video", "src": "/media/m.webm", "poster": "/media/m.jpg" }
                    }
                ]
            }
        });
        let ctx = Context::from_serialize(&ctx_value)
            .expect("failed to build tera context");
        let out = engine
            .render("vanilla-base", "partials/home_spaces.html", &ctx)
            .expect("render failed");

        // Uniform style: the grid + all three tiles carry the glass style (the
        // legacy `gallery` section value aliases to it); no other style leaks in.
        assert!(
            out.contains("space-grid--glass"),
            "the grid should carry the resolved container style:\n{out}"
        );
        assert_eq!(
            out.matches("space-card--glass").count(),
            3,
            "all three un-themed tiles should render the uniform gallery style:\n{out}"
        );
        for other in ["space-card--dominant", "space-card--chapter", "space-card--minimal"] {
            assert!(
                !out.contains(other),
                "no other card_style should leak ({other}):\n{out}"
            );
        }

        // Differentiated bodies — each tile's own face: a cover img, a looping
        // muted video with poster, and (cover-less) the og accent-fill fallback.
        // (card_visual.src is a whole-path variable; Tera leaves `/` unescaped
        // — only `< > & " '` are escaped — so assert the raw-slash form.)
        assert!(out.contains(r#"src="/media/p.jpg""#), "cover face missing:\n{out}");
        assert!(
            out.contains(r#"src="/media/m.webm""#) && out.contains("loop muted playsinline"),
            "video face missing:\n{out}"
        );
        assert!(out.contains(r#"poster="/media/m.jpg""#), "video poster missing:\n{out}");

        // The og tile (cover-less) carries the og face — CSS swaps the cropped
        // image for an accent fill + a corner monogram (data-mono). Every tile
        // renders the name as a .card-title panel row.
        assert!(out.contains(r#"data-face="og""#), "og tile should carry the og face:\n{out}");
        assert!(out.contains(r#"data-mono="T""#), "og tile should expose its monogram (Text Blog -> T):\n{out}");
        assert_eq!(
            out.matches(r#"class="card-title""#).count(),
            3,
            "every gallery tile should render the name as a card-title panel row:\n{out}"
        );
        assert!(
            out.contains("Photo Blog") && out.contains("Motion Blog") && out.contains("Text Blog"),
            "all three tiles should show their names in the panel:\n{out}"
        );
    }

    /// A cover-less space resolves to the `none` face → a live theme-nameplate,
    /// never a cropped/whole og:card, in every style: the dominant nameplate
    /// (name + tagline), the chapter centred nameplate, and the gallery accent
    /// fill + monogram. The og:card PNG is an explicit opt-in (kind="og"), which
    /// the dominant card shows whole.
    #[test]
    fn home_spaces_coverless_nameplate_and_og_optin() {
        let manifest_dir = env!("CARGO_MANIFEST_DIR");
        let themes_dir = std::path::Path::new(manifest_dir).join("../../scaffold/themes");
        let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"])
            .expect("failed to load vanilla-base theme");

        // The looks route through the catalog + universal partial, so the home
        // context must carry `catalog` (mirrors render_home).
        let catalog = serde_json::to_value(
            crate::render::manifest::ThemeManifest::load(&themes_dir.join("vanilla-base"))
                .unwrap()
                .unwrap()
                .cards,
        )
        .unwrap();
        let render = |style: &str, face: serde_json::Value| {
            let ctx_value = serde_json::json!({
                "site": { "base_url": "" },
                "card_specs": scaffold_card_specs(&themes_dir),
                "catalog": catalog.clone(),
                "card_style_default": "dominant",
                "section": { "card_style": style, "spaces": [{
                    "name": "Aria Notes", "slug": "aria", "base_path": "/n/aria",
                    "description": "field notes", "post_count": 3, "space_type": "notes",
                    "theme": "", "card_label": "", "accent_color": "",
                    "card_visual": face
                }]}
            });
            let ctx = Context::from_serialize(&ctx_value).unwrap();
            engine.render("vanilla-base", "partials/home_spaces.html", &ctx).expect("render failed")
        };
        let none = || serde_json::json!({ "kind": "none" });

        // standard / dominant: the live theme-nameplate (name + tagline), NOT the og PNG.
        let s = render("standard", none());
        assert!(
            s.contains("space-card--dominant") && s.contains(r#"data-face="none""#),
            "cover-less standard is the dominant none face:\n{s}"
        );
        assert!(
            s.contains("card-nameplate-text") && s.contains("Aria Notes")
                && s.contains("card-nameplate-tagline") && s.contains("field notes"),
            "the dominant nameplate carries the name + tagline:\n{s}"
        );
        assert!(!s.contains("og-image.png"), "cover-less standard is the nameplate, not the og PNG:\n{s}");

        // chapter: the centred nameplate.
        let c = render("chapter", none());
        assert!(
            c.contains(r#"data-archetype="chapter""#) && c.contains(r#"data-face="none""#),
            "cover-less chapter is the chapter none face:\n{c}"
        );
        assert!(c.contains("card-nameplate") && c.contains("Aria Notes"), "chapter cover-less shows the name nameplate:\n{c}");

        // gallery: the accent fill + corner monogram.
        let g = render("gallery", none());
        assert!(
            g.contains("space-card--glass") && g.contains(r#"data-face="none""#),
            "cover-less gallery is the glass none face:\n{g}"
        );
        assert!(g.contains(r#"data-mono="A""#), "gallery cover-less exposes its monogram (Aria -> A):\n{g}");

        // Explicit og opt-in: the dominant card shows the og:card image whole.
        let o = render("standard", serde_json::json!({ "kind": "og", "src": "/n/aria/og-image.png" }));
        assert!(
            o.contains(r#"data-face="og""#) && o.contains("og-image.png"),
            "an explicit og opt-in shows the og:card image whole:\n{o}"
        );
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
        // Tera leaves `/` unescaped inside the .html attribute (only `< > & " '`
        // are escaped); assert the raw-slash form.
        assert!(
            out.contains("href=\"https://x.test/b/bare/\""),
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

    /// The extended contract: a `body` slot with `source: visual` renders the
    /// space's face (cover/video/og) as media in a `.card-body` wrapper — the
    /// piece that lets the slot model show a picture, not just text.
    #[test]
    fn card_html_body_slot_renders_the_face_visual() {
        let manifest_dir = env!("CARGO_MANIFEST_DIR");
        let themes_dir = std::path::Path::new(manifest_dir).join("../../scaffold/themes");
        let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"]).expect("load");
        let ctx_value = serde_json::json!({
            "site": { "base_url": "" },
            "card": { "style": "probe", "slots": [
                { "region": "title", "source": "name" },
                { "region": "body",  "source": "visual" }
            ]},
            "sb": {
                "name": "Body Probe", "base_path": "/b/probe", "space_type": "blog",
                "card_visual": { "kind": "og", "src": "/b/probe/og-image.png" }
            }
        });
        let ctx = Context::from_serialize(&ctx_value).unwrap();
        let out = engine.render("vanilla-base", "partials/cards/card.html", &ctx).expect("render");
        // data-face carries the resolved kind so CSS owns the style × face matrix.
        assert!(out.contains(r#"class="card-body" data-face="og""#), "body slot should emit a card-body wrapper tagged with the face kind:\n{out}");
        assert!(out.contains("og-image.png"), "body slot should render the face visual:\n{out}");
        // The nameplate is always present (CSS reveals it for the cover-less face).
        assert!(out.contains(r#"class="card-nameplate""#), "body slot should emit the always-present nameplate:\n{out}");
        assert!(out.contains("Body Probe"), "the title slot still renders text:\n{out}");
    }

    /// A slot `effect` adds its hook class (`card-fx-<effect>`) to the rendered
    /// span — the path the goo travels.
    #[test]
    fn card_html_applies_slot_effect() {
        let manifest_dir = env!("CARGO_MANIFEST_DIR");
        let themes_dir = std::path::Path::new(manifest_dir).join("../../scaffold/themes");
        let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"]).expect("load");
        let ctx_value = serde_json::json!({
            "site": { "base_url": "" },
            "card": { "style": "probe", "slots": [
                { "region": "title", "source": "name", "effect": "goo" }
            ]},
            "sb": { "name": "Goo Probe", "base_path": "/b/goo", "space_type": "blog" }
        });
        let ctx = Context::from_serialize(&ctx_value).unwrap();
        let out = engine.render("vanilla-base", "partials/cards/card.html", &ctx).expect("render");
        assert!(out.contains("card-fx-goo"), "the goo effect should add its hook class:\n{out}");
        assert!(out.contains("Goo Probe"), "the value still renders:\n{out}");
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

    #[test]
    fn load_cached_reuses_until_templates_change() {
        // A unique temp theme dir (not the shared scaffold) so we can mutate it.
        let tmp = std::env::temp_dir().join(format!("sakka-tmpl-cache-{}", std::process::id()));
        let theme = tmp.join("t");
        std::fs::remove_dir_all(&tmp).ok();
        std::fs::create_dir_all(&theme).unwrap();
        std::fs::write(theme.join("page.html"), "<p>one</p>").unwrap();

        let e1 = TemplateEngine::load_cached(&tmp, "t").unwrap();
        let e2 = TemplateEngine::load_cached(&tmp, "t").unwrap();
        assert!(Arc::ptr_eq(&e1, &e2), "unchanged templates reuse the cached engine");

        // A content edit (different size, so robust to coarse mtime) must rebuild.
        std::fs::write(theme.join("page.html"), "<p>two — longer than before</p>").unwrap();
        let e3 = TemplateEngine::load_cached(&tmp, "t").unwrap();
        assert!(!Arc::ptr_eq(&e1, &e3), "a template edit invalidates the cache");

        std::fs::remove_dir_all(&tmp).ok();
    }
}

#[cfg(test)]
mod load_lenient_tests {
    use super::*;

    fn tmp_dir(suffix: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("sakka_load_lenient_test_{suffix}_{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A non-default theme whose template fails to parse (here: a filter Tera
    /// doesn't know — `finalize_templates` rejects it while adding the raw
    /// template, the same class of failure a Tera version bump can trigger in
    /// a pre-existing theme clone, e.g. a filter removed between majors) is
    /// excluded rather than failing the whole call; the healthy default theme
    /// still loads.
    #[test]
    fn excludes_broken_non_default_theme() {
        let root = tmp_dir("broken_non_default");
        std::fs::create_dir_all(root.join("vanilla-base")).unwrap();
        std::fs::write(root.join("vanilla-base").join("page.html"), "<p>ok</p>").unwrap();
        std::fs::create_dir_all(root.join("broken")).unwrap();
        std::fs::write(root.join("broken").join("page.html"), "<p>{{ 1 | no_such_filter }}</p>").unwrap();

        let (engine, excluded) =
            TemplateEngine::load_lenient(&root, &["vanilla-base", "broken"], "vanilla-base")
                .expect("a non-default theme's failure must not fail the whole load");

        assert_eq!(excluded.len(), 1);
        assert_eq!(excluded[0].0, "broken");
        assert!(
            excluded[0].1.contains("no_such_filter") || excluded[0].1.contains("filter"),
            "the reason must name the underlying cause, not just the theme: {}",
            excluded[0].1
        );
        assert!(
            engine.has_template("vanilla-base", "page.html"),
            "the healthy default theme must still load"
        );
        assert!(
            !engine.engines.contains_key("broken"),
            "the broken theme must not be present in the engine at all"
        );

        std::fs::remove_dir_all(&root).ok();
    }

    /// A non-default theme with no directory at all (e.g. a dangling
    /// `theme_assignments` row surviving as a bare name) is excluded the same
    /// way as a parse failure — the exclusion path doesn't care *why* a theme
    /// couldn't be loaded. The reason names the missing directory.
    #[test]
    fn excludes_missing_non_default_theme_directory() {
        let root = tmp_dir("missing_non_default");
        std::fs::create_dir_all(root.join("vanilla-base")).unwrap();
        std::fs::write(root.join("vanilla-base").join("page.html"), "<p>ok</p>").unwrap();

        let (engine, excluded) =
            TemplateEngine::load_lenient(&root, &["vanilla-base", "ghost"], "vanilla-base")
                .expect("a missing non-default theme directory must not fail the whole load");

        assert_eq!(excluded.len(), 1);
        assert_eq!(excluded[0].0, "ghost");
        assert!(
            excluded[0].1.contains("not found"),
            "the reason must say the directory was not found: {}",
            excluded[0].1
        );
        assert!(engine.has_template("vanilla-base", "page.html"));

        std::fs::remove_dir_all(&root).ok();
    }

    /// The default theme itself failing to load stays fatal — there is
    /// nothing left to fall content back onto.
    #[test]
    fn default_theme_failure_is_fatal() {
        let root = tmp_dir("default_broken");
        std::fs::create_dir_all(root.join("vanilla-base")).unwrap();
        std::fs::write(root.join("vanilla-base").join("page.html"), "<p>{{ 1 | no_such_filter }}</p>").unwrap();

        let result = TemplateEngine::load_lenient(&root, &["vanilla-base"], "vanilla-base");
        assert!(result.is_err(), "the default theme's own failure must propagate");

        std::fs::remove_dir_all(&root).ok();
    }

    /// When every requested theme loads cleanly, `excluded` is empty and both
    /// engines are present — the common case must not regress.
    #[test]
    fn returns_no_exclusions_when_everything_loads() {
        let root = tmp_dir("all_healthy");
        std::fs::create_dir_all(root.join("vanilla-base")).unwrap();
        std::fs::write(root.join("vanilla-base").join("page.html"), "<p>base</p>").unwrap();
        std::fs::create_dir_all(root.join("terminal")).unwrap();
        std::fs::write(root.join("terminal").join("page.html"), "<p>terminal</p>").unwrap();

        let (engine, excluded) =
            TemplateEngine::load_lenient(&root, &["vanilla-base", "terminal"], "vanilla-base")
                .expect("healthy themes must load");

        assert!(excluded.is_empty());
        assert!(engine.has_template("vanilla-base", "page.html"));
        assert!(engine.has_template("terminal", "page.html"));

        std::fs::remove_dir_all(&root).ok();
    }
}
