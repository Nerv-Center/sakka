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
mod render_tests;
#[cfg(test)]
mod inheritance_tests;
#[cfg(test)]
mod load_lenient_tests;
