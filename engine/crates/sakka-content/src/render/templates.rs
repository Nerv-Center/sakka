//! Loads inherited theme templates and invalidates previews when an ancestor changes.
//! Theme directories remain within the configured root; child templates win.
//! The engine adds its own home page template after the theme files, so no
//! theme file replaces it, unless the theme's `base.html` lacks a block it fills.
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

use anyhow::{Result, anyhow};
use tera::{Context, Tera};

/// Template the site home renders with: the home's title, body class,
/// canonical link and `og:` tags, and the `article.page` wrapper around its
/// sections. It extends the theme's `base.html`, so the home keeps the theme's
/// layout. Only themes whose `base.html` defines the `title`, `body_class`,
/// `head` and `content` blocks get it; the others render their home through
/// their own `section_page.html`.
pub const HOME_PAGE_TEMPLATE: &str = "sakka/home_page.html";

#[derive(Clone)]
pub struct TemplateEngine {
    engines: HashMap<String, Arc<Tera>>,
    themes_dir: std::path::PathBuf,
    sidebar_themes: std::collections::HashSet<String>,
    navigation_slots: HashMap<String, Vec<crate::navigation::MenuSlot>>,
    pub(crate) shared_sidebars: Arc<crate::render::pages::SharedSidebars>,
}

impl TemplateEngine {
    /// Load and parse a single theme's templates (resolving its `inherits`
    /// base, if any) into a standalone Tera instance. Shared by [`load`]
    /// (every theme is mandatory) and [`load_lenient`] (a non-default
    /// theme's failure here is caught and excluded rather than fatal).
    ///
    /// [`load`]: Self::load
    /// [`load_lenient`]: Self::load_lenient
    fn load_one(themes_dir: &Path, name: &str) -> Result<(Tera, Vec<crate::navigation::MenuSlot>)> {
        let theme_path = themes_dir.join(name);
        if !theme_path.exists() {
            return Err(anyhow!(
                "Theme directory not found: {}",
                theme_path.display()
            ));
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
        let mut slots = super::manifest::ThemeManifest::default().menu_slots()?;

        for root in theme_directories(themes_dir, name)? {
            if let Some(manifest) = super::manifest::ThemeManifest::load(&root)?
                && manifest.navigation_slots.is_some()
            {
                slots = manifest.menu_slots()?;
            }
            for path in collect_html_files(&root) {
                let rel = path
                    .strip_prefix(&root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let content = std::fs::read_to_string(&path)
                    .map_err(|e| anyhow!("Failed to read {}: {}", path.display(), e))?;
                template_map.insert(rel, content);
            }
        }
        // After the theme files, so a theme file of the same name cannot
        // replace it. A theme without `base.html` has nothing to extend; its
        // home renders through its own templates. Tera refuses a child that
        // fills a block its parents lack, and reports blocks only by failing
        // the whole build, so a theme whose `base.html` lacks one of the home's
        // blocks is built again without the home template.
        if template_map.contains_key("base.html") {
            template_map.insert(
                HOME_PAGE_TEMPLATE.to_owned(),
                include_str!("templates/home_page.html").to_owned(),
            );
            if let Ok(tera) = Self::build_tera(&template_map) {
                return Ok((tera, slots));
            }
            template_map.remove(HOME_PAGE_TEMPLATE);
        }
        let tera = Self::build_tera(&template_map)
            .map_err(|e| anyhow!("Failed to load templates in theme '{}': {}", name, e))?;

        Ok((tera, slots))
    }

    /// A Tera instance with the engine's filters and tests, holding `template_map`.
    fn build_tera(template_map: &BTreeMap<String, String>) -> tera::TeraResult<Tera> {
        let mut tera = Tera::default();
        tera.register_filter(
            "urlencode",
            |value: String, _: tera::Kwargs, _: &tera::State| {
                url::form_urlencoded::byte_serialize(value.as_bytes())
                    .collect::<String>()
                    .replace('+', "%20")
            },
        );
        tera.register_filter(
            "tag_url_segment",
            |value: String, _: tera::Kwargs, _: &tera::State| {
                crate::navigation::tags::url_segment(&value)
            },
        );
        // `url('{{ value | css_url }}')`: `value` as an address inside a CSS
        // `url()`. Autoescape does not protect it there: the browser decodes
        // `&#39;` in a `style` attribute before it reads the CSS.
        tera.register_filter(
            "css_url",
            |value: String, _: tera::Kwargs, _: &tera::State| {
                super::library_media::encode_url_delimiters(&value).into_owned()
            },
        );
        // `{{ value | tojson }}`: `value` as JSON, for a value inside a
        // `<script>` element. `<`, `>`, `&` and `'` are written as `\u003c`,
        // `\u003e`, `\u0026` and `\u0027`, so no value can end the element,
        // and the result is marked safe, so autoescape leaves the JSON as it is.
        tera.register_filter(
            "tojson",
            |value: tera::Value,
             _: tera::Kwargs,
             _: &tera::State|
             -> tera::TeraResult<tera::Value> {
                let json = serde_json::to_string(&value)
                    .map_err(|e| tera::Error::message(format!("tojson: {e}")))?;
                Ok(tera::Value::safe_string(
                    &json
                        .replace('<', "\\u003c")
                        .replace('>', "\\u003e")
                        .replace('&', "\\u0026")
                        .replace('\'', "\\u0027"),
                ))
            },
        );
        // `{% if key is standard_variant(of="card") %}`: true when the CSS
        // standard declares `key` as a variant of that object, so templates emit
        // `sakka-<object>--<key>` only for registered names. An object the
        // standard lacks is an error, so a typo cannot drop classes silently.
        tera.register_test(
            "standard_variant",
            |value: &str, kwargs: tera::Kwargs, _: &tera::State| -> tera::TeraResult<bool> {
                let object: &str = kwargs.must_get("of")?;
                let declared = sakka_css::standard::standard()
                    .object(object)
                    .ok_or_else(|| {
                        tera::Error::message(format!(
                            "standard_variant: the CSS standard has no object {object:?}"
                        ))
                    })?;
                Ok(declared.variants.iter().any(|v| v.name == value))
            },
        );
        let refs: Vec<(&str, &str)> = template_map
            .iter()
            .map(|(n, c)| (n.as_str(), c.as_str()))
            .collect();
        tera.add_raw_templates(refs)?;
        Ok(tera)
    }

    pub fn load(themes_dir: &Path, theme_names: &[&str]) -> Result<Self> {
        let mut engines = HashMap::new();
        let mut navigation_slots = HashMap::new();
        for name in theme_names {
            let (tera, slots) = Self::load_one(themes_dir, name)?;
            navigation_slots.insert(name.to_string(), slots);
            engines.insert(name.to_string(), Arc::new(tera));
        }
        let sidebar_themes = sidebar_themes(themes_dir, engines.keys());
        Ok(TemplateEngine {
            engines,
            themes_dir: themes_dir.to_path_buf(),
            sidebar_themes,
            navigation_slots,
            shared_sidebars: Default::default(),
        })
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
        let mut navigation_slots = HashMap::new();
        for name in theme_names {
            match Self::load_one(themes_dir, name) {
                Ok((tera, slots)) => {
                    navigation_slots.insert(name.to_string(), slots);
                    engines.insert(name.to_string(), Arc::new(tera));
                }
                Err(e) if *name == default_theme => {
                    return Err(
                        e.context(format!("default theme '{default_theme}' failed to load"))
                    );
                }
                Err(e) => {
                    let reason = e.to_string();
                    eprintln!(
                        "ERROR: theme '{name}' failed to load and is excluded from the build: {reason}"
                    );
                    excluded.push((name.to_string(), reason));
                }
            }
        }
        let sidebar_themes = sidebar_themes(themes_dir, engines.keys());
        Ok((
            TemplateEngine {
                engines,
                themes_dir: themes_dir.to_path_buf(),
                sidebar_themes,
                navigation_slots,
                shared_sidebars: Default::default(),
            },
            excluded,
        ))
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
        let sig = template_signature(themes_dir, theme)?;
        #[allow(
            clippy::unwrap_in_result,
            reason = "a poisoned lock means another thread panicked mid-update"
        )]
        if let Some(c) = ENGINE_CACHE
            .lock()
            .expect("template cache lock poisoned")
            .get(&key)
            && c.signature == sig
        {
            return Ok(Arc::clone(&c.engine));
        }
        let engine = Arc::new(Self::load(themes_dir, &[theme])?);
        #[allow(
            clippy::unwrap_in_result,
            reason = "a poisoned lock means another thread panicked mid-update"
        )]
        ENGINE_CACHE
            .lock()
            .expect("template cache lock poisoned")
            .insert(
                key,
                CachedEngine {
                    signature: sig,
                    engine: Arc::clone(&engine),
                },
            );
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

    pub fn themes_dir(&self) -> &Path {
        &self.themes_dir
    }
    pub fn supports_sidebar(&self, theme: &str) -> bool {
        self.sidebar_themes.contains(theme)
    }
    pub fn menu_slots(&self, theme: &str) -> Result<&[crate::navigation::MenuSlot]> {
        self.navigation_slots
            .get(theme)
            .map(Vec::as_slice)
            .ok_or_else(|| anyhow!("Theme menu locations are unavailable"))
    }
    /// Bind fresh snapshots to one render session without mutating the parsed
    /// template cache or reusing a collection index from another content graph.
    pub fn with_sidebars(
        &self,
        sidebars: Arc<crate::render::pages::SharedSidebars>,
    ) -> Result<Self> {
        let mut result = self.clone();
        for theme in sidebars.themes() {
            if !result.engines.contains_key(theme) {
                let cached = Self::load_cached(&self.themes_dir, theme)?;
                result.engines.extend(cached.engines.clone());
                result
                    .navigation_slots
                    .extend(cached.navigation_slots.clone());
            }
        }
        result.shared_sidebars = sidebars;
        Ok(result)
    }
}

fn sidebar_themes<'a>(
    root: &Path,
    themes: impl Iterator<Item = &'a String>,
) -> std::collections::HashSet<String> {
    themes
        .filter(|theme| {
            crate::render::manifest::ThemeManifest::load(&root.join(theme))
                .ok()
                .flatten()
                .is_some_and(|m| m.regions.sidebar)
        })
        .cloned()
        .collect()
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
fn template_signature(themes_dir: &Path, theme: &str) -> Result<u64> {
    use std::hash::{Hash, Hasher};
    let roots = theme_directories(themes_dir, theme)?;
    let mut entries: Vec<(String, u64, u64)> = Vec::new();
    for root in &roots {
        for path in collect_html_files(root)
            .into_iter()
            .chain(std::iter::once(root.join("theme.toml")))
        {
            let rel = path
                .strip_prefix(themes_dir)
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
    Ok(hasher.finish())
}

/// Resolve ancestor directories root first, preserving child override order.
/// Reject missing parents, cycles, and paths that escape the configured theme root.
pub fn theme_directories(themes_dir: &Path, theme: &str) -> Result<Vec<std::path::PathBuf>> {
    let canonical_root = themes_dir.canonicalize()?;
    let mut chain = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut current = Some(theme.to_owned());
    while let Some(name) = current {
        let mut parts = Path::new(&name).components();
        if !matches!(parts.next(), Some(std::path::Component::Normal(_))) || parts.next().is_some()
        {
            return Err(anyhow!("Invalid theme name '{name}'"));
        }
        if !seen.insert(name.clone()) {
            return Err(anyhow!("Theme inheritance cycle at '{name}'"));
        }
        let directory = themes_dir.join(&name);
        let canonical = directory
            .canonicalize()
            .map_err(|e| anyhow!("Theme directory not found for '{name}': {e}"))?;
        if !canonical.starts_with(&canonical_root) || !canonical.is_dir() {
            return Err(anyhow!("Theme '{name}' is outside the theme directory"));
        }
        current = theme_inherits(&directory);
        chain.push(directory);
    }
    chain.reverse();
    Ok(chain)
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
mod cover_focal_tests;
#[cfg(test)]
mod inheritance_tests;
#[cfg(test)]
mod load_lenient_tests;
#[cfg(test)]
mod render_tests;
