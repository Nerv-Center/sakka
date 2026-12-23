//! The database rows a graph is loaded from instead of the metadata files.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::content::category::CategoryConfig;
use crate::content::space::SpaceConfig;

/// Pre-loaded space/category metadata from DB.
/// When provided to `load()`, TOML files are not read for metadata.
#[derive(Clone, PartialEq)]
pub struct PreloadedConfig {
    /// Frozen managed sources; listed routes never read mutable filesystem exports.
    pub post_inputs: Option<Arc<crate::content::published_inputs::PublishedInputOverlay>>,
    /// space slug → SpaceConfig
    pub spaces: HashMap<String, SpaceConfig>,
    /// (space slug, category slug) → CategoryConfig
    pub categories: HashMap<(String, String), CategoryConfig>,
    /// theme slug → resolved structural-variant values for that theme (manifest
    /// defaults ⊕ the theme's `"structure"` default-scope override). The
    /// DB-backed build fills this so per-scope structure overrides reach the
    /// rendered site as `<body data-<key>="<value>">`; the file-based build
    /// leaves it empty (structure then resolves to "nothing emitted").
    pub structure_by_theme: HashMap<String, BTreeMap<String, String>>,
}
