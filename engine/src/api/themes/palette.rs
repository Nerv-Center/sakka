//! Bounded theme metadata to numeric gallery colors. No theme assets are read.

use crate::api::ApiError;
use sakka_content::render::tokens::{token_css_vars, token_values};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::Read,
    path::{Component, Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PaletteColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    #[schemars(range(min = 0.0, max = 1.0))]
    pub a: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ThemePalette {
    pub paper: PaletteColor,
    pub ink: PaletteColor,
    pub accent: PaletteColor,
    pub muted: PaletteColor,
    pub rule: PaletteColor,
    pub panel: PaletteColor,
}

const MAX_FILE_BYTES: usize = 128 * 1024;
const MAX_MANIFEST_BYTES: usize = 64 * 1024;
const MAX_TOKENS: usize = 512;
const MAX_ALIASES: usize = 16;
const MAX_CACHE_FILES: usize = 32;
const ROLES: [(&str, &str); 6] = [
    ("paper", "--bg"),
    ("ink", "--fg"),
    ("accent", "--accent"),
    ("muted", "--muted"),
    ("rule", "--border"),
    ("panel", "--card-bg"),
];

/// Resolve one batch with one bounded override query and blocking metadata work.
pub(crate) async fn load_many(
    root: PathBuf,
    slugs: Vec<String>,
    pool: &sakka_db::Pool,
) -> Result<Vec<Option<ThemePalette>>, ApiError> {
    let overrides = sakka_db::theme_configs::get_palette_overrides(pool, &slugs).await?;
    tokio::task::spawn_blocking(move || {
        let mut reader = PaletteReader::new(&root);
        slugs
            .iter()
            .map(|slug| reader.resolve(slug, overrides.get(slug)))
            .collect()
    })
    .await
    .map_err(|e| ApiError::internal(format!("Palette resolution failed: {e}")))
}

/// Optional enrichment must not fail an already-completed create or import.
pub(crate) async fn load_one(
    root: PathBuf,
    slug: &str,
    pool: &sakka_db::Pool,
) -> Option<ThemePalette> {
    match load_many(root, vec![slug.to_owned()], pool).await {
        Ok(mut palettes) => palettes.pop().flatten(),
        Err(error) => {
            tracing::warn!(
                ?error,
                theme = slug,
                "Unable to resolve saved theme palette"
            );
            None
        }
    }
}

#[derive(Default, Deserialize)]
struct PaletteManifest {
    inherits: Option<String>,
    tokens: Option<String>,
}

struct PaletteReader {
    root: Option<PathBuf>,
    // Request-local and capped: a shared parent need not be read for every card.
    files: HashMap<PathBuf, Option<String>>,
}

impl PaletteReader {
    fn new(root: &Path) -> Self {
        Self {
            root: root.canonicalize().ok(),
            files: HashMap::new(),
        }
    }

    fn directory(&self, slug: &str) -> Option<PathBuf> {
        if crate::api::validate_slug(slug).is_err() || slug.len() > 128 {
            return None;
        }
        let root = self.root.as_ref()?;
        let path = root.join(slug).canonicalize().ok()?;
        (path.parent() == Some(root.as_path()) && path.is_dir()).then_some(path)
    }

    fn read(&mut self, dir: &Path, name: &str, limit: usize) -> Option<String> {
        if name.len() > 256 || name.contains(['\\', ':']) {
            return None;
        }
        let relative = Path::new(name);
        if relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        {
            return None;
        }
        let path = dir.join(relative).canonicalize().ok()?;
        if !path.starts_with(dir) || !path.is_file() {
            return None;
        }
        if let Some(value) = self.files.get(&path) {
            return value.as_ref().filter(|s| s.len() <= limit).cloned();
        }
        let value = (|| {
            let file = File::open(&path).ok()?;
            if !file.metadata().ok()?.is_file() {
                return None;
            }
            let mut bytes = Vec::new();
            file.take((limit + 1) as u64).read_to_end(&mut bytes).ok()?;
            if bytes.len() > limit {
                return None;
            }
            String::from_utf8(bytes).ok()
        })();
        if self.files.len() >= MAX_CACHE_FILES {
            self.files.clear();
        }
        self.files.insert(path, value.clone());
        value
    }

    fn manifest(&mut self, dir: &Path) -> Option<PaletteManifest> {
        // Older themes without a manifest may still provide tokens.json.
        if !dir.join("theme.toml").try_exists().ok()? {
            return Some(PaletteManifest::default());
        }
        toml::from_str(&self.read(dir, "theme.toml", MAX_MANIFEST_BYTES)?).ok()
    }

    fn tokens(&mut self, dir: &Path, manifest: &PaletteManifest) -> Option<Option<String>> {
        let name = manifest.tokens.as_deref().unwrap_or("tokens.json");
        let path = Path::new(name);
        if name.len() > 256
            || name.contains(['\\', ':'])
            || path
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
            || path.extension()?.to_str()? != "json"
        {
            return None;
        }
        if !dir.join(path).try_exists().ok()? {
            return Some(None);
        }
        Some(Some(self.read(dir, name, MAX_FILE_BYTES)?))
    }

    fn resolve(&mut self, slug: &str, overrides: Option<&Value>) -> Option<ThemePalette> {
        let dir = self.directory(slug)?;
        let manifest = self.manifest(&dir)?;
        let own = self.tokens(&dir, &manifest)?;
        let (base, delta) = if let Some(parent) = &manifest.inherits {
            if parent == slug {
                return None;
            }
            let dir = self.directory(parent)?;
            let parent_manifest = self.manifest(&dir)?;
            // The public token renderer supports one parent, not a recursive tree.
            if parent_manifest.inherits.is_some() {
                return None;
            }
            (self.tokens(&dir, &parent_manifest)??, own)
        } else {
            (own?, None)
        };

        let mut raw = flatten(&base)?;
        if let Some(delta) = &delta {
            raw.extend(flatten(delta)?);
        }
        if raw.len() > MAX_TOKENS {
            return None;
        }
        for path in raw.keys() {
            validate_alias(path, &raw, &mut Vec::new())?;
        }
        let values = token_values(&base, delta.as_deref()).ok()?;
        let vars = token_css_vars(&base, delta.as_deref()).ok()?;
        let overrides = match overrides {
            Some(value) => Some(validate_overrides(value)?),
            None => None,
        };
        let mut colors = BTreeMap::new();
        for (role, css_var) in ROLES {
            let mut bindings = vars.iter().filter(|(_, var)| var.as_str() == css_var);
            let (path, _) = bindings.next()?;
            let token = raw.get(path)?;
            if bindings.next().is_some()
                || token.get("$type")?.as_str()? != "color"
                || token
                    .pointer("/$extensions/sakka/cssString")
                    .and_then(Value::as_bool)
                    == Some(true)
            {
                return None;
            }
            let value = overrides
                .as_ref()
                .and_then(|map| map.get(path).and_then(Value::as_str))
                .or_else(|| values.get(path).map(String::as_str))?;
            let [r, g, b, a] = sakka_css::color::parse_srgba(value)?;
            colors.insert(
                role,
                PaletteColor {
                    r,
                    g,
                    b,
                    a: f64::from(a) / 255.0,
                },
            );
        }
        Some(ThemePalette {
            paper: colors.remove("paper")?,
            ink: colors.remove("ink")?,
            accent: colors.remove("accent")?,
            muted: colors.remove("muted")?,
            rule: colors.remove("rule")?,
            panel: colors.remove("panel")?,
        })
    }
}

fn flatten(json: &str) -> Option<BTreeMap<String, Value>> {
    let root: Value = serde_json::from_str(json).ok()?;
    let mut flat = BTreeMap::new();
    for (group, value) in root.as_object()? {
        if group.starts_with('$') {
            continue;
        }
        if group.len() > 64 {
            return None;
        }
        let Some(entries) = value.as_object() else {
            continue;
        };
        for (name, token) in entries {
            if name.starts_with('$') {
                continue;
            }
            if name.len() > 64 || flat.len() >= MAX_TOKENS {
                return None;
            }
            let object = token.as_object()?;
            if object
                .get("$value")?
                .as_str()
                .is_some_and(|s| s.len() > 256)
            {
                return None;
            }
            if let Some(alpha) = token.pointer("/$extensions/sakka/alpha") {
                let a = alpha.as_f64()?;
                if !a.is_finite() || !(0.0..=1.0).contains(&a) {
                    return None;
                }
            }
            flat.insert(format!("{group}.{name}"), token.clone());
        }
    }
    Some(flat)
}

fn validate_alias<'a>(
    path: &'a str,
    flat: &'a BTreeMap<String, Value>,
    visiting: &mut Vec<&'a str>,
) -> Option<()> {
    if visiting.len() >= MAX_ALIASES || visiting.contains(&path) {
        return None;
    }
    let token = flat.get(path)?;
    if let Some(value) = token.get("$value")?.as_str() {
        if let Some(alias) = value
            .trim()
            .strip_prefix('{')
            .and_then(|s| s.strip_suffix('}'))
        {
            visiting.push(path);
            validate_alias(alias, flat, visiting)?;
            visiting.pop();
        }
    }
    Some(())
}

fn validate_overrides(value: &Value) -> Option<&serde_json::Map<String, Value>> {
    let map = value.as_object()?;
    if map.len() > 200
        || map
            .iter()
            .any(|(k, v)| k.len() > 129 || v.as_str().is_none_or(|s| s.len() > 256))
    {
        return None;
    }
    Some(map)
}

#[cfg(test)]
mod tests;
