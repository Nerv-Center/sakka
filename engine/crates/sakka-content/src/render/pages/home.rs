//! Home-page section resolution and rendering.
use super::*;

/// The hero feed for the HOME, by source. Visibility-safe by construction: it
/// projects ONLY the home's already-computed public-post and public-space lists
/// (`all_public_posts` / `build_spaces_list`, each walked once per render in
/// [`render_home`]) — a private/unlisted blog and a draft/private post can never
/// surface here.
pub(super) fn home_hero_feed(
    graph: &ContentGraph,
    all_posts: &[ContentId],
    spaces_list: &[SpaceView],
    source: &str,
    limit: usize,
) -> Vec<FeaturedItem> {
    match source {
        "spaces" => spaces_list
            .iter()
            .take(limit)
            .map(featured_from_space)
            .collect(),
        "recent" => all_posts
            .iter()
            .take(limit)
            .map(|&cid| featured_from_post(&post_view_from_content(graph, cid)))
            .collect(),
        _ => Vec::new(),
    }
}

/// Find a post by its full slug path: "space_slug/category_slug/post_slug".
pub(super) fn find_post_by_path(graph: &ContentGraph, path: &str) -> Option<ContentId> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 3 {
        return None;
    }
    let (space_slug, cat_slug, post_slug) = (parts[0], parts[1], parts[2]);
    // Find space by slug (few spaces, linear scan is fine)
    let (space_id, _) = graph
        .spaces()
        .into_iter()
        .find(|(_, s)| s.slug == space_slug)?;
    // O(1) slug lookup within the space
    let cid = graph.find_by_slug_in_space(space_id, post_slug)?;
    // Verify the post is in the expected category
    let (_, cat) = graph.parent_category(cid);
    if cat.slug == cat_slug {
        Some(cid)
    } else {
        None
    }
}

pub(super) fn build_spaces_list(graph: &ContentGraph) -> Vec<SpaceView> {
    graph
        .public_spaces()
        .iter()
        .map(|(sub_id, data)| {
            let prefix = type_prefix(&data.config.space_type);
            let base_path = format!("/{}/{}", prefix, data.slug);
            SpaceView {
                name: data.config.name.clone(),
                base_path: base_path.clone(),
                slug: data.slug.clone(),
                description: data.config.description.clone().unwrap_or_default(),
                post_count: graph.post_count_for_space(*sub_id),
                space_type: data.config.space_type.clone(),
                latest_post: latest_post_preview(graph, *sub_id),
                cover: data.config.cover.clone().unwrap_or_default(),
                cover_video: data.config.cover_video.clone().unwrap_or_default(),
                cover_focal: data.config.cover_focal.clone().unwrap_or_default(),
                theme: data.config.theme.clone().unwrap_or_default(),
                card_label: data.config.card_label.clone().unwrap_or_default(),
                accent_color: data.config.accent_color.clone().unwrap_or_default(),
                card_visual: resolve_card_visual(&data.config, &base_path),
            }
        })
        .collect()
}

/// Validate a home section's `layout` against the fixed preset set. Unknown or
/// absent → "cards" (the default grid), so a junk value can never leak into the
/// `data-layout` attribute or change an existing homepage.
pub(super) fn resolve_home_layout(sec: &serde_json::Value) -> String {
    sec.get("layout")
        .and_then(|v| v.as_str())
        .filter(|s| matches!(*s, "cards" | "magazine" | "masonry" | "list" | "broadsheet"))
        .unwrap_or("cards")
        .to_string()
}

pub(super) fn resolve_home_sections(
    graph: &ContentGraph,
    sections_json: &str,
    themes_dir: &Path,
    theme: &str,
    all_posts: &[ContentId],
    spaces_list: &[SpaceView],
) -> Vec<HomeSectionView> {
    let sections: Vec<serde_json::Value> = serde_json::from_str(sections_json)
        .unwrap_or_else(|_| vec![serde_json::json!({"type": "spaces"})]);

    let hero_catalog = build_hero_catalog(themes_dir, theme);

    sections
        .into_iter()
        .filter_map(|sec| {
            let section_type = sec.get("type")?.as_str()?.to_string();
            // Common layout props available on all section types
            let bg_color = sec
                .get("bg_color")
                .and_then(|v| v.as_str())
                .map(String::from);
            let full_bleed = sec
                .get("full_bleed")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let sticky = sec.get("sticky").and_then(|v| v.as_bool()).unwrap_or(false);
            let sticky_height = sec
                .get("sticky_height")
                .and_then(|v| v.as_str())
                .map(String::from);
            match section_type.as_str() {
                "hero" => {
                    let requested = sec.get("hero_style").and_then(|v| v.as_str()).unwrap_or("");
                    let (style, mode, _slots) = match resolve_hero(requested, &hero_catalog) {
                        Some((s, m, sl)) => (Some(s), Some(m), sl),
                        None => (None, None, vec![]),
                    };
                    let source = sec
                        .get("source")
                        .and_then(|v| v.as_str())
                        .unwrap_or("spaces");
                    let limit = sec.get("limit").and_then(|v| v.as_u64()).unwrap_or(5) as usize;
                    let items = home_hero_feed(graph, all_posts, spaces_list, source, limit);
                    let mut props: HashMap<String, serde_json::Value> = sec
                        .as_object()
                        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                        .unwrap_or_default();
                    normalize_hero_image_prop(&mut props);
                    Some(HomeSectionView {
                        section_type,
                        title: None,
                        subtitle: None,
                        cta_text: None,
                        cta_url: None,
                        bg_image: None,
                        bg_color,
                        full_bleed,
                        sticky,
                        sticky_height: sticky_height.clone(),
                        body: None,
                        posts: vec![],
                        spaces: vec![],
                        card_style: String::new(),
                        layout: String::new(),
                        style,
                        mode,
                        props,
                        items,
                        posts_source: None,
                    })
                }
                "posts" | "recent_posts" | "featured_posts" => {
                    // Effective source: the "posts" type carries an explicit
                    // `source` field (clamped to "recent"/"featured", default
                    // "recent" — mirrors resolve_home_layout's
                    // clamp-unknown-to-a-safe-default philosophy); the two
                    // legacy type names each imply their own source and
                    // ignore any stray `source` key.
                    let effective_source = match section_type.as_str() {
                        "featured_posts" => "featured",
                        "recent_posts" => "recent",
                        _ => match sec.get("source").and_then(|v| v.as_str()) {
                            Some("featured") => "featured",
                            _ => "recent",
                        },
                    };

                    let posts: Vec<PostCard> = if effective_source == "featured" {
                        let slugs: Vec<&str> = sec
                            .get("slugs")
                            .and_then(|v| v.as_array())
                            .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
                            .unwrap_or_default();

                        slugs
                            .iter()
                            .filter_map(|slug| find_post_by_path(graph, slug))
                            .map(|cid| post_card(graph, cid))
                            .collect()
                    } else {
                        let count = sec.get("count").and_then(|v| v.as_u64()).unwrap_or(6) as usize;
                        let space_filter = sec.get("space").and_then(|v| v.as_str());

                        all_posts
                            .iter()
                            .filter(|&&cid| {
                                if let Some(slug) = space_filter {
                                    let (cat_id, _) = graph.parent_category(cid);
                                    let (_, space) = graph.parent_space_of_category(cat_id);
                                    space.slug == slug
                                } else {
                                    true
                                }
                            })
                            .take(count)
                            .map(|&cid| post_card(graph, cid))
                            .collect()
                    };

                    Some(HomeSectionView {
                        section_type,
                        // Now flows for both sources — previously only
                        // featured_posts read it, recent_posts hardcoded None.
                        title: sec.get("title").and_then(|v| v.as_str()).map(String::from),
                        subtitle: None,
                        cta_text: None,
                        cta_url: None,
                        bg_image: None,
                        bg_color,
                        full_bleed,
                        sticky,
                        sticky_height: sticky_height.clone(),

                        body: None,
                        posts,
                        spaces: vec![],
                        card_style: String::new(),
                        layout: resolve_home_layout(&sec),
                        style: None,
                        mode: None,
                        props: HashMap::new(),
                        items: vec![],
                        posts_source: Some(effective_source.to_string()),
                    })
                }
                "spaces" => Some(HomeSectionView {
                    section_type,
                    title: None,
                    subtitle: None,
                    cta_text: None,
                    cta_url: None,
                    bg_image: None,
                    bg_color,
                    full_bleed,
                    sticky,
                    sticky_height: sticky_height.clone(),
                    body: None,
                    posts: vec![],
                    spaces: spaces_list.to_vec(),
                    // Pass the chosen style straight through: the [cards.*]
                    // catalog is the single source of truth, and home_spaces.html
                    // resolves card_style against it — applying the gallery->glass
                    // legacy alias and clamping an unknown key (or junk) to the
                    // theme default. Pre-filtering here against a hardcoded list
                    // only drops catalog styles the list never enumerated (glass,
                    // dominant) before the template can resolve them.
                    card_style: sec
                        .get("card_style")
                        .and_then(|v| v.as_str())
                        .unwrap_or("standard")
                        .to_string(),
                    layout: resolve_home_layout(&sec),
                    style: None,
                    mode: None,
                    props: HashMap::new(),
                    items: vec![],
                    posts_source: None,
                }),
                "text" => Some(HomeSectionView {
                    section_type,
                    title: sec.get("title").and_then(|v| v.as_str()).map(String::from),
                    subtitle: None,
                    cta_text: None,
                    cta_url: None,
                    bg_image: None,
                    bg_color,
                    full_bleed,
                    sticky,
                    sticky_height,
                    body: sec.get("body").and_then(|v| v.as_str()).map(String::from),
                    posts: vec![],
                    spaces: vec![],
                    card_style: String::new(),
                    layout: String::new(),
                    style: None,
                    mode: None,
                    props: HashMap::new(),
                    items: vec![],
                    posts_source: None,
                }),
                _ => None,
            }
        })
        .collect()
}

/// Chrome fields from the home portal editor that the user has not yet saved.
/// Passed to [`render_home_preview`] to override the saved site settings for
/// the duration of a single preview render.
#[derive(serde::Deserialize, Default)]
pub struct PreviewChrome {
    pub nav_links: Vec<crate::config::NavLink>,
    pub footer_text: String,
    pub logo_url: String,
    pub logo_position: String,
    pub logo_size: String,
    pub show_title: bool,
}

/// Shared body for [`render_home`] and its previews.
///
/// When `chrome` is `Some`, the six editable site-chrome fields are overridden
/// with the editor's unsaved values (the rest of `SiteView` — title, base_url,
/// license — stays as the saved site identity).
///
/// When `mode` is `Some`, a `data-theme`-forcing `<script>` is appended before
/// `</body>` so the admin's chosen light/dark preference wins over any stored
/// visitor preference.
///
/// When `preview` is true, controls that only work on the published site, such
/// as the new-post button, are left out.
pub(super) fn render_home_inner(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    themes_dir: &Path,
    sections_json: &str,
    chrome: Option<&PreviewChrome>,
    mode: Option<&str>,
    preview: bool,
) -> Result<String> {
    let theme = graph.config().home_theme();
    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, "homepage");
    ctx.insert("editor_preview", &preview);
    // Override the chrome fields with the editor's UNSAVED values (the rest of
    // SiteView — title/base_url/license — stays as the saved site identity).
    if let Some(chrome) = chrome {
        let mut site = SiteView::from_graph(graph);
        site.nav_links = chrome.nav_links.clone();
        site.footer_text = chrome.footer_text.clone();
        site.logo_url = chrome.logo_url.clone();
        site.logo_position = chrome.logo_position.clone();
        site.logo_size = chrome.logo_size.clone();
        site.show_title = chrome.show_title;
        ctx.insert("site", &site);
    }
    insert_nav(&mut ctx, graph);

    // Compute the public-post + public-space lists ONCE, then thread them through
    // section resolution (the hero feed + the spaces/recent sections) and reuse
    // for the back-compat `spaces` context — avoids re-walking the graph per use.
    let all_posts = all_public_posts(graph);
    let spaces_list = build_spaces_list(graph);
    let sections = resolve_home_sections(
        graph,
        sections_json,
        themes_dir,
        theme,
        &all_posts,
        &spaces_list,
    );
    ctx.insert("sections", &sections);
    // Backward compat: also pass spaces directly for themes that don't use sections
    ctx.insert("spaces", &spaces_list);
    // Per-theme card data — the generic hub-card partial reads card_specs[theme]
    // so the identity-card dispatch carries no theme-name branches.
    ctx.insert("card_specs", &build_card_specs(themes_dir, graph));
    // Named CardSpec catalog — the home grid's uniform-style section reads
    // catalog[section.card_style] to render every un-themed space.
    ctx.insert("catalog", &build_card_catalog(themes_dir, theme));
    // The cascade root: a section with no card_style falls back to the theme's
    // declared default (home_spaces resolves it).
    ctx.insert(
        "card_style_default",
        &theme_default_card_style(themes_dir, theme),
    );
    // The shared hero partial reads `space.name` (brand) + `categories` (band nav).
    // The home has neither, so provide the site as the brand and no category nav.
    ctx.insert(
        "space",
        &serde_json::json!({ "name": graph.config().title, "base_path": "" }),
    );
    ctx.insert("categories", &Vec::<serde_json::Value>::new());

    let html = engine.render(theme, "home.html", &ctx)?;
    // Force the admin's mode: append a script (runs after the theme's theme-init,
    // so it wins over any stored visitor preference) right before </body>.
    if let Some(mode) = mode {
        let m = if mode == "dark" { "dark" } else { "light" };
        let force = format!(
            "<script>document.documentElement.setAttribute('data-theme',{:?})</script>",
            m
        );
        Ok(html.replacen("</body>", &format!("{force}</body>"), 1))
    } else {
        Ok(html)
    }
}

/// Render the full home page from unsaved sections + chrome, forced into `mode`
/// ("light"|"dark"). Mirrors `render_home` but overrides the `site` chrome
/// fields and appends a script that forces `data-theme` after theme-init.
pub fn render_home_preview(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    themes_dir: &Path,
    sections_json: &str,
    chrome: &PreviewChrome,
    mode: &str,
) -> Result<String> {
    render_home_inner(
        engine,
        graph,
        themes_dir,
        sections_json,
        Some(chrome),
        Some(mode),
        true,
    )
}

/// Render the home page from unsaved sections with the saved chrome, for the
/// server-side Portal preview. Mirrors `render_home` minus the controls that
/// only work on the published site.
pub fn render_home_sections_preview(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    themes_dir: &Path,
    sections_json: &str,
) -> Result<String> {
    render_home_inner(engine, graph, themes_dir, sections_json, None, None, true)
}

/// Render the homepage. Always the production `home.html` template — the
/// Portal previews render through the same body so a preview is exactly what
/// visitors see.
pub fn render_home(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    themes_dir: &Path,
    sections_json: &str,
) -> Result<String> {
    render_home_inner(engine, graph, themes_dir, sections_json, None, None, false)
}

/// Convert toml::Value props to serde_json::Value for Tera context.
pub(super) fn toml_props_to_json(
    props: &HashMap<String, toml::Value>,
) -> HashMap<String, serde_json::Value> {
    props
        .iter()
        .filter_map(|(k, v)| serde_json::to_value(v).ok().map(|jv| (k.clone(), jv)))
        .collect()
}

/// Resolve a post-section's display style against the theme's `[sections.*]`
/// catalog. A `posts` section takes its arrangement straight from the
/// `section_style` prop (any catalog style — a built-in or an authored one). A
/// legacy `post_<arr>` section maps to the matching built-in `[sections.<arr>]`
/// with **no data migration**, unless a `section_style` prop overrides it.
/// `masthead` has no style (it keeps its bespoke banner). An unknown or missing
/// style falls back to `grid`, then to any available style, so a renamed style
/// never blanks a section. Returns `(style_key, item_slots)`, or `None` for
/// masthead / an empty catalog.
///
/// Resolves the *skin* only; the post *count* comes from [`section_post_demand`]
/// (`limit` or all for a `posts` section). The feature/sidebar split of hero/lead
/// is pure CSS (`:first-child`), so the count is simply how many posts to show.
pub(super) fn resolve_section_style(
    section_type: &str,
    props: &HashMap<String, toml::Value>,
    catalog: &BTreeMap<String, SectionSpec>,
) -> Option<(String, Vec<SectionSlot>)> {
    if section_type == "masthead" {
        return None;
    }
    let requested = props
        .get("section_style")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| section_type.strip_prefix("post_").map(str::to_string))
        .unwrap_or_else(|| section_type.to_string());
    let key = if catalog.contains_key(&requested) {
        requested
    } else if catalog.contains_key("grid") {
        "grid".to_string()
    } else {
        catalog.keys().next().cloned()?
    };
    let slots = catalog
        .get(&key)
        .map(|s| s.slots.clone())
        .unwrap_or_default();
    Some((key, slots))
}

/// Resolve a hero section's inner style against the `[heroes.*]` catalog. Returns
/// `(style_key, mode, slots)`. An unknown/missing `hero_style` falls back to any
/// available hero, so a renamed style never blanks the hero. `None` only when the
/// catalog is empty. Takes the requested key (the caller extracts it from toml or
/// JSON props) so it serves both the space and the home.
pub(super) fn resolve_hero(
    requested: &str,
    catalog: &BTreeMap<String, crate::render::manifest::HeroSpec>,
) -> Option<(String, String, Vec<SectionSlot>)> {
    let key = if !requested.is_empty() && catalog.contains_key(requested) {
        requested.to_string()
    } else {
        catalog.keys().next().cloned()?
    };
    let spec = catalog.get(&key)?;
    let mode = spec.mode.as_str().to_string();
    Some((key, mode, spec.slots.clone()))
}

/// Allocate posts across sections from a shared pool.
/// Each section consumes posts sequentially; earlier sections get first pick.
/// `catalog` is the theme's `[sections.*]` set, used to resolve each
/// post-collection section's display style + item slots (see
/// [`resolve_section_style`]). `hero_catalog` is the theme's `[heroes.*]` set,
/// used to resolve `hero` sections into style + mode + slots.
pub(super) fn allocate_posts_to_sections(
    sections: &[crate::content::space::Section],
    mut posts: Vec<PostView>,
    catalog: &BTreeMap<String, SectionSpec>,
    hero_catalog: &BTreeMap<String, crate::render::manifest::HeroSpec>,
) -> Vec<SectionView> {
    sections
        .iter()
        .map(|sec| {
            let demand = section_post_demand(sec);
            let allocated = take_posts(&mut posts, demand);
            let (style, mode, slots, items) = if sec.section_type == "hero" {
                let requested = sec
                    .props
                    .get("hero_style")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                match resolve_hero(requested, hero_catalog) {
                    Some((s, m, sl)) => {
                        let items = allocated.iter().map(featured_from_post).collect();
                        (Some(s), Some(m), sl, items)
                    }
                    None => (None, None, Vec::new(), Vec::new()),
                }
            } else {
                match resolve_section_style(&sec.section_type, &sec.props, catalog) {
                    Some((s, sl)) => (Some(s), None, sl, Vec::new()),
                    None => (None, None, Vec::new(), Vec::new()),
                }
            };
            let mut props = toml_props_to_json(&sec.props);
            if sec.section_type == "hero" {
                normalize_hero_image_prop(&mut props);
            }
            SectionView {
                section_type: sec.section_type.clone(),
                posts: allocated,
                props,
                style,
                mode,
                slots,
                items,
            }
        })
        .collect()
}

/// Consume a bounded prefix or the whole remaining pool. Both legacy space
/// layouts and authored collections use this count contract.
pub(super) fn take_posts<T>(posts: &mut Vec<T>, demand: Option<usize>) -> Vec<T> {
    match demand {
        Some(n) => {
            let take = n.min(posts.len());
            posts.drain(..take).collect()
        }
        None => std::mem::take(posts),
    }
}

#[cfg(test)]
mod tests;
