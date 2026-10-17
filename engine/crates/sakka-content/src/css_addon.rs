//! CSS-extension addon **types** — the on-disk file packages.
//!
//! An addon *type* is a small directory, shipped/imported like a theme:
//!
//! ```text
//! <id>/
//!   addon.toml   # manifest: name, target slots, exposed params, meta
//!   style.css    # the authored effect CSS (validated + scoped by sakka-css)
//!   assets/      # optional bundled media, served from the user's media origin
//! ```
//!
//! Built-ins ship in the scaffold; user-authored ones live in a per-project
//! addons directory. A *placement* ([`crate`]'s `addon_placements` in sakka-db)
//! references a type by `id` and pins it to a slot/scope with params.
//!
//! `#[serde(deny_unknown_fields)]` on the manifest mirrors the theme manifest's
//! default-deny posture: an addon carrying keys this engine doesn't model is
//! rejected, not silently accepted.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::render::manifest::ControlKind;

/// File name of an addon's manifest within its package directory.
pub const MANIFEST_FILE: &str = "addon.toml";
/// File name of an addon's authored CSS within its package directory.
pub const STYLE_FILE: &str = "style.css";

/// An addon's `addon.toml`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddonManifest {
    /// Human-readable name. Falls back to the package directory id when absent.
    #[serde(default)]
    pub name: Option<String>,

    /// Catalog slot ids this addon can be placed on (used by the editor to
    /// offer the addon only for compatible slots). An empty list means the
    /// addon declares no slot affinity.
    #[serde(default)]
    pub slots: Vec<String>,

    /// Exposed parameters: name → spec. The editor renders a control per entry
    /// and the authored CSS reads them (as custom properties). An empty map
    /// means the addon takes no parameters.
    #[serde(default)]
    pub params: BTreeMap<String, AddonParam>,

    /// Authoring metadata (author, version, description).
    #[serde(default)]
    pub meta: Option<AddonMeta>,
}

/// One exposed addon parameter.
///
/// Mirrors the theme manifest's editable-token shape so the editor renders the
/// same rich controls it uses for theme tokens: [`control`](AddonParam::control)
/// selects the widget, and `options` / `min` / `max` / `step` constrain it
/// (`options` for a `select`; the range bounds for a `range`). `default` (the
/// one addon-specific field) seeds the value until a placement overrides it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddonParam {
    /// Human label for the editor; falls back to the parameter name.
    #[serde(default)]
    pub label: Option<String>,
    /// Default value — a CSS value string (e.g. `"0.2"`, `"#00ff66"`).
    pub default: String,
    /// Which editor control to render. Defaults to a plain text field, so an
    /// addon that declares only a default still works.
    #[serde(default)]
    pub control: ControlKind,
    /// For `select`: the allowed values.
    #[serde(default)]
    pub options: Vec<String>,
    /// For `range`: inclusive minimum (a CSS value sharing `default`'s unit).
    #[serde(default)]
    pub min: Option<String>,
    /// For `range`: inclusive maximum.
    #[serde(default)]
    pub max: Option<String>,
    /// For `range`: step increment.
    #[serde(default)]
    pub step: Option<String>,
}

/// Addon authoring metadata.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddonMeta {
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

impl AddonManifest {
    /// The JSON Schema for the addon manifest, derived from these types — the
    /// single source of truth the editor / untrusted-import checks validate
    /// against (mirrors `ThemeManifest::json_schema`).
    pub fn json_schema() -> serde_json::Value {
        serde_json::to_value(schemars::schema_for!(AddonManifest))
            .expect("AddonManifest JSON Schema is always serializable")
    }
}

/// A loaded addon type: its manifest and authored CSS, identified by package id.
#[derive(Debug, Clone)]
pub struct Addon {
    /// Package id (the directory name).
    pub id: String,
    /// Parsed manifest (defaults when no `addon.toml` is present).
    pub manifest: AddonManifest,
    /// Raw authored CSS from `style.css` — not yet validated or scoped; pass it
    /// through `sakka_css`/`css_slots::scan_for_slot` before serving.
    pub css: String,
}

/// Load an addon package from a directory: `<dir>/addon.toml` (optional) plus
/// `<dir>/style.css` (required — an addon with no CSS is meaningless).
pub fn load(id: &str, dir: &Path) -> Result<Addon> {
    let manifest_path = dir.join(MANIFEST_FILE);
    let manifest = if manifest_path.exists() {
        let text = std::fs::read_to_string(&manifest_path)
            .with_context(|| format!("reading {}", manifest_path.display()))?;
        toml::from_str(&text).with_context(|| format!("parsing {}", manifest_path.display()))?
    } else {
        AddonManifest::default()
    };

    let style_path = dir.join(STYLE_FILE);
    let css = std::fs::read_to_string(&style_path)
        .with_context(|| format!("reading {}", style_path.display()))?;

    Ok(Addon {
        id: id.to_string(),
        manifest,
        css,
    })
}

/// Load an addon by id from an addons root directory (`<root>/<id>/`).
///
/// The id is validated against path traversal — it comes from a placement row
/// (ultimately user-controlled), so it must not escape `root`.
pub fn load_from_root(root: &Path, id: &str) -> Result<Addon> {
    if id.is_empty()
        || id.contains('/')
        || id.contains('\\')
        || id.contains("..")
        || id.starts_with('.')
    {
        anyhow::bail!("invalid addon id `{id}`");
    }
    load(id, &root.join(id))
}

/// List every installed addon package under `root` — each subdirectory that
/// loads (has a `style.css`). Packages that fail to load (missing CSS, bad
/// manifest) are skipped. Sorted by id for stable output. Returns an empty
/// vec when the root doesn't exist.
pub fn list_installed(root: &Path) -> Vec<Addon> {
    let mut addons = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        return addons;
    };
    for entry in entries.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let Some(id) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if let Ok(addon) = load(&id, &entry.path()) {
            addons.push(addon);
        }
    }
    addons.sort_by(|a, b| a.id.cmp(&b.id));
    addons
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn write_addon(root: &Path, id: &str, manifest: Option<&str>, css: &str) {
        let dir = root.join(id);
        fs::create_dir_all(&dir).unwrap();
        if let Some(m) = manifest {
            fs::write(dir.join(MANIFEST_FILE), m).unwrap();
        }
        fs::write(dir.join(STYLE_FILE), css).unwrap();
    }

    #[test]
    fn loads_manifest_and_css() {
        let tmp = TempDir::new().unwrap();
        write_addon(
            tmp.path(),
            "scanlines",
            Some(
                r#"
name = "CRT Scanlines"
slots = ["page-background"]

[params.opacity]
label = "Opacity"
default = "0.2"

[meta]
author = "Flynn"
version = "1.0.0"
"#,
            ),
            ".x { opacity: var(--opacity); }",
        );

        let addon = load_from_root(tmp.path(), "scanlines").unwrap();
        assert_eq!(addon.id, "scanlines");
        assert_eq!(addon.manifest.name.as_deref(), Some("CRT Scanlines"));
        assert_eq!(addon.manifest.slots, vec!["page-background"]);
        assert_eq!(addon.manifest.params["opacity"].default, "0.2");
        assert_eq!(
            addon.manifest.meta.unwrap().author.as_deref(),
            Some("Flynn")
        );
        assert!(addon.css.contains("opacity"));
    }

    #[test]
    fn loads_with_default_manifest_when_absent() {
        let tmp = TempDir::new().unwrap();
        write_addon(tmp.path(), "bare", None, ".x { color: red; }");
        let addon = load_from_root(tmp.path(), "bare").unwrap();
        assert!(addon.manifest.name.is_none());
        assert!(addon.manifest.slots.is_empty());
        assert!(addon.css.contains("color"));
    }

    #[test]
    fn missing_style_is_an_error() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir_all(tmp.path().join("nocss")).unwrap();
        assert!(load_from_root(tmp.path(), "nocss").is_err());
    }

    #[test]
    fn unknown_manifest_key_is_rejected() {
        let tmp = TempDir::new().unwrap();
        write_addon(
            tmp.path(),
            "weird",
            Some("name = \"x\"\nbogus = 1\n"),
            ".a {}",
        );
        assert!(
            load_from_root(tmp.path(), "weird").is_err(),
            "deny_unknown_fields must reject"
        );
    }

    #[test]
    fn rejects_path_traversal_ids() {
        let tmp = TempDir::new().unwrap();
        for bad in ["../etc", "a/b", "a\\b", "..", ".hidden", ""] {
            assert!(
                load_from_root(tmp.path(), bad).is_err(),
                "must reject id `{bad}`"
            );
        }
    }

    #[test]
    fn list_installed_enumerates_packages() {
        let tmp = TempDir::new().unwrap();
        write_addon(tmp.path(), "alpha", None, ".a { color: red; }");
        write_addon(
            tmp.path(),
            "beta",
            Some("name = \"Beta\"\n"),
            ".b { color: blue; }",
        );
        // A directory without a style.css is skipped, not an error.
        fs::create_dir_all(tmp.path().join("broken")).unwrap();

        let addons = list_installed(tmp.path());
        let ids: Vec<&str> = addons.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["alpha", "beta"],
            "sorted by id; broken package skipped"
        );
        assert_eq!(addons[1].manifest.name.as_deref(), Some("Beta"));
    }

    #[test]
    fn list_installed_empty_when_root_missing() {
        let tmp = TempDir::new().unwrap();
        assert!(list_installed(&tmp.path().join("does-not-exist")).is_empty());
    }
}
