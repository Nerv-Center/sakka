use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

use anyhow::{Context, Result, anyhow};
use petgraph::Direction;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;

use chrono::Utc;

use crate::config::SiteConfig;

use super::category::CategoryConfig;
use super::frontmatter::{Frontmatter, parse_frontmatter};

/// Map a space type to its URL prefix segment.
///
/// Blog (default) → `"blogs"`, wiki → `"wikis"`, notes → `"notes"`.
pub fn type_prefix(space_type: &str) -> &'static str {
    match space_type {
        "wiki" => "wikis",
        "notes" => "notes",
        _ => "blogs",
    }
}

/// Returns true if `publish_at` is set to a future date/time.
pub fn is_future_publish_at(fm: &Frontmatter) -> bool {
    match &fm.publish_at {
        Some(s) => chrono::DateTime::parse_from_rfc3339(s)
            .map(|dt| dt > Utc::now())
            .unwrap_or(false),
        None => false,
    }
}
use super::space::SpaceConfig;
mod owned_pages;
mod portals;

// --- Typed handles ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SpaceId(NodeIndex);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CategoryId(NodeIndex);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ContentId(NodeIndex);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SeriesId(NodeIndex);

// --- Node data ---

#[derive(Debug, Clone)]
pub struct SiteData {
    pub config: SiteConfig,
}

#[derive(Debug, Clone)]
pub struct SpaceData {
    pub slug: String,
    pub config: SpaceConfig,
}

#[derive(Debug, Clone)]
pub struct CategoryData {
    pub slug: String,
    pub config: CategoryConfig,
}

#[derive(Debug, Clone)]
pub struct ContentData {
    pub slug: String,
    pub frontmatter: Frontmatter,
    pub typst_body: String,
    pub compiled_html: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SeriesData {
    pub slug: String,
}

// --- Unified node/edge enums ---

#[derive(Debug, Clone)]
pub enum NodeKind {
    Site(SiteData),
    Space(SpaceData),
    Category(CategoryData),
    Content(ContentData),
    Series(SeriesData),
}

#[derive(Debug, Clone, PartialEq)]
pub enum EdgeKind {
    Contains,
    References,
    InSeries { episode: u32 },
}

// --- The graph ---

#[derive(Debug)]
pub struct ContentGraph {
    owned: owned_pages::OwnedContent,
    portals: HashMap<String, crate::page_document::PageDocument>,
    graph: DiGraph<NodeKind, EdgeKind>,
    site: NodeIndex,
    /// slug → ContentId for O(1) wikilink resolution (first match wins).
    slug_index: HashMap<String, ContentId>,
    /// (space NodeIndex, slug) → ContentId for O(1) find_by_slug_in_space.
    space_slug_index: HashMap<(NodeIndex, String), ContentId>,
    /// theme slug → resolved structural-variant values (variant key → value),
    /// the manifest defaults overlaid with this theme's default-scope override.
    /// Empty for the file-based build (no DB → no overrides); see
    /// [`ContentGraph::structure_attrs`] for how it becomes a `<body>` attribute
    /// string.
    structure_by_theme: HashMap<String, BTreeMap<String, String>>,
}

/// Pre-loaded space/category metadata from DB.
/// When provided to `load()`, TOML files are not read for metadata.
pub struct PreloadedConfig {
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

impl ContentGraph {
    /// Load the content graph. Public loads exclude private spaces/posts,
    /// drafts, and future posts; `include_drafts` explicitly enables previews.
    /// If `preloaded` is Some, space/category metadata comes from the DB
    /// instead of _space.toml / _category.toml files.
    pub fn load(
        content_dir: &Path,
        config: SiteConfig,
        include_drafts: bool,
        preloaded: Option<&PreloadedConfig>,
    ) -> Result<Self> {
        let mut graph = DiGraph::new();
        let site = graph.add_node(NodeKind::Site(SiteData {
            config: config.clone(),
        }));

        // Resolved per-theme structure comes from the DB-backed preload; a
        // file-based build has none, so structure attributes resolve to nothing.
        let structure_by_theme = preloaded
            .map(|p| p.structure_by_theme.clone())
            .unwrap_or_default();

        // Path → NodeIndex for ref resolution
        let mut by_path: HashMap<String, NodeIndex> = HashMap::new();
        // Series slug → NodeIndex for deduplication
        let mut series_nodes: HashMap<String, NodeIndex> = HashMap::new();

        if !content_dir.exists() {
            return Ok(ContentGraph {
                owned: Default::default(),
                portals: HashMap::new(),
                graph,
                site,
                slug_index: HashMap::new(),
                space_slug_index: HashMap::new(),
                structure_by_theme,
            });
        }

        // Walk spaces
        let mut space_entries: Vec<_> = std::fs::read_dir(content_dir)
            .with_context(|| {
                format!(
                    "Failed to read content directory: {}",
                    content_dir.display()
                )
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        space_entries.sort_by_key(|e| e.file_name());

        for entry in space_entries {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }

            let slug = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| anyhow!("Invalid space directory name"))?
                .to_string();

            if slug.starts_with('.') {
                continue;
            }

            let space_config: SpaceConfig = if let Some(pre) = preloaded {
                // Use DB-backed config
                pre.spaces
                    .get(&slug)
                    .cloned()
                    .unwrap_or_else(|| SpaceConfig {
                        name: slug.clone(),
                        description: None,
                        theme: None,
                        space_type: "blog".to_string(),
                        layout: None,
                        sections: None,
                        cover: None,
                        cover_focal: None,
                        cover_video: None,
                        theme_card_default: None,
                        card_label: None,
                        accent_color: None,
                        card_source: None,
                        card_animation: None,
                        visibility: "public".to_string(),
                        default_visibility: None,
                        default_license: None,
                        backend_name: None,
                    })
            } else {
                // Fallback: read from TOML file
                let space_config_path = path.join("_space.toml");
                if space_config_path.exists() {
                    let content = std::fs::read_to_string(&space_config_path)?;
                    toml::from_str(&content)?
                } else {
                    SpaceConfig {
                        name: slug.clone(),
                        description: None,
                        theme: None,
                        space_type: "blog".to_string(),
                        layout: None,
                        sections: None,
                        cover: None,
                        cover_focal: None,
                        cover_video: None,
                        theme_card_default: None,
                        card_label: None,
                        accent_color: None,
                        card_source: None,
                        card_animation: None,
                        visibility: "public".to_string(),
                        default_visibility: None,
                        default_license: None,
                        backend_name: None,
                    }
                }
            };

            // Skip private spaces unless include_drafts is set (admin preview)
            if space_config.is_private() && !include_drafts {
                continue;
            }

            let space_idx = graph.add_node(NodeKind::Space(SpaceData {
                slug: slug.clone(),
                config: space_config,
            }));
            graph.add_edge(site, space_idx, EdgeKind::Contains);

            // Walk categories within space
            let mut cat_entries: Vec<_> =
                std::fs::read_dir(&path)?.collect::<std::result::Result<Vec<_>, _>>()?;
            cat_entries.sort_by_key(|e| e.file_name());

            for cat_entry in cat_entries {
                let cat_path = cat_entry.path();
                if !cat_path.is_dir() {
                    continue;
                }

                let cat_slug = cat_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .ok_or_else(|| anyhow!("Invalid category directory name"))?
                    .to_string();

                if cat_slug.starts_with('.') || cat_slug.starts_with('_') {
                    continue;
                }

                let cat_config: CategoryConfig = if let Some(pre) = preloaded {
                    pre.categories
                        .get(&(slug.clone(), cat_slug.clone()))
                        .cloned()
                        .unwrap_or_else(|| CategoryConfig {
                            name: cat_slug.clone(),
                            description: None,
                            icon: None,
                            color: None,
                        })
                } else {
                    let cat_config_path = cat_path.join("_category.toml");
                    if cat_config_path.exists() {
                        let content = std::fs::read_to_string(&cat_config_path)?;
                        toml::from_str(&content)?
                    } else {
                        CategoryConfig {
                            name: cat_slug.clone(),
                            description: None,
                            icon: None,
                            color: None,
                        }
                    }
                };

                let cat_idx = graph.add_node(NodeKind::Category(CategoryData {
                    slug: cat_slug.clone(),
                    config: cat_config,
                }));
                graph.add_edge(space_idx, cat_idx, EdgeKind::Contains);

                // Walk posts within category
                let mut post_entries: Vec<_> =
                    std::fs::read_dir(&cat_path)?.collect::<std::result::Result<Vec<_>, _>>()?;
                post_entries.sort_by_key(|e| e.file_name());

                let mut content_indices = Vec::new();

                for post_entry in post_entries {
                    let post_path = post_entry.path();

                    if post_path.extension().and_then(|e| e.to_str()) != Some("typ") {
                        continue;
                    }

                    let post_slug = post_path
                        .file_stem()
                        .and_then(|n| n.to_str())
                        .ok_or_else(|| anyhow!("Invalid post filename"))?
                        .to_string();

                    let raw = std::fs::read_to_string(&post_path)
                        .with_context(|| format!("Failed to read post: {}", post_path.display()))?;

                    let (frontmatter, typst_body) = parse_frontmatter(&raw).with_context(|| {
                        format!("Failed to parse frontmatter: {}", post_path.display())
                    })?;

                    if !include_drafts && (frontmatter.draft || frontmatter.visibility == "private")
                    {
                        continue;
                    }

                    if !include_drafts && is_future_publish_at(&frontmatter) {
                        continue;
                    }

                    let content_idx = graph.add_node(NodeKind::Content(ContentData {
                        slug: post_slug.clone(),
                        frontmatter: frontmatter.clone(),
                        typst_body,
                        compiled_html: None,
                    }));
                    graph.add_edge(cat_idx, content_idx, EdgeKind::Contains);

                    // Register path for ref resolution
                    let content_path = format!("{}/{}/{}", slug, cat_slug, post_slug);
                    by_path.insert(content_path, content_idx);

                    // Series → Series node
                    if let Some(ref series_slug) = frontmatter.series {
                        let series_idx =
                            *series_nodes.entry(series_slug.clone()).or_insert_with(|| {
                                graph.add_node(NodeKind::Series(SeriesData {
                                    slug: series_slug.clone(),
                                }))
                            });
                        let episode = frontmatter.episode.unwrap_or(0);
                        graph.add_edge(content_idx, series_idx, EdgeKind::InSeries { episode });
                    }

                    content_indices.push(content_idx);
                }
            }
        }

        // Pass 2: Wire cross-references
        let content_nodes: Vec<(NodeIndex, Vec<String>)> = graph
            .node_indices()
            .filter_map(|idx| match &graph[idx] {
                NodeKind::Content(data) if !data.frontmatter.refs.is_empty() => {
                    Some((idx, data.frontmatter.refs.clone()))
                }
                _ => None,
            })
            .collect();

        for (from_idx, refs) in content_nodes {
            for ref_path in refs {
                if let Some(&target_idx) = by_path.get(&ref_path) {
                    graph.add_edge(from_idx, target_idx, EdgeKind::References);
                } else {
                    eprintln!("  warning: ref target not found: {}", ref_path);
                }
            }
        }

        let mut cg = ContentGraph {
            owned: Default::default(),
            portals: HashMap::new(),
            graph,
            site,
            slug_index: HashMap::new(),
            space_slug_index: HashMap::new(),
            structure_by_theme,
        };
        cg.rebuild_slug_indexes();
        if preloaded.is_none() {
            cg.load_portal_exports(content_dir)?;
            cg.load_owned_exports(content_dir)?;
        }
        Ok(cg)
    }

    /// Like [`load`](Self::load), but reuses a cached, fully-built graph while
    /// the files that feed it are unchanged. The home-preview endpoints rebuild
    /// on a per-keystroke debounce; without this, every request re-walks
    /// `content/` and re-reads + frontmatter-parses every `.typ` across every
    /// space — O(posts) disk reads and TOML parses per keystroke. On a cache hit
    /// this collapses to one directory walk + `stat` per input file plus an
    /// `Arc::clone`.
    ///
    /// Self-invalidating: keyed on `content_dir` + `include_drafts`, validated by
    /// [`content_signature`] over every graph input (each `.typ` / `_space.toml`
    /// / `_category.toml` under `content/`, plus the `sakka.toml` / `.secrets.toml`
    /// that `SiteConfig::load` reads — the config is embedded at the graph's Site
    /// node, so a config edit must invalidate too). Any add / remove / edit
    /// rebuilds it; no write-site invalidation hooks to keep in sync. `content_dir`
    /// is derived as `project_dir/content`, matching every caller. The build path
    /// keeps using [`load`](Self::load) (one-shot, always fresh).
    ///
    /// A DB-backed graph (`preloaded = Some`) is **never** cached: DB rows can
    /// change with no file-mtime change, so a file signature can't prove its
    /// freshness. That case falls through to a fresh [`load`](Self::load).
    pub fn load_cached(
        project_dir: &Path,
        config: SiteConfig,
        include_drafts: bool,
        preloaded: Option<&PreloadedConfig>,
    ) -> Result<Arc<Self>> {
        let content_dir = project_dir.join("content");

        // A preloaded graph is built from DB rows, not files — a file signature
        // can't detect DB changes, so never store it in (or serve it from) the
        // file-keyed cache. Load fresh instead.
        if preloaded.is_some() {
            return Ok(Arc::new(Self::load(
                &content_dir,
                config,
                include_drafts,
                preloaded,
            )?));
        }

        let key = format!("{}\0{}", content_dir.display(), include_drafts);
        let sig = content_signature(&content_dir, project_dir);
        if let Some(c) = GRAPH_CACHE.lock().unwrap().get(&key) {
            if c.signature == sig {
                return Ok(Arc::clone(&c.graph));
            }
        }
        let graph = Arc::new(Self::load(&content_dir, config, include_drafts, None)?);
        GRAPH_CACHE.lock().unwrap().insert(
            key,
            CachedGraph {
                signature: sig,
                graph: Arc::clone(&graph),
            },
        );
        Ok(graph)
    }

    /// Rebuild the slug lookup indexes from the current graph structure.
    /// Called after load() and can be called after manual graph mutations in tests.
    pub fn rebuild_slug_indexes(&mut self) {
        self.slug_index.clear();
        self.space_slug_index.clear();

        // Walk Site → Space → Category → Content edges directly to avoid
        // borrowing self through helper methods.
        let space_indices: Vec<NodeIndex> = self
            .graph
            .edges_directed(self.site, Direction::Outgoing)
            .filter(|e| *e.weight() == EdgeKind::Contains)
            .map(|e| e.target())
            .collect();

        for space_idx in space_indices {
            let cat_indices: Vec<NodeIndex> = self
                .graph
                .edges_directed(space_idx, Direction::Outgoing)
                .filter(|e| *e.weight() == EdgeKind::Contains)
                .filter(|e| matches!(&self.graph[e.target()], NodeKind::Category(_)))
                .map(|e| e.target())
                .collect();

            for cat_idx in cat_indices {
                for e in self.graph.edges_directed(cat_idx, Direction::Outgoing) {
                    if *e.weight() != EdgeKind::Contains {
                        continue;
                    }
                    if let NodeKind::Content(data) = &self.graph[e.target()] {
                        let cid = ContentId(e.target());
                        self.slug_index.entry(data.slug.clone()).or_insert(cid);
                        self.space_slug_index
                            .insert((space_idx, data.slug.clone()), cid);
                    }
                }
            }
        }
    }

    // --- Site ---

    pub fn config(&self) -> &SiteConfig {
        match &self.graph[self.site] {
            NodeKind::Site(data) => &data.config,
            _ => unreachable!(),
        }
    }

    // --- Spaces ---

    pub fn spaces(&self) -> Vec<(SpaceId, &SpaceData)> {
        self.graph
            .edges_directed(self.site, Direction::Outgoing)
            .filter(|e| *e.weight() == EdgeKind::Contains)
            .filter_map(|e| match &self.graph[e.target()] {
                NodeKind::Space(data) => Some((SpaceId(e.target()), data)),
                _ => None,
            })
            .collect()
    }

    /// Return only public spaces (excludes unlisted + private).
    /// Used for navigation, directories, and home page listings.
    pub fn public_spaces(&self) -> Vec<(SpaceId, &SpaceData)> {
        self.spaces()
            .into_iter()
            .filter(|(_, data)| data.config.is_public())
            .collect()
    }

    pub fn space(&self, id: SpaceId) -> &SpaceData {
        match &self.graph[id.0] {
            NodeKind::Space(data) => data,
            _ => panic!("SpaceId does not point to a Space node"),
        }
    }

    // --- Categories ---

    pub fn categories_of(&self, space: SpaceId) -> Vec<(CategoryId, &CategoryData)> {
        self.graph
            .edges_directed(space.0, Direction::Outgoing)
            .filter(|e| *e.weight() == EdgeKind::Contains)
            .filter_map(|e| match &self.graph[e.target()] {
                NodeKind::Category(data) => Some((CategoryId(e.target()), data)),
                _ => None,
            })
            .collect()
    }

    pub fn category(&self, id: CategoryId) -> &CategoryData {
        match &self.graph[id.0] {
            NodeKind::Category(data) => data,
            _ => panic!("CategoryId does not point to a Category node"),
        }
    }

    // --- Content ---

    pub fn contents_of(&self, category: CategoryId) -> Vec<(ContentId, &ContentData)> {
        let mut contents: Vec<(ContentId, &ContentData)> = self
            .graph
            .edges_directed(category.0, Direction::Outgoing)
            .filter(|e| *e.weight() == EdgeKind::Contains)
            .filter_map(|e| match &self.graph[e.target()] {
                NodeKind::Content(data) => Some((ContentId(e.target()), data)),
                _ => None,
            })
            .collect();
        // Sort by date descending (matches previous SiteTree behavior)
        contents.sort_by_cached_key(|(_, data)| {
            std::cmp::Reverse(crate::publication_date::sort_key(&data.frontmatter.date))
        });
        contents
    }

    pub fn content(&self, id: ContentId) -> &ContentData {
        match &self.graph[id.0] {
            NodeKind::Content(data) => data,
            _ => panic!("ContentId does not point to a Content node"),
        }
    }

    pub fn all_content(&self) -> Vec<(ContentId, SpaceId, CategoryId)> {
        let mut result = Vec::new();
        for (sub_id, _) in self.spaces() {
            for (cat_id, _) in self.categories_of(sub_id) {
                for (content_id, _) in self.contents_of(cat_id) {
                    result.push((content_id, sub_id, cat_id));
                }
            }
        }
        result
    }

    /// Returns all content in a space whose `parent_slug` field matches the given slug.
    /// Pass `None` to get root-level pages (no parent set).
    /// Results are sorted alphabetically by title.
    pub fn children_of(
        &self,
        space: SpaceId,
        parent_slug: Option<&str>,
    ) -> Vec<(ContentId, &ContentData)> {
        let mut result = Vec::new();
        for (cat_id, _) in self.categories_of(space) {
            for e in self.graph.edges_directed(cat_id.0, Direction::Outgoing) {
                if *e.weight() != EdgeKind::Contains {
                    continue;
                }
                if let NodeKind::Content(data) = &self.graph[e.target()]
                    && data.frontmatter.parent_slug.as_deref() == parent_slug
                {
                    result.push((ContentId(e.target()), data));
                }
            }
        }
        result.sort_by(|a, b| a.1.frontmatter.title.cmp(&b.1.frontmatter.title));
        result
    }

    // --- Ancestry ---

    pub fn parent_category(&self, content: ContentId) -> (CategoryId, &CategoryData) {
        for e in self.graph.edges_directed(content.0, Direction::Incoming) {
            if *e.weight() == EdgeKind::Contains
                && let NodeKind::Category(data) = &self.graph[e.source()]
            {
                return (CategoryId(e.source()), data);
            }
        }
        panic!("Content node has no parent category");
    }

    pub fn parent_space_of_category(&self, category: CategoryId) -> (SpaceId, &SpaceData) {
        for e in self.graph.edges_directed(category.0, Direction::Incoming) {
            if *e.weight() == EdgeKind::Contains
                && let NodeKind::Space(data) = &self.graph[e.source()]
            {
                return (SpaceId(e.source()), data);
            }
        }
        panic!("Category node has no parent space");
    }

    pub fn parent_space_of_content(&self, content: ContentId) -> (SpaceId, &SpaceData) {
        let (cat_id, _) = self.parent_category(content);
        self.parent_space_of_category(cat_id)
    }

    /// Find content by slug within a space. O(1) HashMap lookup.
    pub fn find_by_slug_in_space(&self, space: SpaceId, slug: &str) -> Option<ContentId> {
        self.space_slug_index
            .get(&(space.0, slug.to_string()))
            .copied()
    }

    /// Resolve a `[[slug]]` wikilink to a ContentId. O(1) HashMap lookup.
    pub fn resolve_wikilink(&self, slug: &str) -> Option<ContentId> {
        self.slug_index.get(slug).copied()
    }

    // --- Cache key / URL ---

    pub fn cache_key(&self, content: ContentId) -> String {
        let (cat_id, cat) = self.parent_category(content);
        let (_, sub) = self.parent_space_of_category(cat_id);
        let c = self.content(content);
        let prefix = type_prefix(&sub.config.space_type);
        format!("{}/{}/{}/{}", prefix, sub.slug, cat.slug, c.slug)
    }

    pub fn url_path(&self, content: ContentId, base_url: &str) -> String {
        let (cat_id, cat) = self.parent_category(content);
        let (_, sub) = self.parent_space_of_category(cat_id);
        let c = self.content(content);
        let prefix = type_prefix(&sub.config.space_type);
        format!(
            "{}/{}/{}/{}/{}/",
            base_url, prefix, sub.slug, cat.slug, c.slug
        )
    }

    // --- Tags ---

    pub fn tags_for_space(
        &self,
        space: SpaceId,
    ) -> BTreeMap<String, Vec<(ContentId, &ContentData)>> {
        let mut tags: BTreeMap<String, Vec<(ContentId, &ContentData)>> = BTreeMap::new();

        for (cat_id, _) in self.categories_of(space) {
            for (content_id, content) in self.contents_of(cat_id) {
                // Skip unlisted posts so they don't generate tag index entries
                if content.frontmatter.visibility != "public" {
                    continue;
                }
                for tag in &content.frontmatter.tags {
                    tags.entry(tag.clone())
                        .or_default()
                        .push((content_id, content));
                }
            }
        }

        tags
    }

    // --- Mutation ---

    pub fn set_compiled_html(&mut self, id: ContentId, html: String) {
        match &mut self.graph[id.0] {
            NodeKind::Content(data) => data.compiled_html = Some(html),
            _ => panic!("ContentId does not point to a Content node"),
        }
    }

    /// Add a References edge between two content nodes (idempotent).
    pub fn add_reference(&mut self, from: ContentId, to: ContentId) {
        // Avoid duplicate edges
        if !self
            .graph
            .edges_directed(from.0, Direction::Outgoing)
            .any(|e| *e.weight() == EdgeKind::References && e.target() == to.0)
        {
            self.graph.add_edge(from.0, to.0, EdgeKind::References);
        }
    }

    // --- Themes ---

    pub fn unique_themes(&self) -> Vec<&str> {
        let mut set = HashSet::new();
        set.insert(self.config().theme());
        set.insert(self.config().home_theme());
        for (_, sub) in self.spaces() {
            if let Some(ref theme) = sub.config.theme {
                set.insert(theme.as_str());
            }
        }
        set.into_iter().collect()
    }

    /// Clear any homepage or space theme assignment that names an `excluded`
    /// theme back to `None`, so [`SiteConfig::home_theme`]'s and
    /// [`SpaceConfig`]-consuming code's existing "no override → site default"
    /// fallback resolves the scope onto the default theme instead of a theme
    /// that isn't in the loaded [`TemplateEngine`].
    ///
    /// [`SiteConfig`]'s own top-level `default_theme` is never touched here —
    /// by construction it can't be in `excluded`: a build fails fast instead
    /// (see `TemplateEngine::load_lenient`'s default-theme handling), since
    /// there would be nothing left to fall back to.
    ///
    /// Shared by two callers with the same "content assigned to an
    /// unavailable theme falls back to the default theme" contract: the
    /// build excluding a theme whose templates failed to parse, and a
    /// dangling `theme_assignments` row resolved before this graph was even
    /// built (that caller passes a single-element slice).
    ///
    /// [`SiteConfig::home_theme`]: crate::config::SiteConfig::home_theme
    /// [`SpaceConfig`]: super::space::SpaceConfig
    /// [`TemplateEngine`]: crate::render::templates::TemplateEngine
    pub fn clear_unavailable_themes(&mut self, excluded: &[String]) {
        if excluded.is_empty() {
            return;
        }
        let is_excluded = |t: &str| excluded.iter().any(|e| e == t);

        if let NodeKind::Site(data) = &mut self.graph[self.site]
            && data
                .config
                .homepage_theme
                .as_deref()
                .is_some_and(is_excluded)
        {
            data.config.homepage_theme = None;
        }

        let space_indices: Vec<NodeIndex> = self
            .graph
            .edges_directed(self.site, Direction::Outgoing)
            .filter(|e| *e.weight() == EdgeKind::Contains)
            .map(|e| e.target())
            .collect();
        for idx in space_indices {
            if let NodeKind::Space(data) = &mut self.graph[idx]
                && data.config.theme.as_deref().is_some_and(is_excluded)
            {
                data.config.theme = None;
            }
        }
    }

    /// The resolved structural-variant values for `theme`, rendered as a
    /// leading-space-prefixed `<body>` attribute string, e.g.
    /// ` data-chrome="on" data-prompts="off"`. Returns `""` when the theme
    /// declares no structure or wasn't resolved (the file-based build, or a
    /// theme with an empty manifest) so the body tag is unchanged.
    ///
    /// Values come from the whitelisted variant set (on/off or a declared
    /// option) the structure endpoint validates before persisting. But the
    /// vocabulary ultimately originates from a theme's manifest, which may be an
    /// untrusted import, and this string is emitted with `| safe` into the
    /// `<body>` tag — so as defence in depth the value is attribute-escaped and
    /// the key restricted to an identifier charset (a key with any other byte is
    /// skipped rather than emitted). Keys iterate in `BTreeMap` order for a
    /// stable, deterministic attribute string.
    pub fn structure_attrs(&self, theme: &str) -> String {
        let Some(values) = self.structure_by_theme.get(theme) else {
            return String::new();
        };
        let mut out = String::new();
        for (key, value) in values {
            if key.is_empty()
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                continue;
            }
            let value = value
                .replace('&', "&amp;")
                .replace('"', "&quot;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            out.push_str(&format!(" data-{key}=\"{value}\""));
        }
        out
    }

    // --- Post counts ---

    pub fn post_count_for_space(&self, space: SpaceId) -> usize {
        self.categories_of(space)
            .iter()
            .map(|(cat_id, _)| self.post_count_for_category(*cat_id))
            .sum()
    }

    pub fn post_count_for_category(&self, category: CategoryId) -> usize {
        self.contents_of(category).len()
    }

    // --- Graph-powered queries ---

    pub fn backlinks_to(&self, content: ContentId) -> Vec<(ContentId, &ContentData)> {
        self.graph
            .edges_directed(content.0, Direction::Incoming)
            .filter(|e| *e.weight() == EdgeKind::References)
            .filter_map(|e| match &self.graph[e.source()] {
                NodeKind::Content(data) => Some((ContentId(e.source()), data)),
                _ => None,
            })
            .collect()
    }

    pub fn series_of(&self, content: ContentId) -> Option<(SeriesId, &SeriesData, u32)> {
        for e in self.graph.edges_directed(content.0, Direction::Outgoing) {
            if let EdgeKind::InSeries { episode } = e.weight()
                && let NodeKind::Series(data) = &self.graph[e.target()]
            {
                return Some((SeriesId(e.target()), data, *episode));
            }
        }
        None
    }

    pub fn series_episodes(&self, series: SeriesId) -> Vec<(ContentId, &ContentData, u32)> {
        let mut episodes: Vec<(ContentId, &ContentData, u32)> = self
            .graph
            .edges_directed(series.0, Direction::Incoming)
            .filter_map(|e| {
                if let EdgeKind::InSeries { episode } = e.weight()
                    && let NodeKind::Content(data) = &self.graph[e.source()]
                {
                    return Some((ContentId(e.source()), data, *episode));
                }
                None
            })
            .collect();
        episodes.sort_by_key(|(_, _, ep)| *ep);
        episodes
    }
}

// ── Content-graph load cache (home-preview hot path) ────────────────────────

/// One cached, fully-built content graph plus the signature it was valid for.
struct CachedGraph {
    signature: u64,
    graph: Arc<ContentGraph>,
}

/// Cache of built graphs for [`ContentGraph::load_cached`], keyed by
/// `content_dir` + `include_drafts` so distinct sites (or test temp dirs) and
/// the drafts / no-drafts views never collide.
static GRAPH_CACHE: LazyLock<Mutex<HashMap<String, CachedGraph>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Extract `(mtime_nanos, size)` from already-fetched metadata. Size is folded
/// in alongside mtime so a same-timestamp edit (coarse mtime granularity) is
/// still detected — mirrors `template_signature`.
fn stat_tuple(m: &std::fs::Metadata) -> (u64, u64) {
    let mtime = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    (mtime, m.len())
}

/// `(mtime_nanos, size)` for a file by path, or `(0, 0)` if it can't be stat'd.
/// Used for the handful of config files; the content walk uses the cheaper
/// [`std::fs::DirEntry::metadata`] instead (see [`collect_graph_inputs`]).
fn file_stat(path: &Path) -> (u64, u64) {
    std::fs::metadata(path)
        .map(|m| stat_tuple(&m))
        .unwrap_or((0, 0))
}

/// True for the files [`ContentGraph::load`] actually reads under `content/`:
/// post bodies (`.typ`) and the per-space / per-category metadata TOMLs.
fn is_graph_input(path: &Path) -> bool {
    if path
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        == Some("_pages")
        && path.extension().and_then(|n| n.to_str()) == Some("json")
    {
        return true;
    }
    if path.extension().and_then(|e| e.to_str()) == Some("typ") {
        return true;
    }
    matches!(
        path.file_name().and_then(|n| n.to_str()),
        Some("_space.toml")
            | Some("_category.toml")
            | Some("_portal.json")
            | Some("_navigation.json")
    )
}

/// Collect `(rel_path, mtime, size)` for every graph-input file under `dir`,
/// recursing into subdirectories. `root` anchors the relative path so the
/// signature is independent of the absolute prefix.
fn collect_graph_inputs(root: &Path, dir: &Path, entries: &mut Vec<(String, u64, u64)>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        // `file_type()` and `metadata()` on a DirEntry are served from the
        // directory scan on Windows (and cheap on Unix), so this walks + stats
        // every input with no per-file open. Using `path.is_dir()` +
        // `fs::metadata(path)` here would re-open each file twice — which, at
        // hundreds of posts recomputed on every preview, made the signature
        // cost more than the full rebuild it was meant to skip.
        let Ok(ft) = entry.file_type() else { continue };
        let path = entry.path();
        if ft.is_dir() {
            collect_graph_inputs(root, &path, entries);
        } else if is_graph_input(&path) {
            let (mtime, size) = entry.metadata().map(|m| stat_tuple(&m)).unwrap_or((0, 0));
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            entries.push((rel, mtime, size));
        }
    }
}

/// A signature over every input to [`ContentGraph::load`]: each `.typ`,
/// `_space.toml`, and `_category.toml` under `content_dir` (relative path +
/// mtime + size), plus the config files `SiteConfig::load` reads (`sakka.toml`
/// and its `.secrets.toml` overlay under `project_dir`). The config is embedded
/// at the graph's Site node, so a config edit must invalidate too. Any add /
/// remove / edit of any of these changes the hash, so a cached graph is reused
/// only while all of its inputs are untouched. Walking + statting is far cheaper
/// than re-reading and re-parsing every post, which is the cost this avoids on a
/// cache hit.
fn content_signature(content_dir: &Path, project_dir: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut entries: Vec<(String, u64, u64)> = Vec::new();

    collect_graph_inputs(content_dir, content_dir, &mut entries);

    // SiteConfig::load reads sakka.toml and overlays .secrets.toml onto it; fold
    // both in. Their bare names never collide with content entries (whose rel
    // paths always carry a directory prefix).
    for name in ["sakka.toml", ".secrets.toml"] {
        let path = project_dir.join(name);
        if path.exists() {
            let (mtime, size) = file_stat(&path);
            entries.push((name.to_string(), mtime, size));
        }
    }

    // Deterministic regardless of directory-walk order.
    entries.sort();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    entries.hash(&mut hasher);
    hasher.finish()
}

/// Re-export the shared graph fixture so render tests in sibling modules can
/// build a representative content graph without duplicating it.
#[cfg(test)]
pub(crate) use tests::build_test_graph;
#[cfg(test)]
pub(crate) use tests::build_visibility_test_graph;

#[cfg(test)]
mod tests;
