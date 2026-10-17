//! Shared page view models, context and standalone content rendering.
use anyhow::Result;
use regex::Regex;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::LazyLock;
use tera::Context;

use crate::content::graph::{
    CategoryId, ContentData, ContentGraph, ContentId, SpaceId, type_prefix,
};
use crate::content::space::{
    CardVisual, resolve_card_visual, resolve_sections, section_post_demand,
};

use super::manifest::{
    CardSource, CardSpec, HeroDecoratorSpec, HeroSpec, SectionSlot, SectionSpec, ThemeManifest,
};
use super::templates::TemplateEngine;

use crate::config::NavLink;

mod cards;
use cards::{PostCard, all_public_posts, post_card};

mod articles;
pub use articles::render_post_page;
use articles::{PostView, post_view_from_content};

mod catalogs;
use catalogs::{
    build_card_catalog, build_card_specs, build_hero_catalog, build_hero_decorator_catalog,
    build_section_catalog, theme_default_card_style,
};
pub use catalogs::{
    read_card_css, read_hero_css, read_hero_deco_css, read_section_css, theme_card_spec,
    theme_card_styles, theme_hero_decorators, theme_hero_spec, theme_hero_styles,
    theme_section_spec, theme_section_styles,
};

mod previews;
#[cfg(test)]
use previews::wrap_card_preview_page;
use previews::{normalize_hero_image_prop, normalize_media_src};
pub use previews::{
    render_card_preview_adhoc, render_card_style_preview, render_hero_decorator_preview,
    render_hero_fragment, render_hero_style_preview, render_home_spaces_preview,
    render_section_preview_adhoc, render_section_style_preview,
};

mod home;
pub use home::{PreviewChrome, render_home, render_home_preview};
use home::{
    allocate_posts_to_sections, build_spaces_list, find_post_by_path, resolve_hero,
    resolve_home_sections,
};
#[cfg(test)]
use home::{home_hero_feed, resolve_section_style};

mod archives;
pub use archives::{
    render_blogs_directory, render_category_index, render_notes_directory, render_space_index,
    render_tag_index, render_wikis_directory,
};

mod navigation;
mod section_page;
mod sidebars;
pub use section_page::portal_collection_posts;
pub use section_page::{
    SectionPageRenderer, page_editor_preview, render_section_page, render_section_page_number,
    section_page_count, section_page_scripts,
};
pub use section_page::{collection_bylines, document_editor_preview};
pub use sidebars::{SharedSidebars, SidebarRoute};

#[derive(Serialize)]
struct SiteView {
    title: String,
    base_url: String,
    description: String,
    default_license: String,
    footer_text: String,
    admin_bar_style: String,
    show_license_footer: bool,
    show_license_badge: bool,
    /// Custom navigation links (rendered in site header alongside auto-generated space links).
    nav_links: Vec<NavLink>,
    /// Standalone pages shown in navigation.
    nav_pages: Vec<NavLink>,
    /// Logo image URL (relative to /media/). Empty = no logo.
    logo_url: String,
    /// Logo position: "left" or "right" (relative to title).
    logo_position: String,
    /// Logo size: "small", "medium", "large".
    logo_size: String,
    /// Whether to show the site title text.
    show_title: bool,
}

#[derive(Serialize)]
struct SpaceNav {
    name: String,
    slug: String,
    base_path: String,
}

#[derive(Serialize, Clone)]
struct SpaceView {
    name: String,
    slug: String,
    base_path: String,
    description: String,
    post_count: usize,
    space_type: String,
    latest_post: Option<PostPreview>,
    cover: String,
    cover_video: String,
    cover_focal: String,
    /// The space's theme — drives which hub card the home dispatches to
    /// (replaces the retired archetype-based selection).
    theme: String,
    /// Free-text kicker shown above the space card (e.g. "Chapter 1"); empty = none.
    card_label: String,
    /// Per-space accent as a hex string (e.g. "#21bc6b"); empty inherits the theme accent.
    accent_color: String,
    /// The resolved card-identity visual (kind + payload), rendered by the feature card.
    card_visual: CardVisual,
}

#[derive(Serialize, Clone)]
struct PostPreview {
    title: String,
    #[serde(serialize_with = "crate::publication_date::serialize_calendar")]
    date: String,
    url: String,
}

#[derive(Serialize)]
struct CategoryView {
    name: String,
    slug: String,
    description: String,
    post_count: usize,
}

#[derive(Serialize)]
struct TocEntry {
    level: usize,
    id: String,
    text: String,
}

#[derive(Serialize)]
struct TagWithCount {
    name: String,
    count: usize,
}

#[derive(Serialize)]
struct PostLink {
    title: String,
    url: String,
}

/// A resolved section with pre-allocated posts for template rendering.
#[derive(Serialize)]
struct SectionView {
    section_type: String,
    posts: Vec<PostView>,
    props: HashMap<String, serde_json::Value>,
    /// For a post-collection section: the resolved section-style key (the
    /// `.section--<style>` hook) and its per-post item slots, so the section
    /// renders through the ONE generic `partials/section.html`. `None`/empty for
    /// `masthead`, which keeps its bespoke banner partial.
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<String>,
    /// For a hero section: the layout mode (`"carousel"`/`"focus"`) the partial
    /// branches on. `None` for non-hero sections.
    #[serde(skip_serializing_if = "Option::is_none")]
    mode: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    slots: Vec<SectionSlot>,
    /// For a hero section: the projected feed items the generic hero partial
    /// renders. Empty for non-hero sections (which use `posts`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    items: Vec<FeaturedItem>,
}

/// A surface-agnostic hero feed item — a post OR a blog projects into this one
/// shape, so `partials/hero.html` renders either without knowing the source.
#[derive(Serialize)]
struct FeaturedItem {
    title: String,
    summary: String,
    cover: String,
    kicker: String,
    link: String,
    #[serde(serialize_with = "crate::publication_date::serialize_calendar")]
    date: String,
}

fn featured_from_post(p: &PostView) -> FeaturedItem {
    FeaturedItem {
        title: p.title.clone(),
        summary: p.summary.clone(),
        cover: p.cover.clone(),
        kicker: p.tags.first().cloned().unwrap_or_default(),
        link: p.url.clone(),
        date: p.date.clone(),
    }
}

/// The image `src` a card visual contributes to a hero `<img>` (animations and
/// faceless spaces contribute none — the item renders title/summary only).
fn card_visual_image(v: &crate::content::space::CardVisual) -> String {
    use crate::content::space::CardVisual;
    match v {
        CardVisual::Cover { src } => src.clone(),
        CardVisual::Og { src } => src.clone(),
        CardVisual::Video { poster, .. } => poster.clone(),
        CardVisual::Animation { .. } | CardVisual::None => String::new(),
    }
}

fn featured_from_space(s: &SpaceView) -> FeaturedItem {
    let kicker = {
        let mut c = s.space_type.chars();
        match c.next() {
            Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
            None => String::new(),
        }
    };
    FeaturedItem {
        title: s.name.clone(),
        summary: s.description.clone(),
        cover: card_visual_image(&s.card_visual),
        kicker,
        link: format!("{}/", s.base_path),
        date: String::new(),
    }
}

/// A resolved home page section for template rendering.
#[derive(Serialize)]
struct HomeSectionView {
    section_type: String,
    // Hero fields
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subtitle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cta_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cta_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bg_image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bg_color: Option<String>,
    #[serde(default)]
    full_bleed: bool,
    /// Pin section content while background scrolls (parallax cutout).
    #[serde(default)]
    sticky: bool,
    /// How tall the scrollable wrapper is when sticky (e.g. "200vh").
    #[serde(skip_serializing_if = "Option::is_none")]
    sticky_height: Option<String>,
    // Text section
    #[serde(skip_serializing_if = "Option::is_none")]
    body: Option<String>,
    // Post cards (for posts / recent_posts / featured_posts)
    posts: Vec<PostCard>,
    // Spaces (for spaces section)
    spaces: Vec<SpaceView>,
    // Card display style for the spaces section ("standard", "editorial", "gallery", "chapter", "minimal")
    #[serde(skip_serializing_if = "String::is_empty")]
    card_style: String,
    // Section arrangement ("cards"|"magazine"|"masonry"|"list"|"broadsheet") for
    // spaces/posts/recent_posts/featured_posts. Empty for hero/text (no layout control).
    #[serde(skip_serializing_if = "String::is_empty")]
    layout: String,
    // Effective posts source ("recent"|"featured") for the unified posts
    // partial (home_posts.html): the "posts" type carries an explicit
    // `source`, the two legacy type names each imply their own. Lets the
    // template read one field instead of string-sniffing section_type,
    // which may be "posts", "recent_posts", or "featured_posts" — all three
    // route to the same partial. None for non-posts section types.
    #[serde(skip_serializing_if = "Option::is_none")]
    posts_source: Option<String>,
    // Catalog hero (style/mode/items/props feed the shared partials/hero.html)
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mode: Option<String>,
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    props: HashMap<String, serde_json::Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    items: Vec<FeaturedItem>,
}

#[derive(Serialize)]
struct WikiAncestorView {
    title: String,
    url: String,
}

#[derive(Serialize)]
struct WikiSidebarCategory {
    name: String,
    slug: String,
    pages: Vec<WikiSidebarPage>,
}

#[derive(Serialize)]
struct WikiSidebarPage {
    title: String,
    url: String,
    slug: String,
    active: bool,
    children: Vec<WikiSidebarPage>,
}

#[derive(Serialize)]
struct WikiCategoryCardView {
    name: String,
    slug: String,
    description: String,
    icon: String,
    color: String,
    page_count: usize,
    preview_pages: Vec<PostLink>,
    extra_count: usize,
}

#[derive(Serialize)]
struct PaginationView {
    current_page: usize,
    total_pages: usize,
    has_prev: bool,
    has_next: bool,
    prev_url: String,
    next_url: String,
}

#[derive(Serialize)]
struct BacklinkView {
    title: String,
    url: String,
}

/// A note with its backlinks, for the notes stream.
#[derive(Serialize)]
struct NoteView {
    title: String,
    #[serde(serialize_with = "crate::publication_date::serialize_calendar")]
    date: String,
    tags: Vec<String>,
    summary: String,
    url: String,
    backlinks: Vec<BacklinkView>,
    backlink_count: usize,
}

/// A group of notes sharing the same month, for date-grouped display.
#[derive(Serialize)]
struct NoteGroup {
    label: String,
    notes: Vec<NoteView>,
}

/// A note ranked by connection count, for the "most connected" sidebar.
#[derive(Serialize)]
struct NoteConnectionView {
    title: String,
    url: String,
    count: usize,
}

#[derive(Serialize)]
struct SeriesView {
    slug: String,
    episodes: Vec<SeriesEpisodeView>,
    current_episode: u32,
}

#[derive(Serialize)]
struct SeriesEpisodeView {
    title: String,
    url: String,
    episode: u32,
}

impl SiteView {
    fn from_graph(graph: &ContentGraph) -> Self {
        let config = graph.config();
        SiteView {
            title: config.title.clone(),
            base_url: config.base_url.clone(),
            description: config.description.clone().unwrap_or_default(),
            default_license: config.default_license.clone().unwrap_or_default(),
            footer_text: config.footer_text.clone().unwrap_or_default(),
            // Empty (not baked to "floating") when unset, exactly like footer_text —
            // the template needs to tell "no instance default" from "explicitly floating"
            // so reader.js can distinguish an absent setting from a real choice.
            admin_bar_style: config.admin_bar_style.clone().unwrap_or_default(),
            show_license_footer: config.show_license_footer,
            show_license_badge: config.show_license_badge,
            nav_links: config.nav_links.clone(),
            nav_pages: config.nav_pages.clone(),
            logo_url: config.logo_url.clone(),
            logo_position: config.logo_position.clone(),
            logo_size: config.logo_size.clone(),
            show_title: config.show_title,
        }
    }
}

/// Insert navigation context: for each content type, if there is exactly
/// one space its name and slug are passed directly; if there are two or
/// more, the template shows a directory link instead.
fn insert_nav(ctx: &mut Context, graph: &ContentGraph) {
    let spaces = graph.public_spaces();
    let mut blogs = Vec::new();
    let mut wikis = Vec::new();
    let mut notes = Vec::new();

    for (_, data) in spaces {
        let prefix = type_prefix(&data.config.space_type);
        let nav = SpaceNav {
            name: data.config.name.clone(),
            base_path: format!("/{}/{}", prefix, data.slug),
            slug: data.slug.clone(),
        };
        match data.config.space_type.as_str() {
            "wiki" => wikis.push(nav),
            "notes" => notes.push(nav),
            _ => blogs.push(nav),
        }
    }

    ctx.insert("nav_blogs", &blogs);
    ctx.insert("nav_wikis", &wikis);
    ctx.insert("nav_notes", &notes);
}

/// Returns `(display_name, badge_filename, deed_url)` for a license slug.
fn license_meta(slug: &str) -> (&'static str, &'static str, &'static str) {
    match slug {
        "CC-BY-4.0" => (
            "CC BY 4.0",
            "by.svg",
            "https://creativecommons.org/licenses/by/4.0/",
        ),
        "CC-BY-SA-4.0" => (
            "CC BY-SA 4.0",
            "by-sa.svg",
            "https://creativecommons.org/licenses/by-sa/4.0/",
        ),
        "CC-BY-NC-4.0" => (
            "CC BY-NC 4.0",
            "by-nc.svg",
            "https://creativecommons.org/licenses/by-nc/4.0/",
        ),
        "CC-BY-NC-SA-4.0" => (
            "CC BY-NC-SA 4.0",
            "by-nc-sa.svg",
            "https://creativecommons.org/licenses/by-nc-sa/4.0/",
        ),
        "CC-BY-ND-4.0" => (
            "CC BY-ND 4.0",
            "by-nd.svg",
            "https://creativecommons.org/licenses/by-nd/4.0/",
        ),
        "CC-BY-NC-ND-4.0" => (
            "CC BY-NC-ND 4.0",
            "by-nc-nd.svg",
            "https://creativecommons.org/licenses/by-nc-nd/4.0/",
        ),
        "CC0-1.0" => (
            "CC0 1.0",
            "cc-zero.svg",
            "https://creativecommons.org/publicdomain/zero/1.0/",
        ),
        "GFDL-1.3" => (
            "GFDL 1.3",
            "gfdl.svg",
            "https://www.gnu.org/licenses/fdl-1.3.html",
        ),
        _ => ("", "", ""),
    }
}

static TAG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());

/// Strip HTML tags and count words, then divide by 200 WPM (ceil).
fn read_time(html: &str) -> usize {
    let text = TAG_RE.replace_all(html, " ");
    let words = text.split_whitespace().count();
    if words == 0 {
        return 0;
    }
    words.div_ceil(200)
}

/// Turn "2026-03-10" into "March 2026". Returns the raw string on parse failure.
fn month_label(date: &str) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let parts: Vec<&str> = date.split('-').collect();
    if parts.len() >= 2
        && let (Ok(year), Ok(month)) = (parts[0].parse::<u32>(), parts[1].parse::<usize>())
        && (1..=12).contains(&month)
    {
        return format!("{} {}", MONTHS[month - 1], year);
    }
    date.to_string()
}

/// Group a sorted (newest-first) list of NoteViews by month.
fn group_notes_by_month(notes: Vec<NoteView>) -> Vec<NoteGroup> {
    let mut groups: Vec<NoteGroup> = Vec::new();
    for note in notes {
        let label = month_label(&note.date);
        if let Some(last) = groups.last_mut()
            && last.label == label
        {
            last.notes.push(note);
            continue;
        }
        groups.push(NoteGroup {
            label,
            notes: vec![note],
        });
    }
    groups
}

/// Slugify a heading string into a URL-friendly anchor ID.
fn slugify(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Extract headings (h2–h4) from HTML, inject `id` attributes, return
/// the modified HTML and a list of TOC entries.
static HEADING_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<(h[2-4])([^>]*)>(.*?)</h[2-4]>").unwrap());

fn extract_toc(html: &str) -> (String, Vec<TocEntry>) {
    let mut toc = Vec::new();
    let mut seen_ids: std::collections::HashMap<String, usize> = std::collections::HashMap::new();

    let result = HEADING_RE.replace_all(html, |caps: &regex::Captures| {
        let tag = &caps[1];
        let attrs = &caps[2];
        let inner_html = &caps[3];
        let text = TAG_RE.replace_all(inner_html, "").trim().to_string();
        let level: usize = tag[1..].parse().unwrap();

        let base_id = slugify(&text);
        let count = seen_ids.entry(base_id.clone()).or_insert(0);
        let id = if *count == 0 {
            base_id.clone()
        } else {
            format!("{}-{}", base_id, count)
        };
        *seen_ids.get_mut(&base_id).unwrap() += 1;

        toc.push(TocEntry {
            level,
            id: id.clone(),
            text,
        });

        format!("<{tag} id=\"{id}\"{attrs}>{inner_html}</{tag}>")
    });

    (result.into_owned(), toc)
}

/// Sort posts sticky-first, then by date descending.
fn sort_sticky_then_date(posts: &mut [PostView]) {
    posts.sort_by_cached_key(|post| {
        (
            std::cmp::Reverse(post.sticky),
            std::cmp::Reverse(crate::publication_date::sort_key(&post.date)),
        )
    });
}

fn latest_post_preview(graph: &ContentGraph, space: SpaceId) -> Option<PostPreview> {
    let (cid, data) = graph
        .categories_of(space)
        .iter()
        .flat_map(|(cat_id, _)| {
            graph
                .contents_of(*cat_id)
                .into_iter()
                .filter(|(_, data)| data.frontmatter.visibility == "public")
        })
        .max_by_key(|(_, data)| crate::publication_date::sort_key(&data.frontmatter.date))?;
    Some(PostPreview {
        title: data.frontmatter.title.clone(),
        date: data.frontmatter.date.clone(),
        url: graph.url_path(cid, &graph.config().base_url),
    })
}

/// Build sidebar tree for wiki navigation.
/// Groups pages by category, with root pages and their children nested.
/// If `active_slug` is provided, the matching page gets `active: true`.
fn wiki_sidebar(
    graph: &ContentGraph,
    space: SpaceId,
    active_slug: Option<&str>,
) -> Vec<WikiSidebarCategory> {
    let base_url = &graph.config().base_url;
    graph
        .categories_of(space)
        .iter()
        .filter_map(|(cat_id, cat_data)| {
            let all_contents = graph.contents_of(*cat_id);
            let public: Vec<_> = all_contents
                .iter()
                .filter(|(_, d)| d.frontmatter.visibility == "public")
                .collect();
            if public.is_empty() {
                return None;
            }

            // Pre-build parent → children map for O(n) lookup instead of O(n²)
            let mut by_parent: std::collections::HashMap<Option<&str>, Vec<_>> =
                std::collections::HashMap::new();
            for (cid, d) in &public {
                by_parent
                    .entry(d.frontmatter.parent_slug.as_deref())
                    .or_default()
                    .push((*cid, *d));
            }

            // Root pages: no parent
            let roots = by_parent.remove(&None).unwrap_or_default();
            let mut root_pages: Vec<WikiSidebarPage> = roots
                .iter()
                .map(|(cid, d)| {
                    let slug = d.slug.as_str();
                    let children: Vec<WikiSidebarPage> = by_parent
                        .get(&Some(slug))
                        .map(|kids| {
                            kids.iter()
                                .map(|(ccid, cd)| WikiSidebarPage {
                                    title: cd.frontmatter.title.clone(),
                                    url: graph.url_path(*ccid, base_url),
                                    slug: cd.slug.clone(),
                                    active: active_slug == Some(cd.slug.as_str()),
                                    children: vec![],
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    WikiSidebarPage {
                        title: d.frontmatter.title.clone(),
                        url: graph.url_path(*cid, base_url),
                        slug: slug.to_string(),
                        active: active_slug == Some(slug),
                        children,
                    }
                })
                .collect();
            root_pages.sort_by(|a, b| a.title.cmp(&b.title));

            Some(WikiSidebarCategory {
                name: cat_data.config.name.clone(),
                slug: cat_data.slug.clone(),
                pages: root_pages,
            })
        })
        .collect()
}

/// Build category cards for wiki index page.
/// Each card shows category name, description, page count, and a preview of up to 3 pages.
fn wiki_category_cards(graph: &ContentGraph, space: SpaceId) -> Vec<WikiCategoryCardView> {
    use crate::content::category::CATEGORY_PALETTE;

    let base_url = &graph.config().base_url;
    let mut idx = 0usize;
    graph
        .categories_of(space)
        .iter()
        .filter_map(|(cat_id, cat_data)| {
            let public: Vec<_> = graph
                .contents_of(*cat_id)
                .into_iter()
                .filter(|(_, d)| d.frontmatter.visibility == "public")
                .collect();
            let page_count = public.len();
            if page_count == 0 {
                return None;
            }
            let preview_pages: Vec<PostLink> = public
                .iter()
                .filter(|(_, d)| d.frontmatter.parent_slug.is_none())
                .map(|(cid, d)| PostLink {
                    title: d.frontmatter.title.clone(),
                    url: graph.url_path(*cid, base_url),
                })
                .collect();
            let extra_count = page_count.saturating_sub(6.min(preview_pages.len()));
            // Only accept file-path icons (must have a dot for the extension);
            // legacy emoji values are cleared to empty so the template falls
            // back to the color dot.
            let icon = cat_data
                .config
                .icon
                .as_deref()
                .filter(|s| s.contains('.'))
                .unwrap_or_default()
                .to_string();
            let color = cat_data
                .config
                .color
                .clone()
                .unwrap_or_else(|| CATEGORY_PALETTE[idx % CATEGORY_PALETTE.len()].to_string());
            idx += 1;
            Some(WikiCategoryCardView {
                name: cat_data.config.name.clone(),
                slug: cat_data.slug.clone(),
                description: cat_data.config.description.clone().unwrap_or_default(),
                icon,
                color,
                page_count,
                preview_pages,
                extra_count,
            })
        })
        .collect()
}

fn theme_for_space(graph: &ContentGraph, space: SpaceId) -> &str {
    let sub = graph.space(space);
    sub.config
        .theme
        .as_deref()
        .unwrap_or(graph.config().theme())
}

/// Returns the URL path to a theme's static directory.
/// Non-default themes use `/static/themes/{name}`, default uses `/static`.
fn theme_static_path(graph: &ContentGraph, theme: &str) -> String {
    let base = &graph.config().base_url;
    let default = graph.config().theme();
    if theme == default {
        format!("{}/static", base)
    } else {
        format!("{}/static/themes/{}", base, theme)
    }
}

/// URL of the per-scope token-override stylesheet for a page.
///
/// The sheet cascades over the theme's base stylesheet, applying any
/// customization stored for this theme + scope (see the `theme-tokens.css`
/// endpoint). `scope` is the page's own customization scope — `"homepage"` for
/// the home page, `"space.<slug>"` for a space's pages, `"default"` (site-wide)
/// for everything else. The endpoint resolves `default ⊕ scope`, so a page's
/// scope layers on top of the site-wide defaults.
fn scope_tokens_url(graph: &ContentGraph, theme: &str, scope: &str) -> String {
    let base = &graph.config().base_url;
    format!("{base}/api/theme-tokens.css?theme={theme}&scope={scope}")
}

/// URL of the per-scope CSS-extension addon sheet (`addons.css`). Unlike the
/// token sheet it takes no `theme` — the endpoint resolves the scope's theme
/// itself (for slot→container mapping) and combines the `default` + scope
/// placements.
fn scope_addons_url(graph: &ContentGraph, scope: &str) -> String {
    let base = &graph.config().base_url;
    format!("{base}/api/addons.css?scope={scope}")
}

/// The token-customization scope for a space's pages (`space.<slug>`), matching
/// the scope vocabulary the `theme-tokens.css` endpoint validates.
fn space_scope(slug: &str) -> String {
    format!("space.{slug}")
}

/// Insert site-wide and theme-specific context, requesting the **site-wide**
/// (`"default"`) token-override scope. Most pages are site-wide; pages with
/// their own scope (the home page, a space's pages) call [`insert_site_scoped`]
/// so their per-scope token customizations render too.
fn insert_site(ctx: &mut Context, graph: &ContentGraph, theme: &str) {
    insert_site_scoped(ctx, graph, theme, "default");
}

/// Like [`insert_site`] but requests a specific token-override `scope`
/// (`"homepage"` / `"space.<slug>"`). The override sheet resolves `default ⊕
/// scope`, so this is what makes per-space and homepage token deltas render
/// rather than only the site-wide default.
fn insert_site_scoped(ctx: &mut Context, graph: &ContentGraph, theme: &str, scope: &str) {
    ctx.insert("site", &SiteView::from_graph(graph));
    ctx.insert("theme_static", &theme_static_path(graph, theme));
    ctx.insert("scope_tokens_url", &scope_tokens_url(graph, theme, scope));
    ctx.insert("scope_addons_url", &scope_addons_url(graph, scope));
    // The page's own scope as a `<body>` attribute, so client-side per-scope
    // dispatch (bg effects, decoration) can resolve the same axis the token
    // sheet uses (`default` / `homepage` / `space.<slug>`).
    ctx.insert("page_scope", scope);
    // Resolved structural-variant values for this theme, as a `<body>` attribute
    // string (`` when none) — the render-time bake of per-scope structure overrides.
    ctx.insert("structure_attrs", &graph.structure_attrs(theme));
}

#[cfg(test)]
mod tests;

pub fn render_404(engine: &TemplateEngine, graph: &ContentGraph) -> Result<String> {
    let theme = graph.config().theme();
    let mut ctx = Context::new();
    insert_site(&mut ctx, graph, theme);
    insert_nav(&mut ctx, graph);

    engine.render(theme, "404.html", &ctx)
}

// ── Standalone pages ─────────────────────────────────────────────────

/// A navigation entry for a standalone page shown in the site nav.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct PageNavEntry {
    pub label: String,
    pub path: String,
}

/// Escape a string for use inside an HTML attribute value.
///
/// Unlike `ammonia::clean` (which sanitizes HTML body content), this
/// escapes the 5 characters that can break out of a quoted attribute:
/// `"`, `'`, `&`, `<`, `>`.
fn escape_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

/// Validate and sanitize a CSS dimension value (e.g. "100px", "50%", "auto").
/// Returns the value if valid, or an empty string if it contains suspicious chars.
fn sanitize_css_dimension(s: &str) -> &str {
    if s.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '%' || c == '-')
    {
        s
    } else {
        ""
    }
}

/// Render block-mode page body from JSON blocks to HTML.
pub fn render_blocks(blocks_json: &str) -> String {
    let blocks: Vec<serde_json::Value> = serde_json::from_str(blocks_json).unwrap_or_default();

    let mut html = String::new();
    for block in &blocks {
        let block_type = block["type"].as_str().unwrap_or("");
        match block_type {
            "text" => render_block_text(&mut html, block),
            "image" => render_block_image(&mut html, block),
            "links" => render_block_links(&mut html, block),
            "spacer" => render_block_spacer(&mut html, block),
            "embed" => render_block_embed(&mut html, block),
            _ => {} // skip unknown block types
        }
    }
    html
}

fn render_block_text(out: &mut String, block: &serde_json::Value) {
    out.push_str("<section class=\"page-block page-block--text\">");
    if let Some(heading) = block["heading"].as_str() {
        if !heading.is_empty() {
            out.push_str("<h2>");
            out.push_str(&ammonia::clean(heading));
            out.push_str("</h2>");
        }
    }
    if let Some(body) = block["body"].as_str() {
        // Sanitize HTML body (same as post content).
        out.push_str(&ammonia::clean(body));
    }
    out.push_str("</section>");
}

fn render_block_image(out: &mut String, block: &serde_json::Value) {
    let src = block["src"].as_str().unwrap_or("");
    if src.is_empty() {
        return;
    }
    let alt = block["alt"].as_str().unwrap_or("");
    let caption = block["caption"].as_str().unwrap_or("");

    out.push_str("<figure class=\"page-block page-block--image\">");
    out.push_str("<img src=\"/media/");
    out.push_str(&escape_attr(src));
    out.push_str("\" alt=\"");
    out.push_str(&escape_attr(alt));
    out.push('"');
    if let Some(width) = block["width"].as_str() {
        let safe_width = sanitize_css_dimension(width);
        if !safe_width.is_empty() {
            out.push_str(" style=\"max-width:");
            out.push_str(safe_width);
            out.push('"');
        }
    }
    out.push_str(" loading=\"lazy\">");
    if !caption.is_empty() {
        out.push_str("<figcaption>");
        out.push_str(&ammonia::clean(caption));
        out.push_str("</figcaption>");
    }
    out.push_str("</figure>");
}

fn render_block_links(out: &mut String, block: &serde_json::Value) {
    let items = match block["items"].as_array() {
        Some(arr) => arr,
        None => return,
    };
    if items.is_empty() {
        return;
    }

    out.push_str("<div class=\"page-block page-block--links contacts-links\">");
    for item in items {
        let label = item["label"].as_str().unwrap_or("");
        let url = item["url"].as_str().unwrap_or("#");
        let icon = item["icon"].as_str().unwrap_or("");

        out.push_str("<a href=\"");
        out.push_str(&escape_attr(url));
        out.push_str("\" class=\"contacts-link\" target=\"_blank\" rel=\"noopener noreferrer\">");
        if !icon.is_empty() {
            if icon.starts_with("/media/") || icon.starts_with("http") {
                out.push_str("<img class=\"contacts-icon\" src=\"");
                out.push_str(&escape_attr(icon));
                out.push_str("\" alt=\"\" loading=\"lazy\">");
            } else {
                out.push_str("<span class=\"contact-icon contact-icon--");
                out.push_str(&escape_attr(icon));
                out.push_str("\"></span>");
            }
        } else {
            out.push_str("<span class=\"contact-icon contact-icon--link\"></span>");
        }
        out.push_str("<span class=\"contacts-label\">");
        out.push_str(&ammonia::clean(label));
        out.push_str("</span>");
        out.push_str("</a>");
    }
    out.push_str("</div>");
}

fn render_block_spacer(out: &mut String, block: &serde_json::Value) {
    let size = block["size"].as_str().unwrap_or("md");
    let class = match size {
        "sm" => "page-spacer--sm",
        "lg" => "page-spacer--lg",
        _ => "page-spacer--md",
    };
    out.push_str("<div class=\"page-block ");
    out.push_str(class);
    out.push_str("\"></div>");
}

fn render_block_embed(out: &mut String, block: &serde_json::Value) {
    if let Some(html) = block["html"].as_str() {
        if !html.is_empty() {
            // Embed HTML is trusted (admin-only authoring).
            out.push_str("<div class=\"page-block page-block--embed\">");
            out.push_str(html);
            out.push_str("</div>");
        }
    }
}

/// Render a standalone page through the theme's page.html template.
///
/// For block mode, converts JSON blocks to HTML first.
/// For code mode with default layout, wraps raw HTML in the template.
pub fn render_page(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    title: &str,
    mode: &str,
    body: &str,
) -> Result<String> {
    let theme = graph.config().theme();
    let mut ctx = Context::new();
    insert_site(&mut ctx, graph, theme);
    insert_nav(&mut ctx, graph);
    ctx.insert("page_title", title);

    let content = if mode == "block" {
        render_blocks(body)
    } else {
        body.to_string()
    };
    ctx.insert("content", &content);

    engine.render(theme, "page.html", &ctx)
}

#[cfg(test)]
mod scope_threading_tests;
