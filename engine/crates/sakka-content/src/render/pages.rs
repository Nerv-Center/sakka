use anyhow::Result;
use regex::Regex;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::LazyLock;
use tera::Context;

use crate::content::graph::{
    type_prefix, CategoryId, ContentData, ContentGraph, ContentId, SpaceId,
};
use crate::content::space::{resolve_sections, section_post_demand, resolve_card_visual, CardVisual};

use super::manifest::{CardSource, CardSpec, HeroDecoratorSpec, HeroSpec, SectionSlot, SectionSpec, ThemeManifest};
use super::templates::TemplateEngine;

use crate::config::NavLink;

mod section_page;
pub use section_page::{render_section_page, page_editor_preview, section_page_scripts};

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

#[derive(Serialize)]
struct PostView {
    title: String,
    date: String,
    tags: Vec<String>,
    summary: String,
    slug: String,
    body: String,
    url: String,
    sticky: bool,
    visibility: String,
    parent: String,
    license: String,
    license_name: String,
    license_badge: String,
    license_url: String,
    cover: String,
    og_image: String,
    read_time: usize,
    toc: Vec<TocEntry>,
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

/// Lightweight post card for home page sections (no body/toc).
#[derive(Serialize, Clone)]
struct PostCard {
    title: String,
    date: String,
    summary: String,
    url: String,
    cover: String,
    read_time: usize,
    space_name: String,
    space_type: String,
    tags: Vec<String>,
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
        "CC-BY-4.0"       => ("CC BY 4.0",       "by.svg",       "https://creativecommons.org/licenses/by/4.0/"),
        "CC-BY-SA-4.0"    => ("CC BY-SA 4.0",    "by-sa.svg",    "https://creativecommons.org/licenses/by-sa/4.0/"),
        "CC-BY-NC-4.0"    => ("CC BY-NC 4.0",    "by-nc.svg",    "https://creativecommons.org/licenses/by-nc/4.0/"),
        "CC-BY-NC-SA-4.0" => ("CC BY-NC-SA 4.0", "by-nc-sa.svg", "https://creativecommons.org/licenses/by-nc-sa/4.0/"),
        "CC-BY-ND-4.0"    => ("CC BY-ND 4.0",    "by-nd.svg",    "https://creativecommons.org/licenses/by-nd/4.0/"),
        "CC-BY-NC-ND-4.0" => ("CC BY-NC-ND 4.0", "by-nc-nd.svg", "https://creativecommons.org/licenses/by-nc-nd/4.0/"),
        "CC0-1.0"         => ("CC0 1.0",          "cc-zero.svg",  "https://creativecommons.org/publicdomain/zero/1.0/"),
        "GFDL-1.3"        => ("GFDL 1.3",         "gfdl.svg",     "https://www.gnu.org/licenses/fdl-1.3.html"),
        _                 => ("", "", ""),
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
        "January", "February", "March", "April", "May", "June",
        "July", "August", "September", "October", "November", "December",
    ];
    let parts: Vec<&str> = date.split('-').collect();
    if parts.len() >= 2
        && let (Ok(year), Ok(month)) = (parts[0].parse::<u32>(), parts[1].parse::<usize>())
            && (1..=12).contains(&month) {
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
            && last.label == label {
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

fn post_view_from_content(graph: &ContentGraph, content_id: ContentId) -> PostView {
    let data = graph.content(content_id);
    let url = graph.url_path(content_id, &graph.config().base_url);
    let (cat_id, cat) = graph.parent_category(content_id);
    let (_, sub) = graph.parent_space_of_category(cat_id);
    // License cascade: post frontmatter → space default → site default → none
    let effective_license = data
        .frontmatter
        .license
        .clone()
        .or_else(|| sub.config.default_license.clone())
        .or_else(|| graph.config().default_license.clone())
        .unwrap_or_default();
    let (lic_name, lic_badge, lic_url) = license_meta(&effective_license);
    let prefix = type_prefix(&sub.config.space_type);
    let og_image = format!("{}/{}/{}/{}/og-image.png", prefix, sub.slug, cat.slug, data.slug);
    let raw_html = data.compiled_html.clone().unwrap_or_default();
    let rt = read_time(&raw_html);
    let (body, toc) = extract_toc(&raw_html);

    PostView {
        title: data.frontmatter.title.clone(),
        date: data.frontmatter.date.clone(),
        tags: data.frontmatter.tags.clone(),
        summary: data.frontmatter.summary.clone().unwrap_or_default(),
        slug: data.slug.clone(),
        body,
        url,
        sticky: data.frontmatter.sticky,
        visibility: data.frontmatter.visibility.clone(),
        parent: data.frontmatter.parent_slug.clone().unwrap_or_default(),
        license: effective_license,
        license_name: lic_name.to_string(),
        license_badge: lic_badge.to_string(),
        license_url: lic_url.to_string(),
        cover: data.frontmatter.cover.as_deref()
            .map(|c| format!("{}/media/{}", graph.config().base_url, c))
            .unwrap_or_default(),
        og_image,
        read_time: rt,
        toc,
    }
}

/// Sort posts sticky-first, then by date descending.
fn sort_sticky_then_date(posts: &mut [PostView]) {
    posts.sort_by(|a, b| b.sticky.cmp(&a.sticky).then(b.date.cmp(&a.date)));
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
        .max_by(|a, b| a.1.frontmatter.date.cmp(&b.1.frontmatter.date))?;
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
fn wiki_category_cards(
    graph: &ContentGraph,
    space: SpaceId,
) -> Vec<WikiCategoryCardView> {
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
            let color = cat_data.config.color.clone().unwrap_or_else(|| {
                CATEGORY_PALETTE[idx % CATEGORY_PALETTE.len()].to_string()
            });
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

/// Render the /blogs/ directory page listing all blog spaces.
pub fn render_blogs_directory(engine: &TemplateEngine, graph: &ContentGraph, themes_dir: &Path) -> Result<String> {
    let theme = graph.config().theme();
    let spaces: Vec<SpaceView> = graph
        .public_spaces()
        .iter()
        .filter(|(_, data)| data.config.space_type != "wiki" && data.config.space_type != "notes")
        .map(|(sub_id, data)| {
            let base_path = format!("/blogs/{}", data.slug);
            SpaceView {
                name: data.config.name.clone(),
                base_path: base_path.clone(),
                slug: data.slug.clone(),
                description: data.config.description.clone().unwrap_or_default(),
                post_count: graph.post_count_for_space(*sub_id),
                space_type: "blog".to_string(),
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
        .collect();

    if spaces.is_empty() {
        return Err(anyhow::anyhow!("no blog spaces"));
    }

    let mut ctx = Context::new();
    insert_site(&mut ctx, graph, theme);
    insert_nav(&mut ctx, graph);
    ctx.insert("spaces", &spaces);
    ctx.insert("card_specs", &build_card_specs(themes_dir, graph));
    ctx.insert("catalog", &build_card_catalog(themes_dir, theme));
    ctx.insert("card_style_default", &theme_default_card_style(themes_dir, theme));
    engine.render(theme, "blogs_directory.html", &ctx)
}

/// Render the /wikis/ directory page listing all wiki spaces.
pub fn render_wikis_directory(engine: &TemplateEngine, graph: &ContentGraph, themes_dir: &Path) -> Result<String> {
    let theme = graph.config().theme();
    let spaces: Vec<SpaceView> = graph
        .public_spaces()
        .iter()
        .filter(|(_, data)| data.config.space_type == "wiki")
        .map(|(sub_id, data)| {
            let base_path = format!("/wikis/{}", data.slug);
            SpaceView {
                name: data.config.name.clone(),
                base_path: base_path.clone(),
                slug: data.slug.clone(),
                description: data.config.description.clone().unwrap_or_default(),
                post_count: graph.post_count_for_space(*sub_id),
                space_type: "wiki".to_string(),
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
        .collect();

    if spaces.is_empty() {
        return Err(anyhow::anyhow!("no wiki spaces"));
    }

    let mut ctx = Context::new();
    insert_site(&mut ctx, graph, theme);
    insert_nav(&mut ctx, graph);
    ctx.insert("spaces", &spaces);
    ctx.insert("card_specs", &build_card_specs(themes_dir, graph));
    ctx.insert("catalog", &build_card_catalog(themes_dir, theme));
    ctx.insert("card_style_default", &theme_default_card_style(themes_dir, theme));
    engine.render(theme, "wikis_directory.html", &ctx)
}

/// Render the /notes/ directory page listing all notes spaces.
pub fn render_notes_directory(engine: &TemplateEngine, graph: &ContentGraph, themes_dir: &Path) -> Result<String> {
    let theme = graph.config().theme();
    let spaces: Vec<SpaceView> = graph
        .public_spaces()
        .iter()
        .filter(|(_, data)| data.config.space_type == "notes")
        .map(|(sub_id, data)| {
            let base_path = format!("/notes/{}", data.slug);
            SpaceView {
                name: data.config.name.clone(),
                base_path: base_path.clone(),
                slug: data.slug.clone(),
                description: data.config.description.clone().unwrap_or_default(),
                post_count: graph.post_count_for_space(*sub_id),
                space_type: "notes".to_string(),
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
        .collect();

    if spaces.is_empty() {
        return Err(anyhow::anyhow!("no notes spaces"));
    }

    let mut ctx = Context::new();
    insert_site(&mut ctx, graph, theme);
    insert_nav(&mut ctx, graph);
    ctx.insert("spaces", &spaces);
    ctx.insert("card_specs", &build_card_specs(themes_dir, graph));
    ctx.insert("catalog", &build_card_catalog(themes_dir, theme));
    ctx.insert("card_style_default", &theme_default_card_style(themes_dir, theme));
    engine.render(theme, "notes_directory.html", &ctx)
}

fn post_card(graph: &ContentGraph, cid: ContentId) -> PostCard {
    let data = graph.content(cid);
    let url = graph.url_path(cid, &graph.config().base_url);
    let (cat_id, _) = graph.parent_category(cid);
    let (_, space) = graph.parent_space_of_category(cat_id);
    let raw_html = data.compiled_html.as_deref().unwrap_or_default();
    PostCard {
        title: data.frontmatter.title.clone(),
        date: data.frontmatter.date.clone(),
        summary: data.frontmatter.summary.clone().unwrap_or_default(),
        url,
        cover: data.frontmatter.cover.as_deref()
            .map(|c| format!("/media/{}", c))
            .unwrap_or_default(),
        read_time: read_time(raw_html),
        space_name: space.config.name.clone(),
        space_type: space.config.space_type.clone(),
        tags: data.frontmatter.tags.clone(),
    }
}

/// Collect all public posts across all spaces, sorted by date descending.
fn all_public_posts(graph: &ContentGraph) -> Vec<ContentId> {
    let mut posts: Vec<(ContentId, &str)> = graph
        .all_content()
        .into_iter()
        .filter_map(|(cid, space_id, _)| {
            let space = graph.space(space_id);
            if !space.config.is_public() {
                return None;
            }
            let data = graph.content(cid);
            if data.frontmatter.visibility == "public" {
                Some((cid, data.frontmatter.date.as_str()))
            } else {
                None
            }
        })
        .collect();
    posts.sort_by(|a, b| b.1.cmp(a.1));
    posts.into_iter().map(|(cid, _)| cid).collect()
}

/// The hero feed for the HOME, by source. Visibility-safe by construction: it
/// projects ONLY the home's already-computed public-post and public-space lists
/// (`all_public_posts` / `build_spaces_list`, each walked once per render in
/// [`render_home`]) — a private/unlisted blog and a draft/private post can never
/// surface here.
fn home_hero_feed(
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
fn find_post_by_path(graph: &ContentGraph, path: &str) -> Option<ContentId> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 3 {
        return None;
    }
    let (space_slug, cat_slug, post_slug) = (parts[0], parts[1], parts[2]);
    // Find space by slug (few spaces, linear scan is fine)
    let (space_id, _) = graph.spaces().into_iter().find(|(_, s)| s.slug == space_slug)?;
    // O(1) slug lookup within the space
    let cid = graph.find_by_slug_in_space(space_id, post_slug)?;
    // Verify the post is in the expected category
    let (_, cat) = graph.parent_category(cid);
    if cat.slug == cat_slug { Some(cid) } else { None }
}

fn build_spaces_list(graph: &ContentGraph) -> Vec<SpaceView> {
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

/// Build the `card_specs` map for the home render context: theme name →
/// [`CardSpec`] for every installed theme that declares a `[card]` block.
///
/// The generic card partial reads `card_specs[sb.theme]` to render a space's
/// identity card with no theme-name hardcoding; a theme that declares no `[card]`
/// is simply absent from the map, so its spaces fall through to the cover/generic
/// cards. Manifests are read from `themes_dir` (the same source as token-layer
/// resolution); a missing or malformed manifest is skipped (a card is an
/// enhancement, never a hard dependency of the home page rendering).
fn build_card_specs(themes_dir: &Path, graph: &ContentGraph) -> BTreeMap<String, CardSpec> {
    let mut specs = BTreeMap::new();
    for theme in graph.unique_themes() {
        if let Ok(Some(manifest)) = ThemeManifest::load(&themes_dir.join(theme))
            && let Some(card) = manifest.card
        {
            specs.insert(theme.to_string(), card);
        }
    }
    specs
}

/// Build the named CardSpec catalog for the home render context: loads the
/// default home theme's `[cards.*]` TOML blocks and returns the map. The home
/// template's uniform-style grid picks a spec from this map by the section's
/// `card_style` key.
///
/// Error-tolerant in the same spirit as [`build_card_specs`]: a missing or
/// malformed manifest returns an empty map rather than aborting the render.
/// Load a theme's manifest plus every manifest it inherits, ordered root-first so
/// a child theme's declarations override its parent's on merge. Cycle-guarded.
///
/// This is how an inheriting theme — which declares no `[cards.*]`/`[sections.*]`
/// of its own — picks up the built-ins from its base, the same base+delta
/// inheritance the DTCG token layers use. Without it a child-theme space resolves
/// an empty catalog and renders its sections/cards blank.
fn load_manifest_chain(themes_dir: &Path, theme: &str) -> Vec<ThemeManifest> {
    let mut chain = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut current = Some(theme.to_string());
    while let Some(name) = current {
        if !seen.insert(name.clone()) {
            break; // inheritance cycle — stop walking
        }
        let Some(manifest) = ThemeManifest::load(&themes_dir.join(&name)).ok().flatten() else {
            break;
        };
        current = manifest.inherits.clone();
        chain.push(manifest);
    }
    chain.reverse(); // root-first, so a child theme overrides its parent on merge
    chain
}

fn build_card_catalog(themes_dir: &Path, theme: &str) -> BTreeMap<String, CardSpec> {
    let mut catalog = BTreeMap::new();
    for manifest in load_manifest_chain(themes_dir, theme) {
        catalog.extend(manifest.cards);
    }
    catalog
}

/// The theme's default card style — the cascade root a container falls back to
/// when it sets no `card_style`. Read from `[components.cards].image_style` and
/// validated against the catalog: a catalog key is used as-is; a legacy chrome
/// value (none/banner/tint/cutout) or anything not in the catalog falls back to
/// `dominant`. So the theme declares its default, but the catalog stays the
/// single source of truth for what actually renders.
fn theme_default_card_style(themes_dir: &Path, theme: &str) -> String {
    let Some(manifest) = ThemeManifest::load(&themes_dir.join(theme)).ok().flatten() else {
        return "dominant".to_string();
    };
    match manifest.components.get("cards").and_then(|c| c.get("image_style")) {
        Some(key) if manifest.cards.contains_key(key) => key.clone(),
        _ => "dominant".to_string(),
    }
}

/// The named card styles a theme's catalog offers, for the CMS picker: every
/// `[cards.*]` key plus whether it renders a visual body (a `visual` slot) or is
/// text-only. The catalog is the single source of truth — the picker lists
/// exactly these, so a theme that ships a new style is offered automatically and
/// the render routes to it without a hardcoded mapping.
pub fn theme_card_styles(themes_dir: &Path, theme: &str) -> Vec<(String, bool)> {
    build_card_catalog(themes_dir, theme)
        .into_iter()
        .map(|(key, spec)| {
            let has_body = spec.slots.iter().any(|slot| slot.source == CardSource::Visual);
            (key, has_body)
        })
        .collect()
}

/// One card style's `CardSpec` from the theme's `[cards.*]` catalog, or None.
pub fn theme_card_spec(themes_dir: &Path, theme: &str, key: &str) -> Option<CardSpec> {
    build_card_catalog(themes_dir, theme).remove(key)
}

/// The CSS block an authored/built-in card style owns in `static/style.css`,
/// or an empty string if the style has no marker block (e.g. an inline-only style).
pub fn read_card_css(themes_dir: &Path, theme: &str, key: &str) -> String {
    let css_path = themes_dir.join(theme).join("static/style.css");
    let Ok(css) = std::fs::read_to_string(css_path) else { return String::new() };
    let open = format!("/* >>> sakka-card:{key} */");
    let close = format!("/* <<< sakka-card:{key} */");
    super::card_blocks::extract_block(&css, &open, &close).unwrap_or_default()
}

// ── Post-section style catalog (Increment 3) — the section analogue of the card
//    catalog above. A `posts` section picks a style by `section_style`; the
//    generic `section.html` renders the container + per-post items from the spec.

/// The theme's `[sections.*]` catalog, resolved across the inheritance chain so a
/// child theme inherits its base's built-ins (see [`load_manifest_chain`]).
fn build_section_catalog(themes_dir: &Path, theme: &str) -> BTreeMap<String, SectionSpec> {
    let mut catalog = BTreeMap::new();
    for manifest in load_manifest_chain(themes_dir, theme) {
        catalog.extend(manifest.sections);
    }
    catalog
}

/// One section style's `SectionSpec` from the `[sections.*]` catalog, or None.
pub fn theme_section_spec(themes_dir: &Path, theme: &str, key: &str) -> Option<SectionSpec> {
    build_section_catalog(themes_dir, theme).remove(key)
}

/// The named section styles a theme's catalog offers, for the CMS picker (every
/// `[sections.*]` key, sorted). The catalog is the single source of truth.
pub fn theme_section_styles(themes_dir: &Path, theme: &str) -> Vec<String> {
    build_section_catalog(themes_dir, theme).into_keys().collect()
}

/// The CSS block a section style owns in `static/style.css` (the
/// `/* >>> sakka-section:<key> */` block), or an empty string if none.
pub fn read_section_css(themes_dir: &Path, theme: &str, key: &str) -> String {
    let css_path = themes_dir.join(theme).join("static/style.css");
    let Ok(css) = std::fs::read_to_string(css_path) else { return String::new() };
    let open = format!("/* >>> sakka-section:{key} */");
    let close = format!("/* <<< sakka-section:{key} */");
    super::card_blocks::extract_block(&css, &open, &close).unwrap_or_default()
}

// ── Hero catalog (Inc 1) — the two-layer analogue of the section catalog. A
//    `hero` section picks an inner style (`[heroes.*]`) + an outer decorator
//    (`[hero_decorators.*]`); `partials/hero.html` renders them.

fn build_hero_catalog(themes_dir: &Path, theme: &str) -> BTreeMap<String, HeroSpec> {
    let mut catalog = BTreeMap::new();
    for manifest in load_manifest_chain(themes_dir, theme) {
        catalog.extend(manifest.heroes);
    }
    catalog
}

fn build_hero_decorator_catalog(themes_dir: &Path, theme: &str) -> BTreeMap<String, HeroDecoratorSpec> {
    let mut catalog = BTreeMap::new();
    for manifest in load_manifest_chain(themes_dir, theme) {
        catalog.extend(manifest.hero_decorators);
    }
    catalog
}

/// One hero style's `HeroSpec`, or None.
pub fn theme_hero_spec(themes_dir: &Path, theme: &str, key: &str) -> Option<HeroSpec> {
    build_hero_catalog(themes_dir, theme).remove(key)
}

/// Hero styles for the picker: `(key, mode)` where mode is `"carousel"`/`"focus"`.
pub fn theme_hero_styles(themes_dir: &Path, theme: &str) -> Vec<(String, String)> {
    build_hero_catalog(themes_dir, theme)
        .into_iter()
        .map(|(k, s)| (k, s.mode.as_str().to_string()))
        .collect()
}

/// Hero decorators for the picker: `(key, accepts_image)`.
pub fn theme_hero_decorators(themes_dir: &Path, theme: &str) -> Vec<(String, bool)> {
    build_hero_decorator_catalog(themes_dir, theme)
        .into_iter()
        .map(|(k, d)| (k, d.accepts_image))
        .collect()
}

/// The CSS block a hero style owns (`/* >>> sakka-hero:<key> */`), or "".
pub fn read_hero_css(themes_dir: &Path, theme: &str, key: &str) -> String {
    let css_path = themes_dir.join(theme).join("static/style.css");
    let Ok(css) = std::fs::read_to_string(css_path) else { return String::new() };
    let open = format!("/* >>> sakka-hero:{key} */");
    let close = format!("/* <<< sakka-hero:{key} */");
    super::card_blocks::extract_block(&css, &open, &close).unwrap_or_default()
}

/// The CSS block a hero decorator owns (`/* >>> sakka-hero-deco:<key> */`), or "".
pub fn read_hero_deco_css(themes_dir: &Path, theme: &str, key: &str) -> String {
    let css_path = themes_dir.join(theme).join("static/style.css");
    let Ok(css) = std::fs::read_to_string(css_path) else { return String::new() };
    let open = format!("/* >>> sakka-hero-deco:{key} */");
    let close = format!("/* <<< sakka-hero-deco:{key} */");
    super::card_blocks::extract_block(&css, &open, &close).unwrap_or_default()
}

/// A self-contained sample cover (an inline gradient) so preview tiles need no
/// media fixture and every theme renders comparably.
const SAMPLE_CARD_COVER: &str = "data:image/svg+xml,%3Csvg%20xmlns='http://www.w3.org/2000/svg'%20width='480'%20height='320'%3E%3Cdefs%3E%3ClinearGradient%20id='g'%20x1='0'%20y1='0'%20x2='1'%20y2='1'%3E%3Cstop%20offset='0'%20stop-color='%233a7bd5'/%3E%3Cstop%20offset='1'%20stop-color='%233aa17e'/%3E%3C/linearGradient%3E%3C/defs%3E%3Crect%20width='480'%20height='320'%20fill='url(%23g)'/%3E%3C/svg%3E";

/// The sample space (`sb`) the card preview renders against. A self-contained
/// blog space with an inline-gradient cover, so a preview needs no media fixture
/// and every theme/style renders comparably. Shared by the catalog-style tile
/// and the editor's ad-hoc live preview.
fn card_preview_sample_sb() -> serde_json::Value {
    serde_json::json!({
        "name": "Sample Space",
        "description": "A short tagline appears here",
        "base_path": "/sample",
        "space_type": "blog",
        "card_visual": { "kind": "cover", "src": SAMPLE_CARD_COVER },
        "card_label": "Featured",
        "accent_color": "",
        "post_count": 12,
        "latest_post": { "title": "A recent post", "date": "2026-06-15" },
    })
}

/// Wrap a rendered card into the self-contained preview page shared by the
/// catalog-style tile and the editor's live preview.
///
/// Inlines the theme's source CSS (rather than linking `/static/themes/<theme>/`,
/// which serves the BUILD OUTPUT — a freshly created or just-edited theme has no
/// stylesheet there yet and would render unstyled), defines the `#sakka-goo`
/// filter the `custom` style needs, and constrains/centers the `.space-grid` so
/// the card sits at a representative width. `extra_css` is appended *after* the
/// inlined theme CSS, so the editor can pass the in-progress card CSS and have it
/// override any saved rules for the same style.
/// Neutralize any `</style` sequence in CSS bound for an inline `<style>` block so
/// it cannot close the tag and break out into markup. `\3c` is the CSS escape for
/// `<`, so a rule still parses identically (a literal `</style>` inside a
/// `content: "…"` string round-trips) while the HTML parser never sees `</style`.
/// The preview inlines the theme's `style.css` + the in-progress card CSS; without
/// this, admin-authored CSS containing `</style>` injects DOM into the same-origin
/// preview page. The strict CSP blocks scripts, but the breakout is closed here at
/// the source rather than leaning on CSP alone.
fn neutralize_style_close(css: &str) -> std::borrow::Cow<'_, str> {
    static STYLE_CLOSE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)</(style)").unwrap());
    STYLE_CLOSE_RE.replace_all(css, r"\3c/$1")
}

/// Wrap `inner_html` into a minimal self-contained preview page.
///
/// Used by both the card and section preview paths. Card callers pass
/// `<div class=\"space-grid space-grid--{style}\">{card_html}</div>` as
/// `inner_html` so the card output is byte-identical to before; section callers
/// pass the rendered `section.html` fragment directly (it already emits its own
/// `.section.section--<style>` container).
///
/// Inlines the theme's source CSS rather than linking `/static/themes/<theme>/`
/// (which only exists after a build), defines the `#sakka-goo` filter, and
/// constrains the `.space-grid` for card previews. `extra_css` is appended after
/// the theme CSS so in-progress edits win.
fn wrap_preview_page(
    inner_html: &str,
    style_css: &str,
    anim_css: &str,
    extra_css: &str,
) -> String {
    // The three CSS inputs are theme- or author-supplied; neutralize any `</style`
    // before inlining so it can't close the tag. The static blocks below are
    // engine-controlled and need no escaping.
    let style_css = neutralize_style_close(style_css);
    let anim_css = neutralize_style_close(anim_css);
    let extra_css = neutralize_style_close(extra_css);
    format!(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<style>{style_css}</style>\
<style>{anim_css}</style>\
<style>{extra_css}</style>\
<style>html,body{{margin:0;background:var(--bg,#f6f7f9)}}body{{padding:16px;box-sizing:border-box}}\
.space-grid{{display:block;width:100%}}</style></head><body>\
<svg style=\"position:absolute;width:0;height:0\" aria-hidden=\"true\">\
<filter id=\"sakka-goo\" color-interpolation-filters=\"sRGB\">\
<feGaussianBlur in=\"SourceGraphic\" stdDeviation=\"6\" result=\"b\"/>\
<feColorMatrix in=\"b\" type=\"matrix\" values=\"1 0 0 0 0  0 1 0 0 0  0 0 1 0 0  0 0 0 26 -13\" result=\"g\"/>\
<feComposite in=\"SourceGraphic\" in2=\"g\" operator=\"atop\"/></filter></svg>\
{inner_html}</body></html>"
    )
}

// Keep the old name as a thin shim so the existing card callers stay unchanged.
// Card previews still wrap the card in the `.space-grid` div; section previews
// bypass this and call `wrap_preview_page` directly with the section fragment.
fn wrap_card_preview_page(
    style: &str,
    card_html: &str,
    style_css: &str,
    anim_css: &str,
    extra_css: &str,
) -> String {
    let inner = format!("<div class=\"space-grid space-grid--{style}\">{card_html}</div>");
    wrap_preview_page(&inner, style_css, anim_css, extra_css)
}

/// Read a theme's source `style.css` + `card-animations.css` for inlining into a
/// preview page. Missing files yield empty strings (an unbuilt/partial theme
/// still previews, just without those rules).
fn read_theme_preview_css(themes_dir: &Path, theme: &str) -> (String, String) {
    let theme_dir = themes_dir.join(theme);
    let style_css = std::fs::read_to_string(theme_dir.join("static/style.css")).unwrap_or_default();
    let anim_css = std::fs::read_to_string(theme_dir.join("static/card-animations.css")).unwrap_or_default();
    (style_css, anim_css)
}

/// Render one sample card in `style` for the CMS picker's live preview tile: the
/// real `card.html` partial with a synthetic sample space, wrapped in a minimal
/// self-contained page that links the theme's CSS (and inlines the goo filter
/// the `custom` style needs). Each picker tile is an iframe of this, so a tile
/// is exactly the card a visitor would see. `theme` must already be a validated
/// slug (the caller's boundary); `style` is validated here against the catalog.
pub fn render_card_style_preview(themes_dir: &Path, theme: &str, style: &str) -> Result<String> {
    let card = build_card_catalog(themes_dir, theme)
        .remove(style)
        .ok_or_else(|| anyhow::anyhow!("unknown card style '{style}' for theme '{theme}'"))?;
    let engine = TemplateEngine::load_cached(themes_dir, theme)?;

    let mut ctx = Context::new();
    ctx.insert("site", &serde_json::json!({ "base_url": "" }));
    ctx.insert("card", &card);
    ctx.insert("sb", &card_preview_sample_sb());
    let card_html = engine.render(theme, "partials/cards/card.html", &ctx)?;

    let (style_css, anim_css) = read_theme_preview_css(themes_dir, theme);
    Ok(wrap_card_preview_page(style, &card_html, &style_css, &anim_css, ""))
}

/// Render the editor's live preview from an **in-progress** card: the same
/// self-contained preview page as [`render_card_style_preview`], but driven by a
/// caller-supplied [`CardSpec`] + raw CSS rather than the theme's saved catalog.
///
/// The editor POSTs the current `{spec, css}` on every (debounced) change, so the
/// preview reflects unsaved edits — including a brand-new card that isn't on disk
/// yet. The spec's `style` is forced to `key` so the card root carries
/// `space-card--<key>` and the inlined CSS targets it; `card_css` is appended
/// after the theme's saved CSS so the in-progress rules win. The theme's source
/// `style.css`/`card-animations.css` are still inlined underneath so the card
/// inherits the theme's base look while the editor overrides the per-style block.
///
/// `theme` and `key` must already be validated slugs (the caller's boundary);
/// `CardSpec` deserialization enforces the source/region/effect allowlists.
pub fn render_card_preview_adhoc(
    themes_dir: &Path,
    theme: &str,
    key: &str,
    spec: &CardSpec,
    card_css: &str,
) -> Result<String> {
    let engine = TemplateEngine::load_cached(themes_dir, theme)?;

    // Force the style hook to the live key so the rendered card root is
    // `space-card--<key>` and the in-progress CSS (which targets that selector)
    // applies — independent of whatever `style` the editor happened to send.
    let mut card = spec.clone();
    card.style = key.to_string();

    let mut ctx = Context::new();
    ctx.insert("site", &serde_json::json!({ "base_url": "" }));
    ctx.insert("card", &card);
    ctx.insert("sb", &card_preview_sample_sb());
    let card_html = engine.render(theme, "partials/cards/card.html", &ctx)?;

    let (style_css, anim_css) = read_theme_preview_css(themes_dir, theme);
    // Append the in-progress card CSS after the theme's saved CSS so it overrides
    // any saved `.space-card--<key>` rules for the same style.
    Ok(wrap_card_preview_page(key, &card_html, &style_css, &anim_css, card_css))
}

// ── Section preview (the section analogue of the card preview above) ─────────

/// 2–3 self-contained sample posts for the section preview: no media fixture
/// required — the cover is an inline gradient, so every theme renders comparably.
fn section_preview_sample() -> serde_json::Value {
    serde_json::json!([
        {
            "url": "/b/blog/hello-world/",
            "cover": SAMPLE_CARD_COVER,
            "title": "Hello World",
            "summary": "A short summary of the first sample post.",
            "tags": ["rust", "web"],
            "date": "2026-06-15",
            "read_time": 3,
            "space_name": "Sample Blog",
        },
        {
            "url": "/b/blog/second-post/",
            "cover": SAMPLE_CARD_COVER,
            "title": "Second Post",
            "summary": "Another short summary for the section layout.",
            "tags": ["design"],
            "date": "2026-06-10",
            "read_time": 5,
            "space_name": "Sample Blog",
        },
        {
            "url": "/b/blog/third-post/",
            "cover": SAMPLE_CARD_COVER,
            "title": "Third Post",
            "summary": "A third sample entry so the grid has something to wrap.",
            "tags": ["css"],
            "date": "2026-06-01",
            "read_time": 2,
            "space_name": "Sample Blog",
        },
    ])
}

/// Sample `FeaturedItem` values for hero preview rendering (style/decorator pickers
/// and unit tests). Shape mirrors `FeaturedItem` (`cover`, `title`, `kicker`,
/// `link`, `date`, `summary`).
fn hero_preview_sample() -> serde_json::Value {
    serde_json::json!([
        {
            "cover": SAMPLE_CARD_COVER,
            "title": "Hello World",
            "kicker": "rust",
            "link": "/b/blog/hello-world/",
            "date": "2026-06-15",
            "summary": "A short summary of the first sample post.",
        },
        {
            "cover": SAMPLE_CARD_COVER,
            "title": "Second Post",
            "kicker": "design",
            "link": "/b/blog/second-post/",
            "date": "2026-06-10",
            "summary": "Another short summary for the section layout.",
        },
        {
            "cover": SAMPLE_CARD_COVER,
            "title": "Third Post",
            "kicker": "css",
            "link": "/b/blog/third-post/",
            "date": "2026-06-01",
            "summary": "A third sample entry so the grid has something to wrap.",
        },
    ])
}

/// Render one sample section in `style` for the CMS picker's live preview tile:
/// the real `section.html` partial with synthetic sample posts, wrapped in a
/// minimal self-contained page. Each picker tile is an iframe of this, so a tile
/// shows exactly what a visitor would see. `theme` and `style` must already be
/// validated slugs (the caller's boundary); `style` is validated here against the
/// catalog.
pub fn render_section_style_preview(themes_dir: &Path, theme: &str, style: &str) -> Result<String> {
    let section_spec = build_section_catalog(themes_dir, theme)
        .remove(style)
        .ok_or_else(|| anyhow::anyhow!("unknown section style '{style}' for theme '{theme}'"))?;
    let engine = TemplateEngine::load_cached(themes_dir, theme)?;

    let slots = serde_json::to_value(&section_spec.slots)?;
    let mut ctx = Context::new();
    ctx.insert("site", &serde_json::json!({ "base_url": "" }));
    ctx.insert("section", &serde_json::json!({
        "style": section_spec.style,
        "slots": slots,
        "posts": section_preview_sample(),
    }));
    let section_html = engine.render(theme, "partials/section.html", &ctx)?;

    let (style_css, anim_css) = read_theme_preview_css(themes_dir, theme);
    Ok(wrap_preview_page(&section_html, &style_css, &anim_css, ""))
}

/// Render the editor's live preview from an **in-progress** section: the same
/// self-contained preview page as [`render_section_style_preview`], but driven by
/// a caller-supplied [`SectionSpec`] + raw CSS rather than the theme's saved
/// catalog.
///
/// The spec's `style` is forced to `key` so the section container carries
/// `section--<key>` and the inlined CSS targets it; `section_css` is appended
/// after the theme's saved CSS so in-progress rules win. `theme` and `key` must
/// already be validated slugs (the caller's boundary); `SectionSpec`
/// deserialization enforces the source/region/effect allowlists.
pub fn render_section_preview_adhoc(
    themes_dir: &Path,
    theme: &str,
    key: &str,
    spec: &SectionSpec,
    section_css: &str,
) -> Result<String> {
    let engine = TemplateEngine::load_cached(themes_dir, theme)?;

    // Force the style hook to the live key so the container is `section--<key>`
    // and the in-progress CSS (which targets that selector) applies.
    let mut section = spec.clone();
    section.style = key.to_string();

    let slots = serde_json::to_value(&section.slots)?;
    let mut ctx = Context::new();
    ctx.insert("site", &serde_json::json!({ "base_url": "" }));
    ctx.insert("section", &serde_json::json!({
        "style": section.style,
        "slots": slots,
        "posts": section_preview_sample(),
    }));
    let section_html = engine.render(theme, "partials/section.html", &ctx)?;

    let (style_css, anim_css) = read_theme_preview_css(themes_dir, theme);
    // Append the in-progress section CSS after the theme's saved CSS so it
    // overrides any saved `.section--<key>` rules for the same style.
    Ok(wrap_preview_page(&section_html, &style_css, &anim_css, section_css))
}

/// Normalize a stored media reference into a template-ready `src`. A stored
/// value is either a bare local filename (needs the site's `/media/` mount
/// prepended) or already resolvable as-is: an absolute URL from an S3/CDN
/// media backend (`{backend_base_url}/{filename}`, e.g.
/// `https://cdn.example.com/x.png`) or a root-relative path. Mirrors the JS
/// `mediaUrl` passthrough in `static/backgrounds.js` and
/// `web/src/editor/coverUrl.ts`'s `reconstructCoverUrl`. Tolerates a legacy
/// `media/`-prefixed stored value (stripped before the check, so it is never
/// re-prefixed into a 404ing `/media/media/…`). Empty input stays empty, so
/// an absent image doesn't turn into a bogus `/media/` src.
fn normalize_media_src(value: &str) -> String {
    let stripped = value.strip_prefix("media/").unwrap_or(value);
    if stripped.is_empty()
        || stripped.starts_with("http://")
        || stripped.starts_with("https://")
        || stripped.starts_with('/')
    {
        stripped.to_string()
    } else {
        format!("/media/{stripped}")
    }
}

/// Rewrite a hero section's `hero_image` prop in place through
/// [`normalize_media_src`], so every prop-assembly path (home sections, space
/// sections, the hero-fragment preview) feeds `partials/hero.html` an
/// already-resolved mascot `src` and the template just renders it verbatim —
/// the same contract `item.cover` already has. A no-op when `hero_image` is
/// absent or not a string.
fn normalize_hero_image_prop(props: &mut HashMap<String, serde_json::Value>) {
    if let Some(img) = props.get("hero_image").and_then(|v| v.as_str()) {
        let normalized = normalize_media_src(img);
        props.insert("hero_image".to_string(), serde_json::Value::String(normalized));
    }
}

/// Render the real `partials/hero.html` with a section's props + sample items,
/// returning the BARE hero fragment (no page wrapper) — the editor splices it
/// into its own preview doc. Generalizes the gallery preview to the full section
/// config (decorator / mascot / sidebar_bg / top_bar). `theme` must be a
/// validated slug; an unknown/empty `hero_style` falls back to any catalog hero.
pub fn render_hero_fragment(themes_dir: &Path, theme: &str, props: &serde_json::Value) -> Result<String> {
    let requested = props.get("hero_style").and_then(|v| v.as_str()).unwrap_or("");
    let (style, mode, slots) = resolve_hero(requested, &build_hero_catalog(themes_dir, theme))
        .ok_or_else(|| anyhow::anyhow!("no hero styles for theme '{theme}'"))?;
    let engine = TemplateEngine::load_cached(themes_dir, theme)?;
    let mut props = props.clone();
    if let Some(obj) = props.as_object_mut() {
        if let Some(img) = obj.get("hero_image").and_then(|v| v.as_str()) {
            let normalized = normalize_media_src(img);
            obj.insert("hero_image".to_string(), serde_json::Value::String(normalized));
        }
    }
    let mut ctx = Context::new();
    ctx.insert("site", &serde_json::json!({ "base_url": "" }));
    ctx.insert("space", &serde_json::json!({ "name": "Sample Space", "base_path": "", "description": "" }));
    ctx.insert("categories", &Vec::<serde_json::Value>::new());
    ctx.insert("section", &serde_json::json!({
        "section_type": "hero", "style": style, "mode": mode,
        "slots": serde_json::to_value(&slots)?, "items": hero_preview_sample(),
        "props": props,
    }));
    engine.render(theme, "partials/hero.html", &ctx)
}

/// Render one hero style against sample posts, self-contained, for picker tiles.
pub fn render_hero_style_preview(themes_dir: &Path, theme: &str, style: &str) -> Result<String> {
    // Guard: the gallery preview is for a KNOWN style; keep the strict error.
    if !build_hero_catalog(themes_dir, theme).contains_key(style) {
        anyhow::bail!("unknown hero style '{style}' for theme '{theme}'");
    }
    let props = serde_json::json!({ "hero_style": style, "decorator": "", "top_bar": false });
    let html = render_hero_fragment(themes_dir, theme, &props)?;
    let (style_css, anim_css) = read_theme_preview_css(themes_dir, theme);
    Ok(wrap_preview_page(&html, &style_css, &anim_css, ""))
}

/// Render the `rune` (or any) decorator wrapping a neutral focus hero, for the
/// decorator picker tiles.
pub fn render_hero_decorator_preview(themes_dir: &Path, theme: &str, key: &str) -> Result<String> {
    if !build_hero_decorator_catalog(themes_dir, theme).contains_key(key) {
        anyhow::bail!("unknown hero decorator '{key}' for theme '{theme}'");
    }
    let heroes = build_hero_catalog(themes_dir, theme);
    let (hstyle, spec) = heroes.iter().find(|(_, s)| s.mode == crate::render::manifest::HeroMode::Focus)
        .or_else(|| heroes.iter().next())
        .map(|(k, s)| (k.clone(), s.clone()))
        .ok_or_else(|| anyhow::anyhow!("no hero style to preview decorator against"))?;
    let engine = TemplateEngine::load_cached(themes_dir, theme)?;
    let slots = serde_json::to_value(&spec.slots)?;
    let mode = spec.mode.as_str().to_string();
    let mut ctx = Context::new();
    ctx.insert("site", &serde_json::json!({ "base_url": "" }));
    ctx.insert("space", &serde_json::json!({ "name": "Sample Space", "base_path": "", "description": "" }));
    ctx.insert("categories", &Vec::<serde_json::Value>::new());
    ctx.insert("section", &serde_json::json!({
        "section_type": "hero", "style": hstyle, "mode": mode,
        "slots": slots, "items": hero_preview_sample(),
        "props": { "decorator": key, "top_bar": true },
    }));
    let html = engine.render(theme, "partials/hero.html", &ctx)?;
    let (style_css, anim_css) = read_theme_preview_css(themes_dir, theme);
    Ok(wrap_preview_page(&html, &style_css, &anim_css, ""))
}

/// Render the home page's spaces section for the theme editor's live preview: the
/// real `home_spaces.html` partial against a fixed set of sample spaces and the
/// theme's catalog, so the preview's space cards are byte-identical to what the
/// production home emits — there is no hand-written fixture left to drift. Returns
/// just the `<section class="home-spaces">` fragment, spliced into the preview page
/// by the CMS. The sample spaces carry no cover (`kind: "none"`), so each renders
/// the theme-skinned nameplate — what a freshly created space shows. `theme` must
/// already be a validated slug (the caller's boundary).
pub fn render_home_spaces_preview(themes_dir: &Path, theme: &str) -> Result<String> {
    let catalog = build_card_catalog(themes_dir, theme);
    let default_style = theme_default_card_style(themes_dir, theme);
    let engine = TemplateEngine::load_cached(themes_dir, theme)?;

    let sample = |name: &str, tagline: &str, space_type: &str, slug: &str, count: u64| {
        serde_json::json!({
            "name": name,
            "slug": slug,
            "description": tagline,
            "base_path": format!("/{slug}"),
            "space_type": space_type,
            "theme": "",
            "card_visual": { "kind": "none" },
            "card_label": "",
            "accent_color": "",
            "post_count": count,
            "latest_post": { "title": "A recent post", "date": "Mar 15, 2026" },
        })
    };
    let spaces = vec![
        sample("Blog", "Thoughts on technology and design", "blog", "blog", 12),
        sample("Knowledge Base", "Documentation and guides", "wiki", "wiki", 24),
        sample("Field Notes", "Short-form notes and links", "notes", "notes", 8),
    ];

    let mut ctx = Context::new();
    ctx.insert("site", &serde_json::json!({ "base_url": "" }));
    ctx.insert("card_style_default", &default_style);
    ctx.insert("catalog", &catalog);
    // No per-theme [card] overrides in the sample (sb.theme is empty), so every
    // card resolves through the container's chosen catalog style.
    ctx.insert("card_specs", &serde_json::json!({}));
    ctx.insert("section", &serde_json::json!({
        "card_style": "",
        "spaces": spaces,
    }));

    engine.render(theme, "partials/home_spaces.html", &ctx)
}

/// Validate a home section's `layout` against the fixed preset set. Unknown or
/// absent → "cards" (the default grid), so a junk value can never leak into the
/// `data-layout` attribute or change an existing homepage.
fn resolve_home_layout(sec: &serde_json::Value) -> String {
    sec.get("layout")
        .and_then(|v| v.as_str())
        .filter(|s| matches!(*s, "cards" | "magazine" | "masonry" | "list" | "broadsheet"))
        .unwrap_or("cards")
        .to_string()
}

fn resolve_home_sections(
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
            let bg_color = sec.get("bg_color").and_then(|v| v.as_str()).map(String::from);
            let full_bleed = sec.get("full_bleed").and_then(|v| v.as_bool()).unwrap_or(false);
            let sticky = sec.get("sticky").and_then(|v| v.as_bool()).unwrap_or(false);
            let sticky_height = sec.get("sticky_height").and_then(|v| v.as_str()).map(String::from);
            match section_type.as_str() {
                "hero" => {
                    let requested = sec.get("hero_style").and_then(|v| v.as_str()).unwrap_or("");
                    let (style, mode, _slots) = match resolve_hero(requested, &hero_catalog) {
                        Some((s, m, sl)) => (Some(s), Some(m), sl),
                        None => (None, None, vec![]),
                    };
                    let source = sec.get("source").and_then(|v| v.as_str()).unwrap_or("spaces");
                    let limit = sec.get("limit").and_then(|v| v.as_u64()).unwrap_or(5) as usize;
                    let items = home_hero_feed(graph, all_posts, spaces_list, source, limit);
                    let mut props: HashMap<String, serde_json::Value> = sec.as_object()
                        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                        .unwrap_or_default();
                    normalize_hero_image_prop(&mut props);
                    Some(HomeSectionView {
                        section_type,
                        title: None, subtitle: None, cta_text: None, cta_url: None,
                        bg_image: None, bg_color, full_bleed, sticky,
                        sticky_height: sticky_height.clone(),
                        body: None, posts: vec![], spaces: vec![], card_style: String::new(),
                        layout: String::new(),
                        style, mode, props, items,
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
                        let slugs: Vec<&str> = sec.get("slugs")
                            .and_then(|v| v.as_array())
                            .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
                            .unwrap_or_default();

                        slugs
                            .iter()
                            .filter_map(|slug| find_post_by_path(graph, slug))
                            .map(|cid| post_card(graph, cid))
                            .collect()
                    } else {
                        let count = sec.get("count")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(6) as usize;
                        let space_filter = sec.get("space")
                            .and_then(|v| v.as_str());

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
                        style: None, mode: None, props: HashMap::new(), items: vec![],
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
                    card_style: sec.get("card_style")
                        .and_then(|v| v.as_str())
                        .unwrap_or("standard")
                        .to_string(),
                    layout: resolve_home_layout(&sec),
                    style: None, mode: None, props: HashMap::new(), items: vec![],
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
                    style: None, mode: None, props: HashMap::new(), items: vec![],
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

/// Shared body for [`render_home`] and [`render_home_preview`].
///
/// When `chrome` is `Some`, the six editable site-chrome fields are overridden
/// with the editor's unsaved values (the rest of `SiteView` — title, base_url,
/// license — stays as the saved site identity).
///
/// When `mode` is `Some`, a `data-theme`-forcing `<script>` is appended before
/// `</body>` so the admin's chosen light/dark preference wins over any stored
/// visitor preference.
fn render_home_inner(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    themes_dir: &Path,
    sections_json: &str,
    chrome: Option<&PreviewChrome>,
    mode: Option<&str>,
) -> Result<String> {
    let theme = graph.config().home_theme();
    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, "homepage");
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
    let sections = resolve_home_sections(graph, sections_json, themes_dir, theme, &all_posts, &spaces_list);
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
    ctx.insert("card_style_default", &theme_default_card_style(themes_dir, theme));
    // The shared hero partial reads `space.name` (brand) + `categories` (band nav).
    // The home has neither, so provide the site as the brand and no category nav.
    ctx.insert("space", &serde_json::json!({ "name": graph.config().title, "base_path": "" }));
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
    render_home_inner(engine, graph, themes_dir, sections_json, Some(chrome), Some(mode))
}

/// Render the homepage. Always the production `home.html` template — the
/// server-side Portal preview renders this same entry point so a preview is
/// exactly what visitors see.
pub fn render_home(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    themes_dir: &Path,
    sections_json: &str,
) -> Result<String> {
    render_home_inner(engine, graph, themes_dir, sections_json, None, None)
}

pub fn render_space_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    themes_dir: &Path,
    space: SpaceId,
) -> Result<String> {
    let space_type = graph.space(space).config.space_type.clone();
    match space_type.as_str() {
        "wiki" if engine.has_template(theme_for_space(graph, space), "wiki_index.html") => {
            render_wiki_index(engine, graph, space)
        }
        "notes" if engine.has_template(theme_for_space(graph, space), "notes_index.html") => {
            render_notes_index(engine, graph, space)
        }
        _ => render_blog_space_index(engine, graph, themes_dir, space),
    }
}

/// Convert toml::Value props to serde_json::Value for Tera context.
fn toml_props_to_json(
    props: &HashMap<String, toml::Value>,
) -> HashMap<String, serde_json::Value> {
    props
        .iter()
        .filter_map(|(k, v)| {
            serde_json::to_value(v).ok().map(|jv| (k.clone(), jv))
        })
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
fn resolve_section_style(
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
    let slots = catalog.get(&key).map(|s| s.slots.clone()).unwrap_or_default();
    Some((key, slots))
}

/// Resolve a hero section's inner style against the `[heroes.*]` catalog. Returns
/// `(style_key, mode, slots)`. An unknown/missing `hero_style` falls back to any
/// available hero, so a renamed style never blanks the hero. `None` only when the
/// catalog is empty. Takes the requested key (the caller extracts it from toml or
/// JSON props) so it serves both the space and the home.
fn resolve_hero(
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
fn allocate_posts_to_sections(
    sections: &[crate::content::space::Section],
    mut posts: Vec<PostView>,
    catalog: &BTreeMap<String, SectionSpec>,
    hero_catalog: &BTreeMap<String, crate::render::manifest::HeroSpec>,
) -> Vec<SectionView> {
    sections
        .iter()
        .map(|sec| {
            let demand = section_post_demand(sec);
            let allocated = match demand {
                Some(0) => Vec::new(),
                Some(n) => {
                    let take = n.min(posts.len());
                    posts.drain(..take).collect()
                }
                None => std::mem::take(&mut posts), // all remaining
            };
            let (style, mode, slots, items) = if sec.section_type == "hero" {
                let requested = sec.props.get("hero_style").and_then(|v| v.as_str()).unwrap_or("");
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

fn render_blog_space_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    themes_dir: &Path,
    space: SpaceId,
) -> Result<String> {
    let theme = theme_for_space(graph, space);
    let space_data = graph.space(space);

    // Resolve sections from config (sections > layout preset > "cards")
    let sections = resolve_sections(&space_data.config);

    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, &space_scope(&space_data.slug));
    insert_nav(&mut ctx, graph);
    let prefix = type_prefix(&space_data.config.space_type);
    let base_path = format!("/{}/{}", prefix, space_data.slug);
    ctx.insert(
        "space",
        &SpaceView {
            name: space_data.config.name.clone(),
            base_path: base_path.clone(),
            slug: space_data.slug.clone(),
            description: space_data.config.description.clone().unwrap_or_default(),
            post_count: graph.post_count_for_space(space),
            space_type: space_data.config.space_type.clone(),
            latest_post: latest_post_preview(graph, space),
            cover: space_data.config.cover.clone().unwrap_or_default(),
            cover_video: space_data.config.cover_video.clone().unwrap_or_default(),
            cover_focal: space_data.config.cover_focal.clone().unwrap_or_default(),
            theme: space_data.config.theme.clone().unwrap_or_default(),
            card_label: space_data.config.card_label.clone().unwrap_or_default(),
            accent_color: space_data.config.accent_color.clone().unwrap_or_default(),
            card_visual: resolve_card_visual(&space_data.config, &base_path),
        },
    );
    ctx.insert(
        "categories",
        &graph
            .categories_of(space)
            .iter()
            .map(|(cat_id, data)| CategoryView {
                name: data.config.name.clone(),
                slug: data.slug.clone(),
                description: data.config.description.clone().unwrap_or_default(),
                post_count: graph.post_count_for_category(*cat_id),
            })
            .collect::<Vec<_>>(),
    );

    // All public posts, sticky first then by date
    let mut posts: Vec<PostView> = graph
        .categories_of(space)
        .iter()
        .flat_map(|(cat_id, _)| {
            graph
                .contents_of(*cat_id)
                .into_iter()
                .filter(|(_, data)| data.frontmatter.visibility == "public")
                .map(|(cid, _)| post_view_from_content(graph, cid))
        })
        .collect();
    sort_sticky_then_date(&mut posts);

    // Allocate posts across sections, resolving each post-collection section's
    // display style + item slots from the theme's [sections.*] catalog so they
    // render through the generic partials/section.html.
    let section_catalog = build_section_catalog(themes_dir, &theme);
    let hero_catalog = build_hero_catalog(themes_dir, &theme);
    let section_views = allocate_posts_to_sections(&sections, posts, &section_catalog, &hero_catalog);
    ctx.insert("sections", &section_views);

    // Admin bar: link to space editor
    ctx.insert("admin_path", &format!("spaces/{}", space_data.slug));

    engine.render(theme, "space_index.html", &ctx)
}

fn render_wiki_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    space: SpaceId,
) -> Result<String> {
    let theme = theme_for_space(graph, space);
    let space_data = graph.space(space);

    // All public pages, sorted alphabetically (kept for backward compat)
    let mut pages: Vec<PostView> = graph
        .categories_of(space)
        .iter()
        .flat_map(|(cat_id, _)| {
            graph
                .contents_of(*cat_id)
                .into_iter()
                .filter(|(_, data)| data.frontmatter.visibility == "public")
                .map(|(cid, _)| post_view_from_content(graph, cid))
        })
        .collect();
    pages.sort_by(|a, b| a.title.cmp(&b.title));

    // Recent pages sorted by date descending (for "Recent changes" feed)
    let mut recent_pages: Vec<&PostView> = pages.iter().collect();
    recent_pages.sort_by(|a, b| b.date.cmp(&a.date));
    let recent_pages: Vec<&PostView> = recent_pages.into_iter().take(5).collect();

    let categories = wiki_category_cards(graph, space);
    let category_count = categories.len();

    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, &space_scope(&space_data.slug));
    insert_nav(&mut ctx, graph);
    let base_path = format!("/wikis/{}", space_data.slug);
    ctx.insert(
        "space",
        &SpaceView {
            name: space_data.config.name.clone(),
            base_path: base_path.clone(),
            slug: space_data.slug.clone(),
            description: space_data.config.description.clone().unwrap_or_default(),
            post_count: graph.post_count_for_space(space),
            space_type: space_data.config.space_type.clone(),
            latest_post: latest_post_preview(graph, space),
            cover: space_data.config.cover.clone().unwrap_or_default(),
            cover_video: space_data.config.cover_video.clone().unwrap_or_default(),
            cover_focal: space_data.config.cover_focal.clone().unwrap_or_default(),
            theme: space_data.config.theme.clone().unwrap_or_default(),
            card_label: space_data.config.card_label.clone().unwrap_or_default(),
            accent_color: space_data.config.accent_color.clone().unwrap_or_default(),
            card_visual: resolve_card_visual(&space_data.config, &base_path),
        },
    );
    ctx.insert("pages", &pages);
    ctx.insert("sidebar", &wiki_sidebar(graph, space, None));
    ctx.insert("categories", &categories);
    ctx.insert("category_count", &category_count);
    ctx.insert("recent_pages", &recent_pages);
    ctx.insert("admin_path", &format!("spaces/{}", space_data.slug));

    engine.render(theme, "wiki_index.html", &ctx)
}

fn render_notes_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    space: SpaceId,
) -> Result<String> {
    let theme = theme_for_space(graph, space);
    let space_data = graph.space(space);
    let base_url = &graph.config().base_url;

    // Collect all public notes with their content IDs (needed for backlink lookup)
    let mut note_ids: Vec<(ContentId, PostView)> = graph
        .categories_of(space)
        .iter()
        .flat_map(|(cat_id, _)| {
            graph
                .contents_of(*cat_id)
                .into_iter()
                .filter(|(_, data)| data.frontmatter.visibility == "public")
                .map(|(cid, _)| (cid, post_view_from_content(graph, cid)))
        })
        .collect();
    note_ids.sort_by(|a, b| b.1.date.cmp(&a.1.date));

    // Build NoteViews with backlinks
    let notes: Vec<NoteView> = note_ids
        .iter()
        .map(|(cid, pv)| {
            let backlinks: Vec<BacklinkView> = graph
                .backlinks_to(*cid)
                .iter()
                .map(|(bcid, data)| BacklinkView {
                    title: data.frontmatter.title.clone(),
                    url: graph.url_path(*bcid, base_url),
                })
                .collect();
            let backlink_count = backlinks.len();
            NoteView {
                title: pv.title.clone(),
                date: pv.date.clone(),
                tags: pv.tags.clone(),
                summary: pv.summary.clone(),
                url: pv.url.clone(),
                backlinks,
                backlink_count,
            }
        })
        .collect();

    // Most connected notes (sorted by backlink count descending, top 10)
    // Reuse backlink_count from the notes we already built — avoids a second
    // graph.backlinks_to() call per note.
    let mut most_connected: Vec<NoteConnectionView> = notes
        .iter()
        .filter(|n| n.backlink_count > 0)
        .map(|n| NoteConnectionView {
            title: n.title.clone(),
            url: n.url.clone(),
            count: n.backlink_count,
        })
        .collect();
    most_connected.sort_by(|a, b| b.count.cmp(&a.count));
    most_connected.truncate(10);

    // Recently edited notes (sorted by date descending, top 5)
    let recent_notes: Vec<NoteConnectionView> = note_ids
        .iter()
        .take(5)
        .map(|(_, pv)| NoteConnectionView {
            title: pv.title.clone(),
            url: pv.url.clone(),
            count: 0,
        })
        .collect();

    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, &space_scope(&space_data.slug));
    insert_nav(&mut ctx, graph);
    let base_path = format!("/notes/{}", space_data.slug);
    ctx.insert(
        "space",
        &SpaceView {
            name: space_data.config.name.clone(),
            base_path: base_path.clone(),
            slug: space_data.slug.clone(),
            description: space_data.config.description.clone().unwrap_or_default(),
            post_count: graph.post_count_for_space(space),
            space_type: space_data.config.space_type.clone(),
            latest_post: latest_post_preview(graph, space),
            cover: space_data.config.cover.clone().unwrap_or_default(),
            cover_video: space_data.config.cover_video.clone().unwrap_or_default(),
            cover_focal: space_data.config.cover_focal.clone().unwrap_or_default(),
            theme: space_data.config.theme.clone().unwrap_or_default(),
            card_label: space_data.config.card_label.clone().unwrap_or_default(),
            accent_color: space_data.config.accent_color.clone().unwrap_or_default(),
            card_visual: resolve_card_visual(&space_data.config, &base_path),
        },
    );

    // Collect tags with counts for the filter bar chips
    let mut tag_counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for note in &notes {
        for tag in &note.tags {
            *tag_counts.entry(tag.clone()).or_default() += 1;
        }
    }
    let mut all_tags: Vec<TagWithCount> = tag_counts
        .into_iter()
        .map(|(name, count)| TagWithCount { name, count })
        .collect();
    all_tags.sort_by(|a, b| a.name.cmp(&b.name));

    // Group notes by month for date-grouped display
    let note_groups = group_notes_by_month(notes);

    ctx.insert("note_groups", &note_groups);
    ctx.insert("all_tags", &all_tags);
    ctx.insert("most_connected", &most_connected);
    ctx.insert("recent_notes", &recent_notes);
    ctx.insert("admin_path", &format!("spaces/{}", space_data.slug));

    engine.render(theme, "notes_index.html", &ctx)
}

pub fn render_category_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    space: SpaceId,
    category: CategoryId,
    page: usize,
    per_page: usize,
) -> Result<String> {
    let theme = theme_for_space(graph, space);
    let sub_data = graph.space(space);
    let cat_data = graph.category(category);

    let mut all_posts: Vec<PostView> = graph
        .contents_of(category)
        .iter()
        .filter(|(_, data)| data.frontmatter.visibility == "public")
        .map(|(cid, _)| post_view_from_content(graph, *cid))
        .collect();
    sort_sticky_then_date(&mut all_posts);

    let total_pages = ((all_posts.len() as f64) / (per_page as f64)).ceil() as usize;
    let total_pages = total_pages.max(1);
    let start = (page - 1) * per_page;
    let posts: Vec<&PostView> = all_posts.iter().skip(start).take(per_page).collect();

    let prefix = type_prefix(&sub_data.config.space_type);
    let space_base = format!("/{}/{}", prefix, sub_data.slug);
    let pagination_base = format!(
        "{}{}/{}/",
        graph.config().base_url,
        space_base,
        cat_data.slug
    );

    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, &space_scope(&sub_data.slug));
    insert_nav(&mut ctx, graph);
    ctx.insert(
        "space",
        &SpaceNav {
            name: sub_data.config.name.clone(),
            base_path: space_base,
            slug: sub_data.slug.clone(),
        },
    );
    ctx.insert(
        "category",
        &CategoryView {
            name: cat_data.config.name.clone(),
            slug: cat_data.slug.clone(),
            description: cat_data.config.description.clone().unwrap_or_default(),
            post_count: graph.post_count_for_category(category),
        },
    );
    ctx.insert("posts", &posts);
    ctx.insert(
        "pagination",
        &PaginationView {
            current_page: page,
            total_pages,
            has_prev: page > 1,
            has_next: page < total_pages,
            prev_url: if page == 2 {
                pagination_base.clone()
            } else {
                format!("{}page/{}/", pagination_base, page - 1)
            },
            next_url: format!("{}page/{}/", pagination_base, page + 1),
        },
    );
    ctx.insert("admin_path", &format!("spaces/{}", sub_data.slug));

    engine.render(theme, "category_index.html", &ctx)
}

pub fn render_tag_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    space: SpaceId,
    tag: &str,
    content_ids: &[(ContentId, &ContentData)],
    page: usize,
    per_page: usize,
) -> Result<String> {
    let theme = theme_for_space(graph, space);
    let sub_data = graph.space(space);

    let mut all_posts: Vec<PostView> = content_ids
        .iter()
        .filter(|(_, data)| data.frontmatter.visibility == "public")
        .map(|(cid, _)| post_view_from_content(graph, *cid))
        .collect();
    sort_sticky_then_date(&mut all_posts);

    let total_pages = ((all_posts.len() as f64) / (per_page as f64)).ceil() as usize;
    let total_pages = total_pages.max(1);
    let start = (page - 1) * per_page;
    let page_posts: Vec<&PostView> = all_posts.iter().skip(start).take(per_page).collect();

    let prefix = type_prefix(&sub_data.config.space_type);
    let space_base = format!("/{}/{}", prefix, sub_data.slug);
    let pagination_base = format!(
        "{}{}/tags/{}/",
        graph.config().base_url,
        space_base,
        tag
    );

    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, &space_scope(&sub_data.slug));
    insert_nav(&mut ctx, graph);
    ctx.insert(
        "space",
        &SpaceNav {
            name: sub_data.config.name.clone(),
            base_path: space_base,
            slug: sub_data.slug.clone(),
        },
    );
    ctx.insert("tag", tag);
    ctx.insert("posts", &page_posts);
    ctx.insert(
        "pagination",
        &PaginationView {
            current_page: page,
            total_pages,
            has_prev: page > 1,
            has_next: page < total_pages,
            prev_url: if page == 2 {
                pagination_base.clone()
            } else {
                format!("{}page/{}/", pagination_base, page - 1)
            },
            next_url: format!("{}page/{}/", pagination_base, page + 1),
        },
    );

    engine.render(theme, "tag_index.html", &ctx)
}

pub fn render_post_page(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    content: ContentId,
) -> Result<String> {
    let (sub_id, _) = graph.parent_space_of_content(content);
    let space_type = graph.space(sub_id).config.space_type.clone();
    if space_type == "wiki"
        && engine.has_template(theme_for_space(graph, sub_id), "wiki_page.html")
    {
        return render_wiki_page(engine, graph, content);
    }
    render_blog_post_page(engine, graph, content)
}

fn render_blog_post_page(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    content: ContentId,
) -> Result<String> {
    let (sub_id, _) = graph.parent_space_of_content(content);
    let theme = theme_for_space(graph, sub_id);
    let sub_data = graph.space(sub_id);
    let (cat_id, cat_data) = graph.parent_category(content);

    let prefix = type_prefix(&sub_data.config.space_type);
    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, &space_scope(&sub_data.slug));
    insert_nav(&mut ctx, graph);
    ctx.insert(
        "space",
        &SpaceNav {
            name: sub_data.config.name.clone(),
            base_path: format!("/{}/{}", prefix, sub_data.slug),
            slug: sub_data.slug.clone(),
        },
    );
    ctx.insert(
        "category",
        &CategoryView {
            name: cat_data.config.name.clone(),
            slug: cat_data.slug.clone(),
            description: cat_data.config.description.clone().unwrap_or_default(),
            post_count: graph.post_count_for_category(cat_id),
        },
    );
    ctx.insert("post", &post_view_from_content(graph, content));

    // Prev/next post navigation (by date within the same category)
    let siblings = graph.contents_of(cat_id);
    let mut has_cat_prev = false;
    let mut has_cat_next = false;
    if let Some(pos) = siblings.iter().position(|(cid, _)| *cid == content) {
        // contents_of returns date-descending, so "next" = newer (pos-1), "prev" = older (pos+1)
        if pos + 1 < siblings.len() {
            has_cat_prev = true;
            let (prev_id, prev_data) = &siblings[pos + 1];
            ctx.insert(
                "prev_post",
                &PostLink {
                    title: prev_data.frontmatter.title.clone(),
                    url: graph.url_path(*prev_id, &graph.config().base_url),
                },
            );
        }
        if pos > 0 {
            has_cat_next = true;
            let (next_id, next_data) = &siblings[pos - 1];
            ctx.insert(
                "next_post",
                &PostLink {
                    title: next_data.frontmatter.title.clone(),
                    url: graph.url_path(*next_id, &graph.config().base_url),
                },
            );
        }
    }

    // Space-level prev/next — fills in when category nav has no link in that direction
    if !has_cat_prev || !has_cat_next {
        let mut space_posts: Vec<(ContentId, &ContentData)> = graph
            .categories_of(sub_id)
            .iter()
            .flat_map(|(cid, _)| graph.contents_of(*cid))
            .filter(|(_, d)| !d.frontmatter.draft)
            .collect();
        space_posts.sort_by(|(_, a), (_, b)| b.frontmatter.date.cmp(&a.frontmatter.date));
        if let Some(pos) = space_posts.iter().position(|(cid, _)| *cid == content) {
            if !has_cat_prev && pos + 1 < space_posts.len() {
                let (prev_id, prev_data) = &space_posts[pos + 1];
                ctx.insert(
                    "prev_post_space",
                    &PostLink {
                        title: prev_data.frontmatter.title.clone(),
                        url: graph.url_path(*prev_id, &graph.config().base_url),
                    },
                );
            }
            if !has_cat_next && pos > 0 {
                let (next_id, next_data) = &space_posts[pos - 1];
                ctx.insert(
                    "next_post_space",
                    &PostLink {
                        title: next_data.frontmatter.title.clone(),
                        url: graph.url_path(*next_id, &graph.config().base_url),
                    },
                );
            }
        }
    }

    // Admin bar: edit path for this post
    let post_slug = &graph.content(content).slug;
    ctx.insert("edit_path", &format!("{}/{}/{}", sub_data.slug, cat_data.slug, post_slug));

    // Backlinks
    let backlinks: Vec<BacklinkView> = graph
        .backlinks_to(content)
        .iter()
        .map(|(cid, data)| BacklinkView {
            title: data.frontmatter.title.clone(),
            url: graph.url_path(*cid, &graph.config().base_url),
        })
        .collect();
    ctx.insert("backlinks", &backlinks);

    // Series navigation
    if let Some((series_id, series_data, current_ep)) = graph.series_of(content) {
        let episodes: Vec<SeriesEpisodeView> = graph
            .series_episodes(series_id)
            .iter()
            .map(|(cid, data, ep)| SeriesEpisodeView {
                title: data.frontmatter.title.clone(),
                url: graph.url_path(*cid, &graph.config().base_url),
                episode: *ep,
            })
            .collect();
        ctx.insert(
            "series",
            &SeriesView {
                slug: series_data.slug.clone(),
                episodes,
                current_episode: current_ep,
            },
        );
    }

    engine.render(theme, "post.html", &ctx)
}

fn render_wiki_page(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    content: ContentId,
) -> Result<String> {
    let (sub_id, _) = graph.parent_space_of_content(content);
    let theme = theme_for_space(graph, sub_id);
    let sub_data = graph.space(sub_id);
    let (cat_id, cat_data) = graph.parent_category(content);

    // Clone slug and parent before any further borrows
    let content_slug = graph.content(content).slug.clone();
    let content_parent = graph.content(content).frontmatter.parent_slug.clone();

    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, &space_scope(&sub_data.slug));
    insert_nav(&mut ctx, graph);
    ctx.insert(
        "space",
        &SpaceNav {
            name: sub_data.config.name.clone(),
            base_path: format!("/wikis/{}", sub_data.slug),
            slug: sub_data.slug.clone(),
        },
    );
    ctx.insert(
        "category",
        &CategoryView {
            name: cat_data.config.name.clone(),
            slug: cat_data.slug.clone(),
            description: cat_data.config.description.clone().unwrap_or_default(),
            post_count: graph.post_count_for_category(cat_id),
        },
    );
    ctx.insert("post", &post_view_from_content(graph, content));

    // Admin bar: edit path for this wiki page
    ctx.insert("edit_path", &format!("{}/{}/{}", sub_data.slug, cat_data.slug, &content_slug));

    // Parent page breadcrumb
    if let Some(ref parent_slug) = content_parent
        && let Some(parent_id) = graph.find_by_slug_in_space(sub_id, parent_slug) {
            let parent_data = graph.content(parent_id);
            ctx.insert(
                "parent_page",
                &WikiAncestorView {
                    title: parent_data.frontmatter.title.clone(),
                    url: graph.url_path(parent_id, &graph.config().base_url),
                },
            );
        }

    // Child pages
    let children: Vec<PostView> = graph
        .children_of(sub_id, Some(&content_slug))
        .iter()
        .filter(|(_, data)| data.frontmatter.visibility == "public")
        .map(|(cid, _)| post_view_from_content(graph, *cid))
        .collect();
    ctx.insert("children", &children);

    // Backlinks
    let backlinks: Vec<BacklinkView> = graph
        .backlinks_to(content)
        .iter()
        .map(|(cid, data)| BacklinkView {
            title: data.frontmatter.title.clone(),
            url: graph.url_path(*cid, &graph.config().base_url),
        })
        .collect();
    ctx.insert("backlinks", &backlinks);

    // Sidebar tree with current page highlighted
    ctx.insert("sidebar", &wiki_sidebar(graph, sub_id, Some(&content_slug)));

    engine.render(theme, "wiki_page.html", &ctx)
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
            '"'  => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            '&'  => out.push_str("&amp;"),
            '<'  => out.push_str("&lt;"),
            '>'  => out.push_str("&gt;"),
            _    => out.push(c),
        }
    }
    out
}

/// Validate and sanitize a CSS dimension value (e.g. "100px", "50%", "auto").
/// Returns the value if valid, or an empty string if it contains suspicious chars.
fn sanitize_css_dimension(s: &str) -> &str {
    if s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '%' || c == '-') {
        s
    } else {
        ""
    }
}

/// Render block-mode page body from JSON blocks to HTML.
pub fn render_blocks(blocks_json: &str) -> String {
    let blocks: Vec<serde_json::Value> = serde_json::from_str(blocks_json)
        .unwrap_or_default();

    let mut html = String::new();
    for block in &blocks {
        let block_type = block["type"].as_str().unwrap_or("");
        match block_type {
            "text"   => render_block_text(&mut html, block),
            "image"  => render_block_image(&mut html, block),
            "links"  => render_block_links(&mut html, block),
            "spacer" => render_block_spacer(&mut html, block),
            "embed"  => render_block_embed(&mut html, block),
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
    if src.is_empty() { return; }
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
    if items.is_empty() { return; }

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
        _    => "page-spacer--md",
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
