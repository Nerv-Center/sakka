//! The database rows a graph is loaded from instead of the metadata files.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::content::category::CategoryConfig;
use crate::content::refused_schedules::RefusedSchedules;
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
    /// Posts whose publication time does not publish them. A public load leaves
    /// one out while its source has that time.
    pub refused_schedules: RefusedSchedules,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SiteConfig;
    use crate::content::graph::ContentGraph;
    use crate::content::published_inputs::PostLocation;

    /// A refused post stays out while its file has the refused time. A post that
    /// was published or given another time, or is previewed, is not affected.
    #[test]
    fn a_public_load_leaves_out_refused_posts() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("sakka.toml"),
            "title = \"Test\"\nbase_url = \"\"\n",
        )
        .unwrap();
        let category = tmp.path().join("content/desk/general");
        std::fs::create_dir_all(&category).unwrap();
        for (slug, extra) in [
            ("due", "publish_at = \"2020-01-01T00:00:00Z\"\n"),
            ("published", ""),
            ("other", "publish_at = \"2020-01-01T00:00:00Z\"\n"),
            ("moved", "publish_at = \"2020-01-02T00:00:00Z\"\n"),
        ] {
            std::fs::write(
                category.join(format!("{slug}.typ")),
                format!("---\ntitle = \"{slug}\"\ndate = \"2026-01-01\"\n{extra}---\nBody"),
            )
            .unwrap();
        }
        let refused = |slug: &str| {
            let post = PostLocation {
                space: "desk".into(),
                category: "general".into(),
                slug: slug.into(),
            };
            (post, "2020-01-01T00:00:00Z".to_owned())
        };
        let preloaded = PreloadedConfig {
            spaces: HashMap::from([("desk".into(), toml::from_str("name = \"Desk\"").unwrap())]),
            categories: HashMap::new(),
            structure_by_theme: HashMap::new(),
            refused_schedules: ["due", "published", "moved"]
                .map(refused)
                .into_iter()
                .collect(),
            post_inputs: None,
        };
        let load = |drafts| {
            let config = SiteConfig::load(tmp.path()).unwrap();
            let content = tmp.path().join("content");
            let graph = ContentGraph::load(&content, config, drafts, Some(&preloaded)).unwrap();
            let mut urls: Vec<String> = graph
                .all_content()
                .into_iter()
                .map(|(id, _, _)| graph.url_path(id, ""))
                .collect();
            urls.sort();
            urls
        };
        let (due, moved, other, published) = (
            "/blogs/desk/general/due/",
            "/blogs/desk/general/moved/",
            "/blogs/desk/general/other/",
            "/blogs/desk/general/published/",
        );
        assert_eq!(load(false), [moved, other, published]);
        assert_eq!(load(true), [due, moved, other, published]);
    }
}
