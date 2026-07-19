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
mod tests {
    use super::*;

    #[test]
    fn license_meta_known_slugs() {
        let (name, badge, url) = license_meta("CC-BY-4.0");
        assert_eq!(name, "CC BY 4.0");
        assert_eq!(badge, "by.svg");
        assert!(url.contains("creativecommons.org"));

        let (name, badge, url) = license_meta("CC0-1.0");
        assert_eq!(name, "CC0 1.0");
        assert_eq!(badge, "cc-zero.svg");
        assert!(url.contains("publicdomain"));

        let (name, badge, url) = license_meta("GFDL-1.3");
        assert_eq!(name, "GFDL 1.3");
        assert_eq!(badge, "gfdl.svg");
        assert!(url.contains("gnu.org"));
    }

    #[test]
    fn license_meta_unknown_returns_empty() {
        let (name, badge, url) = license_meta("MIT");
        assert_eq!(name, "");
        assert_eq!(badge, "");
        assert_eq!(url, "");
    }

    #[test]
    fn license_meta_all_rights_reserved_returns_empty() {
        let (name, badge, url) = license_meta("All Rights Reserved");
        assert_eq!(name, "");
        assert_eq!(badge, "");
        assert_eq!(url, "");
    }

    #[test]
    fn read_time_empty() {
        assert_eq!(read_time(""), 0);
    }

    #[test]
    fn read_time_short_post() {
        // 50 words → 1 min
        let html = "word ".repeat(50);
        assert_eq!(read_time(&html), 1);
    }

    #[test]
    fn read_time_long_post() {
        // 600 words → 3 min
        let html = "word ".repeat(600);
        assert_eq!(read_time(&html), 3);
    }

    #[test]
    fn read_time_strips_html_tags() {
        let html = "<p>one <strong>two</strong> three</p>";
        assert_eq!(read_time(html), 1);
    }

    #[test]
    fn slugify_basic() {
        assert_eq!(slugify("Hello World"), "hello-world");
    }

    #[test]
    fn slugify_special_chars() {
        assert_eq!(slugify("What's up? (Yes!)"), "what-s-up-yes");
    }

    #[test]
    fn extract_toc_no_headings() {
        let (html, toc) = extract_toc("<p>No headings here</p>");
        assert_eq!(html, "<p>No headings here</p>");
        assert!(toc.is_empty());
    }

    #[test]
    fn extract_toc_injects_ids() {
        let (html, toc) = extract_toc("<h2>Introduction</h2><p>text</p><h3>Details</h3>");
        assert!(html.contains(r#"<h2 id="introduction">"#));
        assert!(html.contains(r#"<h3 id="details">"#));
        assert_eq!(toc.len(), 2);
        assert_eq!(toc[0].level, 2);
        assert_eq!(toc[0].text, "Introduction");
        assert_eq!(toc[1].level, 3);
        assert_eq!(toc[1].text, "Details");
    }

    #[test]
    fn extract_toc_deduplicates_ids() {
        let (html, toc) = extract_toc("<h2>Intro</h2><h2>Intro</h2>");
        assert!(html.contains(r#"id="intro""#));
        assert!(html.contains(r#"id="intro-1""#));
        assert_eq!(toc.len(), 2);
        assert_eq!(toc[0].id, "intro");
        assert_eq!(toc[1].id, "intro-1");
    }

    #[test]
    fn extract_toc_strips_inner_tags() {
        let (_, toc) = extract_toc("<h2>Hello <code>world</code></h2>");
        assert_eq!(toc[0].text, "Hello world");
    }

    fn dummy_post(title: &str) -> PostView {
        PostView {
            title: title.to_string(),
            date: String::new(),
            tags: Vec::new(),
            summary: String::new(),
            slug: String::new(),
            body: String::new(),
            url: String::new(),
            sticky: false,
            visibility: "public".to_string(),
            parent: String::new(),
            license: String::new(),
            license_name: String::new(),
            license_badge: String::new(),
            license_url: String::new(),
            cover: String::new(),
            og_image: String::new(),
            read_time: 0,
            toc: Vec::new(),
        }
    }

    pub(super) fn make_posts(n: usize) -> Vec<PostView> {
        (0..n).map(|i| dummy_post(&format!("Post {}", i))).collect()
    }

    #[test]
    fn allocate_cards_gets_all_posts() {
        use crate::content::space::expand_preset;
        let sections = expand_preset("cards");
        let views = allocate_posts_to_sections(&sections, make_posts(10), &Default::default(), &Default::default());
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].section_type, "posts");
        assert_eq!(views[0].posts.len(), 10);
    }

    #[test]
    fn allocate_magazine_splits_hero_and_grid() {
        use crate::content::space::expand_preset;
        let sections = expand_preset("magazine");
        let views = allocate_posts_to_sections(&sections, make_posts(10), &Default::default(), &Default::default());
        assert_eq!(views.len(), 2);
        assert_eq!(views[0].section_type, "posts"); // hero style, limit 4
        assert_eq!(views[0].posts.len(), 4);
        assert_eq!(views[1].section_type, "posts"); // grid style, the rest
        assert_eq!(views[1].posts.len(), 6);
    }

    #[test]
    fn allocate_broadsheet_three_sections() {
        use crate::content::space::expand_preset;
        let sections = expand_preset("broadsheet");
        let views = allocate_posts_to_sections(&sections, make_posts(12), &Default::default(), &Default::default());
        assert_eq!(views.len(), 3);
        assert_eq!(views[0].section_type, "masthead");
        assert_eq!(views[0].posts.len(), 0);
        assert_eq!(views[1].section_type, "posts"); // lead style, limit 5
        assert_eq!(views[1].posts.len(), 5);
        assert_eq!(views[2].section_type, "posts"); // columns style, the rest
        assert_eq!(views[2].posts.len(), 7);
    }

    #[test]
    fn allocate_fewer_posts_than_demand() {
        use crate::content::space::expand_preset;
        let sections = expand_preset("magazine");
        let views = allocate_posts_to_sections(&sections, make_posts(2), &Default::default(), &Default::default());
        // Hero wants 4 but only 2 available
        assert_eq!(views[0].posts.len(), 2);
        // Grid gets nothing
        assert_eq!(views[1].posts.len(), 0);
    }

    #[test]
    fn allocate_empty_posts() {
        use crate::content::space::expand_preset;
        let sections = expand_preset("broadsheet");
        let views = allocate_posts_to_sections(&sections, Vec::new(), &Default::default(), &Default::default());
        assert_eq!(views[0].posts.len(), 0);
        assert_eq!(views[1].posts.len(), 0);
        assert_eq!(views[2].posts.len(), 0);
    }

    #[test]
    fn allocate_preserves_post_order() {
        use crate::content::space::expand_preset;
        let sections = expand_preset("magazine");
        let posts = make_posts(8);
        let views = allocate_posts_to_sections(&sections, posts, &Default::default(), &Default::default());
        // Hero gets first 4, grid gets next 4
        assert_eq!(views[0].posts[0].title, "Post 0");
        assert_eq!(views[0].posts[3].title, "Post 3");
        assert_eq!(views[1].posts[0].title, "Post 4");
        assert_eq!(views[1].posts[3].title, "Post 7");
    }

    #[test]
    fn month_label_valid_date() {
        assert_eq!(month_label("2026-03-10"), "March 2026");
        assert_eq!(month_label("2025-01-01"), "January 2025");
        assert_eq!(month_label("2024-12-31"), "December 2024");
    }

    #[test]
    fn month_label_invalid_falls_back() {
        assert_eq!(month_label("not-a-date"), "not-a-date");
        assert_eq!(month_label(""), "");
    }

    #[test]
    fn group_notes_by_month_groups_correctly() {
        let notes = vec![
            make_note("A", "2026-03-15"),
            make_note("B", "2026-03-10"),
            make_note("C", "2026-02-20"),
            make_note("D", "2026-02-01"),
            make_note("E", "2026-01-05"),
        ];
        let groups = group_notes_by_month(notes);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].label, "March 2026");
        assert_eq!(groups[0].notes.len(), 2);
        assert_eq!(groups[1].label, "February 2026");
        assert_eq!(groups[1].notes.len(), 2);
        assert_eq!(groups[2].label, "January 2026");
        assert_eq!(groups[2].notes.len(), 1);
    }

    #[test]
    fn group_notes_by_month_single_group() {
        let notes = vec![
            make_note("A", "2026-03-15"),
            make_note("B", "2026-03-01"),
        ];
        let groups = group_notes_by_month(notes);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].notes.len(), 2);
    }

    #[test]
    fn group_notes_by_month_empty() {
        let groups = group_notes_by_month(vec![]);
        assert!(groups.is_empty());
    }

    fn make_note(title: &str, date: &str) -> NoteView {
        NoteView {
            title: title.to_string(),
            date: date.to_string(),
            tags: vec![],
            summary: String::new(),
            url: String::new(),
            backlinks: vec![],
            backlink_count: 0,
        }
    }

    // ── Block renderer security regression tests ─────────────────────

    // Regression: escape_attr must escape quotes to prevent attribute breakout.
    // Previously used ammonia::clean which does NOT escape attribute contexts.
    #[test]
    fn regression_escape_attr_prevents_attribute_injection() {
        let malicious = r#"" onclick="alert(1)"#;
        let escaped = escape_attr(malicious);
        assert!(!escaped.contains('"'), "double quotes must be escaped");
        assert!(escaped.contains("&quot;"));
    }

    #[test]
    fn regression_escape_attr_handles_all_special_chars() {
        assert_eq!(escape_attr("<script>"), "&lt;script&gt;");
        assert_eq!(escape_attr("a&b"), "a&amp;b");
        assert_eq!(escape_attr("it's"), "it&#x27;s");
        assert_eq!(escape_attr("normal text"), "normal text");
    }

    // Regression: width in image block must reject CSS injection.
    // Previously passed through ammonia which doesn't sanitize CSS values.
    #[test]
    fn regression_sanitize_css_dimension_rejects_injection() {
        // Valid values pass through
        assert_eq!(sanitize_css_dimension("100px"), "100px");
        assert_eq!(sanitize_css_dimension("50%"), "50%");
        assert_eq!(sanitize_css_dimension("auto"), "auto");
        assert_eq!(sanitize_css_dimension("10.5rem"), "10.5rem");

        // Injection attempts are rejected (returns empty)
        assert_eq!(sanitize_css_dimension(r#"100px" onload="alert(1)"#), "");
        assert_eq!(sanitize_css_dimension("100px; background: red"), "");
        assert_eq!(sanitize_css_dimension("expression(alert(1))"), "");
    }

    // Regression: render_block_image uses escape_attr for src/alt, not ammonia.
    // The attack: a " in the value breaks out of the attribute, allowing
    // injection of new attributes like onload=. After escaping, " becomes
    // &quot; which the browser treats as literal text inside the attribute.
    #[test]
    fn regression_image_block_escapes_attributes() {
        let block = serde_json::json!({
            "type": "image",
            "src": "photo\"onload=alert(1).jpg",
            "alt": "desc\"onclick=alert(2)",
            "caption": "",
        });
        let mut html = String::new();
        render_block_image(&mut html, &block);
        // The raw " must be escaped to &quot; so the attribute doesn't break out
        assert!(html.contains("&quot;"), "quotes must be entity-escaped");
        // The attribute value must be fully enclosed in quotes — no unquoted onload
        // after the src attribute. Count quote pairs to verify structure.
        assert!(html.contains(r#"src="/media/photo&quot;onload=alert(1).jpg""#),
            "src must contain escaped quote, not a real attribute break");
        assert!(html.contains(r#"alt="desc&quot;onclick=alert(2)""#),
            "alt must contain escaped quote");
    }

    // Regression: render_block_links uses escape_attr for href, not ammonia.
    #[test]
    fn regression_links_block_escapes_href() {
        let block = serde_json::json!({
            "type": "links",
            "items": [{ "label": "Click", "url": "https://evil.com\" onclick=\"alert(1)", "icon": "" }]
        });
        let mut html = String::new();
        render_block_links(&mut html, &block);
        // The " in the URL must be escaped so the href attribute doesn't break.
        // The escaped href value should be fully contained within quotes.
        assert!(html.contains("&quot;"), "quotes must be entity-escaped in href");
        assert!(html.contains(
            r#"href="https://evil.com&quot; onclick=&quot;alert(1)"#
        ), "href must contain escaped quotes, not break into a real onclick attribute");
    }

    #[test]
    fn space_view_serializes_theme() {
        let view = SpaceView {
            name: "Kernel".into(),
            slug: "kernel".into(),
            base_path: "/b/kernel".into(),
            description: String::new(),
            post_count: 0,
            space_type: "blog".into(),
            latest_post: None,
            cover: String::new(),
            cover_video: String::new(),
            cover_focal: String::new(),
            theme: "terminal".into(),
            card_label: String::new(),
            accent_color: String::new(),
            card_visual: CardVisual::Og { src: "/b/kernel/og-image.png".into() },
        };
        let json = serde_json::to_value(&view).unwrap();
        assert_eq!(json["theme"], "terminal");
    }

    mod proptests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn slugify_never_panics(s in "\\PC*") {
                let _ = slugify(&s);
            }

            #[test]
            fn slugify_output_is_lowercase_alphanumeric_hyphens(s in "\\PC{1,100}") {
                let out = slugify(&s);
                if !out.is_empty() {
                    prop_assert!(out.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                        "non-slug char in: {}", out);
                    prop_assert!(!out.starts_with('-'), "starts with hyphen: {}", out);
                    prop_assert!(!out.ends_with('-'), "ends with hyphen: {}", out);
                    prop_assert!(!out.contains("--"), "consecutive hyphens: {}", out);
                }
            }

            #[test]
            fn slugify_idempotent(s in "\\PC{1,100}") {
                let once = slugify(&s);
                let twice = slugify(&once);
                prop_assert_eq!(once, twice);
            }

            #[test]
            fn license_meta_never_panics(s in "\\PC*") {
                let (name, badge, url) = license_meta(&s);
                // Unknown slugs return empty strings
                if !["CC-BY-4.0", "CC-BY-SA-4.0", "CC-BY-NC-4.0", "CC-BY-NC-SA-4.0",
                     "CC-BY-ND-4.0", "CC-BY-NC-ND-4.0", "CC0-1.0", "GFDL-1.3"].contains(&s.as_str()) {
                    prop_assert!(name.is_empty() && badge.is_empty() && url.is_empty());
                }
            }

            #[test]
            fn month_label_never_panics(s in "\\PC*") {
                let _ = month_label(&s);
            }

            #[test]
            fn month_label_valid_dates_format(y in 1000u32..9999, m in 1usize..=12) {
                let date = format!("{}-{:02}-01", y, m);
                let label = month_label(&date);
                prop_assert!(label.contains(&y.to_string()), "year missing: {}", label);
                prop_assert!(!label.contains('-'), "raw date leaked: {}", label);
            }

            #[test]
            fn month_label_invalid_returns_input(s in "[^0-9-]{1,20}") {
                let label = month_label(&s);
                prop_assert_eq!(label, s);
            }

            // ── read_time proptests ─────────────────────────────

            #[test]
            fn read_time_never_panics(s in "\\PC{0,500}") {
                let _ = read_time(&s);
            }

            #[test]
            fn read_time_monotonic(
                words_a in proptest::collection::vec("[a-z]{3,8}", 1..50),
                words_b in proptest::collection::vec("[a-z]{3,8}", 50..200),
            ) {
                let short = format!("<p>{}</p>", words_a.join(" "));
                let long  = format!("<p>{}</p>", words_b.join(" "));
                prop_assert!(read_time(&long) >= read_time(&short),
                    "longer text should have >= read_time");
            }
        }
    }

    #[test]
    fn featured_from_post_maps_fields() {
        let p = PostView {
            title: "Lisbon in spring".into(),
            date: "2026-04-01".into(),
            tags: vec!["travel".into(), "europe".into()],
            summary: "A trip".into(),
            slug: "lisbon".into(),
            body: String::new(),
            url: "/b/travel/lisbon/".into(),
            sticky: false,
            visibility: "public".into(),
            parent: String::new(),
            license: String::new(),
            license_name: String::new(),
            license_badge: String::new(),
            license_url: String::new(),
            cover: "/media/lisbon.jpg".into(),
            og_image: String::new(),
            read_time: 4,
            toc: vec![],
        };
        let f = featured_from_post(&p);
        assert_eq!(f.title, "Lisbon in spring");
        assert_eq!(f.summary, "A trip");
        assert_eq!(f.cover, "/media/lisbon.jpg");
        assert_eq!(f.kicker, "travel"); // first tag
        assert_eq!(f.link, "/b/travel/lisbon/");
        assert_eq!(f.date, "2026-04-01");
    }

    #[test]
    fn card_visual_image_picks_a_displayable_src() {
        use crate::content::space::CardVisual;
        assert_eq!(card_visual_image(&CardVisual::Cover { src: "/media/c.jpg".into() }), "/media/c.jpg");
        assert_eq!(card_visual_image(&CardVisual::Og { src: "/b/x/og-image.png".into() }), "/b/x/og-image.png");
        assert_eq!(card_visual_image(&CardVisual::Video { src: "/media/v.mp4".into(), poster: "/media/p.jpg".into() }), "/media/p.jpg");
        assert_eq!(card_visual_image(&CardVisual::Animation { anim: "drift".into() }), "");
        assert_eq!(card_visual_image(&CardVisual::None), "");
    }

    #[test]
    fn featured_from_space_maps_fields_and_blanks_date() {
        use crate::content::space::CardVisual;
        let s = SpaceView {
            name: "Travel".into(),
            slug: "travel".into(),
            base_path: "/b/travel".into(),
            description: "wanderings".into(),
            post_count: 3,
            space_type: "blog".into(),
            latest_post: None,
            cover: "travel.jpg".into(),
            cover_video: String::new(),
            cover_focal: String::new(),
            theme: String::new(),
            card_label: String::new(),
            accent_color: String::new(),
            card_visual: CardVisual::Cover { src: "/media/travel.jpg".into() },
        };
        let f = featured_from_space(&s);
        assert_eq!(f.title, "Travel");
        assert_eq!(f.summary, "wanderings");
        assert_eq!(f.cover, "/media/travel.jpg");
        assert_eq!(f.kicker, "Blog");        // capitalized space_type
        assert_eq!(f.link, "/b/travel/");    // base_path + trailing slash
        assert_eq!(f.date, "");              // spaces have no date
    }

    #[test]
    fn home_hero_feed_spaces_excludes_unlisted_and_private_blogs() {
        let graph = crate::content::graph::build_visibility_test_graph();
        let all_posts = all_public_posts(&graph);
        let spaces_list = build_spaces_list(&graph);
        let feed = home_hero_feed(&graph, &all_posts, &spaces_list, "spaces", 10);
        let titles: Vec<&str> = feed.iter().map(|f| f.title.as_str()).collect();
        assert_eq!(titles, vec!["openblog"], "only the public blog may surface");
    }

    #[test]
    fn home_hero_feed_recent_excludes_private_posts_and_posts_in_hidden_blogs() {
        let graph = crate::content::graph::build_visibility_test_graph();
        let all_posts = all_public_posts(&graph);
        let spaces_list = build_spaces_list(&graph);
        let feed = home_hero_feed(&graph, &all_posts, &spaces_list, "recent", 10);
        let titles: Vec<&str> = feed.iter().map(|f| f.title.as_str()).collect();
        assert_eq!(titles, vec!["live-post"], "only the public post in the public blog may surface");
    }

    #[test]
    fn home_hero_feed_respects_limit_and_unknown_source_is_empty() {
        let graph = crate::content::graph::build_visibility_test_graph();
        let all_posts = all_public_posts(&graph);
        let spaces_list = build_spaces_list(&graph);
        assert!(home_hero_feed(&graph, &all_posts, &spaces_list, "spaces", 0).is_empty());
        assert!(home_hero_feed(&graph, &all_posts, &spaces_list, "picked", 10).is_empty(), "picked is not a home source");
        assert!(home_hero_feed(&graph, &all_posts, &spaces_list, "bogus", 10).is_empty());
    }
}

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
mod scope_threading_tests {
    //! Each page links a per-scope token-override sheet
    //! (`{{ scope_tokens_url }}` in `base.html`). These lock that every page
    //! requests *its own* scope — `homepage` for the home page, `space.<slug>`
    //! for a space's pages, `default` (site-wide) for directory listings — so a
    //! per-space or homepage token delta actually renders. Before threading,
    //! every page hardcoded `default` and per-scope deltas never loaded.
    use super::*;
    use crate::content::graph::build_test_graph;

    fn scaffold_themes_dir() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes")
    }

    fn scaffold_engine() -> TemplateEngine {
        TemplateEngine::load(&scaffold_themes_dir(), &["vanilla-base"])
            .expect("load vanilla-base scaffold theme")
    }

    /// The token-override `<link>` href the page emitted (from `theme-tokens.css`
    /// to the closing quote). Isolates the assertion to that one element.
    fn token_link(html: &str) -> &str {
        let start = html
            .find("theme-tokens.css")
            .expect("page should link the per-scope token-override sheet");
        let tail = &html[start..];
        let end = tail.find('"').unwrap_or(tail.len());
        &tail[..end]
    }

    fn anime_space(graph: &ContentGraph) -> SpaceId {
        graph
            .spaces()
            .iter()
            .find(|(_, d)| d.slug == "anime")
            .map(|(id, _)| *id)
            .expect("fixture has an 'anime' space")
    }

    #[test]
    fn home_page_requests_homepage_scope() {
        let graph = build_test_graph();
        let out = render_home(&scaffold_engine(), &graph, &scaffold_themes_dir(), "[]")
            .expect("render home");
        let link = token_link(&out);
        assert!(link.contains("scope=homepage"), "home should request the homepage scope; got `{link}`");
        assert!(!link.contains("scope=default"), "home must not fall back to the site-wide default scope; got `{link}`");
        assert!(out.contains(r#"data-scope="homepage""#), "<body> should carry the homepage scope");
    }

    #[test]
    fn space_pages_request_their_space_scope() {
        let graph = build_test_graph();
        let space = anime_space(&graph);
        let out = render_space_index(&scaffold_engine(), &graph, &scaffold_themes_dir(), space).expect("render space index");
        let link = token_link(&out);
        assert!(
            link.contains("scope=space.anime"),
            "a space's pages should request that space's scope; got `{link}`",
        );
        assert!(out.contains(r#"data-scope="space.anime""#), "<body> should carry the space scope");
    }

    #[test]
    fn post_sections_resolve_style_from_catalog() {
        use crate::content::space::Section;
        let catalog = build_section_catalog(&scaffold_themes_dir(), "vanilla-base");
        let none = HashMap::new();

        // A legacy `post_<arr>` type maps to the matching built-in [sections.<arr>]
        // with no data migration; the resolved style carries its item slots.
        let (style, slots) = resolve_section_style("post_editorial", &none, &catalog).unwrap();
        assert_eq!(style, "editorial");
        assert!(!slots.is_empty(), "resolved style carries its item slots");
        assert_eq!(resolve_section_style("post_grid", &none, &catalog).unwrap().0, "grid");

        // An explicit `section_style` prop overrides the arrangement (forward path).
        let mut over = HashMap::new();
        over.insert("section_style".to_string(), toml::Value::String("list".into()));
        assert_eq!(resolve_section_style("post_grid", &over, &catalog).unwrap().0, "list");

        // An unknown style falls back to grid; masthead stays styleless.
        assert_eq!(resolve_section_style("post_nope", &none, &catalog).unwrap().0, "grid");
        assert!(resolve_section_style("masthead", &none, &catalog).is_none());

        // The collapsed `posts` type takes its arrangement straight from
        // section_style; an unset style falls back to grid.
        let mut posts = HashMap::new();
        posts.insert("section_style".to_string(), toml::Value::String("editorial".into()));
        let (pstyle, pslots) = resolve_section_style("posts", &posts, &catalog).unwrap();
        assert_eq!(pstyle, "editorial");
        assert!(!pslots.is_empty());
        assert_eq!(resolve_section_style("posts", &none, &catalog).unwrap().0, "grid");

        // Threaded into the view: masthead keeps its bespoke banner (no style), a
        // post section carries style + slots so partials/section.html can render it.
        let sections = vec![
            Section { section_type: "masthead".into(), props: HashMap::new() },
            Section { section_type: "post_lead".into(), props: HashMap::new() },
        ];
        let views = allocate_posts_to_sections(&sections, Vec::new(), &catalog, &Default::default());
        assert_eq!(views[0].style, None);
        assert_eq!(views[1].style.as_deref(), Some("lead"));
        assert!(!views[1].slots.is_empty());
    }

    #[test]
    fn many_posts_sections_each_get_their_style_and_share() {
        use crate::content::space::Section;
        // A page can stack several `posts` sections, each a different arrangement
        // with its own `limit`. They drain the post pool in order, so a later
        // section must still receive its share — the regression guard against a
        // collapse that starves everything after the first one or two sections.
        let catalog = build_section_catalog(&scaffold_themes_dir(), "vanilla-base");
        let posts_section = |style: &str, limit: i64| Section {
            section_type: "posts".into(),
            props: HashMap::from([
                ("section_style".to_string(), toml::Value::String(style.into())),
                ("limit".to_string(), toml::Value::Integer(limit)),
            ]),
        };
        let sections = vec![
            posts_section("lead", 3),
            posts_section("columns", 3),
            posts_section("masonry", 3),
            posts_section("list", 4),
            posts_section("grid", 4),
        ];
        let views = allocate_posts_to_sections(&sections, super::tests::make_posts(19), &catalog, &Default::default());

        assert_eq!(views.len(), 5);
        let expected: [(&str, usize); 5] = [
            ("lead", 3),
            ("columns", 3),
            ("masonry", 3),
            ("list", 4),
            ("grid", 4),
        ];
        for (view, (style, count)) in views.iter().zip(expected) {
            assert_eq!(view.style.as_deref(), Some(style), "section style");
            assert_eq!(view.posts.len(), count, "{style} post count");
            assert!(!view.slots.is_empty(), "{style} carries item slots");
        }
        // The last section (grid) gets the 17th..=20th posts, proving the
        // sequential drain reaches the tail rather than running dry early.
        assert_eq!(views[4].posts[0].title, "Post 13");
        assert_eq!(views[4].posts[3].title, "Post 16");
    }

    #[test]
    fn child_theme_inherits_the_section_catalog() {
        // editorial inherits vanilla-base and declares no [sections.*] of its own.
        // Without resolving the inheritance chain its catalog would be empty, so
        // resolve_section_style would return None and every section on an editorial
        // space would render blank. The catalog must carry the inherited built-ins.
        let themes_dir = scaffold_themes_dir();
        let catalog = build_section_catalog(&themes_dir, "editorial");
        assert!(
            catalog.contains_key("grid") && catalog.contains_key("editorial"),
            "child theme 'editorial' must inherit vanilla-base's [sections.*]; got {:?}",
            catalog.keys().collect::<Vec<_>>(),
        );
        // ...and a post_<arr> section resolves a real style + slots on the child theme.
        let (style, slots) = resolve_section_style("post_lead", &HashMap::new(), &catalog).unwrap();
        assert_eq!(style, "lead");
        assert!(!slots.is_empty());
    }

    #[test]
    fn resolve_hero_returns_style_mode_slots_for_known_key() {
        use crate::render::manifest::{HeroMode, HeroSpec};
        let mut catalog = std::collections::BTreeMap::new();
        catalog.insert(
            "focus".to_string(),
            HeroSpec { style: "focus".into(), mode: HeroMode::Focus, slots: vec![] },
        );
        catalog.insert(
            "carousel".to_string(),
            HeroSpec { style: "carousel".into(), mode: HeroMode::Carousel, slots: vec![] },
        );

        // Known key resolves directly.
        let (style, mode, _slots) = resolve_hero("focus", &catalog).unwrap();
        assert_eq!(style, "focus");
        assert_eq!(mode, "focus");

        // Unknown key falls back to first available (BTreeMap order: carousel < focus).
        let (fb_style, _fb_mode, _) = resolve_hero("nonexistent", &catalog).unwrap();
        assert_eq!(fb_style, "carousel", "unknown hero_style falls back to first catalog entry");

        // Empty catalog returns None.
        let empty: std::collections::BTreeMap<String, HeroSpec> = Default::default();
        assert!(resolve_hero("focus", &empty).is_none());
    }

    #[test]
    fn space_hero_section_carries_featured_items() {
        use crate::content::space::Section;
        use crate::render::manifest::{HeroSpec, HeroMode};
        let mut hero_catalog = BTreeMap::new();
        hero_catalog.insert("focus".to_string(), HeroSpec { style: "focus".into(), mode: HeroMode::Focus, slots: vec![] });
        let catalog = BTreeMap::new();
        let mut props = HashMap::new();
        props.insert("hero_style".to_string(), toml::Value::String("focus".into()));
        let sections = vec![Section { section_type: "hero".into(), props }];
        let posts = vec![PostView {
            title: "P1".into(), date: "2026-01-01".into(), tags: vec!["t".into()], summary: "s".into(),
            slug: "p1".into(), body: String::new(), url: "/b/x/p1/".into(), sticky: false,
            visibility: "public".into(), parent: String::new(), license: String::new(),
            license_name: String::new(), license_badge: String::new(), license_url: String::new(),
            cover: "/media/p1.jpg".into(), og_image: String::new(), read_time: 1, toc: vec![],
        }];
        let views = allocate_posts_to_sections(&sections, posts, &catalog, &hero_catalog);
        assert_eq!(views[0].items.len(), 1);
        assert_eq!(views[0].items[0].title, "P1");
        assert_eq!(views[0].mode.as_deref(), Some("focus"));
    }

    #[test]
    fn space_index_dispatches_post_sections_through_section_html() {
        // A scaffold blog space renders its post collection via partials/section.html
        // (the `.section--<style>` hook), not a bespoke section_post_*.html.
        let graph = build_test_graph();
        let space = anime_space(&graph);
        let out = render_space_index(&scaffold_engine(), &graph, &scaffold_themes_dir(), space)
            .expect("render space index");
        assert!(
            out.contains("section section--"),
            "a post section must render the generic .section--<style> container",
        );
    }

    #[test]
    fn directory_pages_request_default_scope() {
        let graph = build_test_graph();
        // The /blogs/ directory lists every blog space — it belongs to no single
        // space, so it stays on the site-wide default scope.
        let out = render_blogs_directory(&scaffold_engine(), &graph, &scaffold_themes_dir()).expect("render blogs directory");
        let link = token_link(&out);
        assert!(link.contains("scope=default"), "site-wide directory should request the default scope; got `{link}`");
        assert!(out.contains(r#"data-scope="default""#), "<body> should carry the default scope");
    }

    #[test]
    fn build_card_catalog_returns_vanilla_base_entries() {
        // vanilla-base/theme.toml ships the named [cards.*] catalog; verify
        // build_card_catalog loads and returns every entry (incl. the goo custom).
        let themes_dir = scaffold_themes_dir();
        let catalog = build_card_catalog(&themes_dir, "vanilla-base");
        for key in ["chapter", "glass", "dominant", "minimal", "goo"] {
            assert!(
                catalog.contains_key(key),
                "vanilla-base catalog must contain '{key}'; keys present: {:?}",
                catalog.keys().collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn editorial_section_built_in_renders_via_the_generic_partial() {
        use tera::Context;
        let themes_dir = scaffold_themes_dir();
        // The built-in is in the [sections.*] catalog and owns a CSS block.
        let spec = theme_section_spec(&themes_dir, "vanilla-base", "editorial")
            .expect("editorial section is in the catalog");
        assert_eq!(spec.style, "editorial");
        assert!(
            read_section_css(&themes_dir, "vanilla-base", "editorial").contains(".section--editorial"),
            "editorial owns a sakka-section CSS block keyed to .section--editorial",
        );
        // Render the ONE generic partial with the spec + a sample post — the proof
        // that the card model carries a real arrangement with no bespoke partial.
        let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"]).unwrap();
        let slots = serde_json::to_value(&spec.slots).unwrap();
        let mut ctx = Context::new();
        ctx.insert("section", &serde_json::json!({
            "style": spec.style,
            "slots": slots,
            "posts": [{
                "url": "/b/blog/hello/", "cover": "/media/c.jpg", "title": "Hello World",
                "summary": "A first post.", "tags": ["rust", "web"], "date": "2026-06-17",
                "read_time": 3, "space_name": "Blog",
            }],
        }));
        let html = engine.render("vanilla-base", "partials/section.html", &ctx).unwrap();
        assert!(html.contains("section--editorial"), "container carries the style hook");
        assert!(html.contains("class=\"section-item\""), "one item per post");
        assert!(html.contains("Hello World") && html.contains("item-title"), "title slot");
        assert!(html.contains("rust") && html.contains("item-eyebrow"), "first tag -> kicker");
        assert!(html.contains("A first post.") && html.contains("item-desc"), "summary slot");
        // The cover slot renders the post media. Tera's HTML autoescape leaves
        // `/` unescaped (only `< > & " '` are escaped), so the src keeps raw
        // slashes — same as card.html — assert the class + the filename.
        assert!(html.contains("item-media") && html.contains("c.jpg"), "cover media");
    }

    #[test]
    fn builtin_sections_round_trip_through_the_generic_partial() {
        use tera::Context;
        let themes_dir = scaffold_themes_dir();
        let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"]).unwrap();
        // Every built-in [sections.*] arrangement must be in the catalog, own a
        // `.section--<key>` CSS block, and surface the post fields through the ONE
        // generic partials/section.html — no bespoke section_post_*.html. This list
        // grows as arrangements migrate; a missing CSS block or catalog entry, or a
        // partial that drops a slot, fails here.
        for key in ["editorial", "grid", "list", "masonry", "columns", "hero", "lead"] {
            let spec = theme_section_spec(&themes_dir, "vanilla-base", key)
                .unwrap_or_else(|| panic!("section '{key}' is in the catalog"));
            assert_eq!(spec.style, key, "{key}: spec.style is forced to the key");
            assert!(
                read_section_css(&themes_dir, "vanilla-base", key)
                    .contains(&format!(".section--{key}")),
                "{key}: owns a sakka-section CSS block keyed to .section--{key}",
            );
            let mut ctx = Context::new();
            ctx.insert("section", &serde_json::json!({
                "style": spec.style,
                "slots": serde_json::to_value(&spec.slots).unwrap(),
                "posts": [{
                    "url": "/b/blog/hello/", "cover": "/media/c.jpg", "title": "Hello World",
                    "summary": "A first post.", "tags": ["rust", "web"], "date": "2026-06-17",
                    "read_time": 3, "space_name": "Blog",
                }],
            }));
            let html = engine
                .render("vanilla-base", "partials/section.html", &ctx)
                .unwrap();
            assert!(html.contains(&format!("section--{key}")), "{key}: container style hook");
            assert!(html.contains("class=\"section-item\""), "{key}: one item per post");
            assert!(
                html.contains("Hello World") && html.contains("item-title"),
                "{key}: title slot renders",
            );
        }
    }

    #[test]
    fn theme_card_styles_lists_the_catalog_with_body_flags() {
        let styles: std::collections::HashMap<_, _> =
            theme_card_styles(&scaffold_themes_dir(), "vanilla-base").into_iter().collect();
        // The picker is offered every catalog key — no hardcoded list.
        for key in ["dominant", "glass", "chapter", "minimal", "goo"] {
            assert!(
                styles.contains_key(key),
                "card styles must include '{key}'; got {:?}",
                styles.keys().collect::<Vec<_>>()
            );
        }
        // `minimal` is text-only (no `visual` slot); the others render the face.
        assert_eq!(styles.get("minimal"), Some(&false), "minimal has no body");
        assert_eq!(styles.get("dominant"), Some(&true), "dominant renders the face");
        assert_eq!(styles.get("chapter"), Some(&true), "chapter renders the face");
    }

    #[test]
    fn render_card_style_preview_emits_the_styled_card() {
        let html = render_card_style_preview(&scaffold_themes_dir(), "vanilla-base", "dominant")
            .expect("dominant preview renders");
        assert!(html.contains("space-card--dominant"), "preview carries the style class");
        // The preview INLINES the theme's source CSS (no external /static link), so a
        // not-yet-built / just-edited theme still styles correctly. The class appears
        // both on the card element and in the inlined rules.
        assert!(!html.contains("/static/themes/"), "preview is self-contained (no static link)");
        assert!(
            html.matches("space-card--dominant").count() > 1,
            "the inlined CSS rules are present alongside the card element",
        );
        assert!(html.contains("Sample Space"), "preview renders the sample card content");
        // An unknown style errors rather than rendering a blank or wrong card.
        assert!(render_card_style_preview(&scaffold_themes_dir(), "vanilla-base", "nope").is_err());
    }

    #[test]
    fn render_card_preview_adhoc_uses_given_spec_and_inlines_css() {
        use crate::render::manifest::{CardSlot, CardRegion, CardSource, CardSpec};
        // An ad-hoc spec the catalog does NOT contain (key "wip"), so the preview
        // can only render from the supplied spec — not a saved catalog entry.
        let spec = CardSpec {
            style: "ignored".to_string(),
            corners: false,
            divider: false,
            slots: vec![
                CardSlot { region: CardRegion::Title, source: CardSource::Name, effect: None },
                CardSlot { region: CardRegion::Body, source: CardSource::Visual, effect: None },
            ],
        };
        let distinctive = ".space-card--wip{outline:7px dashed #ff00aa}";
        let html = render_card_preview_adhoc(&scaffold_themes_dir(), "vanilla-base", "wip", &spec, distinctive)
            .expect("ad-hoc preview renders");

        // The card root carries the live key, regardless of the spec's `style`.
        assert!(html.contains("space-card--wip"), "card root uses the live key, not spec.style");
        assert!(!html.contains("space-card--ignored"), "spec.style is overridden by the key");
        // The in-progress CSS is inlined verbatim so the live edit styles the card.
        assert!(html.contains(distinctive), "the given card CSS is inlined into the preview");
        // The sample content + theme CSS are present (same self-contained page).
        assert!(html.contains("Sample Space"), "renders the sample card content");
        assert!(!html.contains("/static/themes/"), "self-contained (no external static link)");
        // The goo filter is present for the `custom`-style effect path.
        assert!(html.contains("id=\"sakka-goo\""), "the goo SVG filter is defined");
    }

    #[test]
    fn preview_neutralizes_style_close_breakout() {
        // CSS containing `</style>` must not close the inline <style> block and
        // break out into markup in the same-origin preview page. The `<` is
        // CSS-escaped so the HTML parser never sees `</style`.
        let evil = ".x{}</style><img src=x onerror=alert(1)>";
        let page = wrap_card_preview_page("x", "<div></div>", evil, "", "");
        assert!(!page.contains("</style><img"), "the breakout payload must be neutralized");
        assert!(page.contains(r"\3c/style><img"), "the < is CSS-escaped (\\3c) so the tag can't close");
        // A different case still neutralizes (the match is case-insensitive).
        let upper = wrap_card_preview_page("x", "", "</STYLE><b>", "", "");
        assert!(!upper.contains("</STYLE><b>"));
    }

    #[test]
    fn render_section_preview_adhoc_uses_given_spec_and_inlines_css() {
        use crate::render::manifest::{CardRegion, PostSource, SectionSlot, SectionSpec};
        // An ad-hoc spec the catalog does NOT contain (key "wip-section"), so the
        // preview can only render from the supplied spec — not a saved catalog entry.
        let spec = SectionSpec {
            style: "ignored".to_string(),
            slots: vec![
                SectionSlot { region: CardRegion::Title, source: PostSource::Title, effect: None },
                SectionSlot { region: CardRegion::Eyebrow, source: PostSource::Tags, effect: None },
            ],
        };
        let distinctive = ".section--wip-section{outline:7px dashed #ff00aa}";
        let html = render_section_preview_adhoc(
            &scaffold_themes_dir(), "vanilla-base", "wip-section", &spec, distinctive,
        )
        .expect("ad-hoc section preview renders");

        // The section container carries the live key, regardless of spec.style.
        assert!(
            html.contains("section--wip-section"),
            "section container uses the live key, not spec.style; html: {}",
            &html[..html.len().min(500)]
        );
        assert!(
            !html.contains("section--ignored"),
            "spec.style is overridden by the key"
        );
        // The in-progress CSS is inlined so the live edit styles the section.
        assert!(html.contains(distinctive), "the given section CSS is inlined into the preview");
        // Tera does not escape '/' in attribute values (only `< > & " '`);
        // assert the filename fragment rather than the raw URL string.
        let has_title = html.contains("Hello World") || html.contains("item-title");
        assert!(has_title, "renders a sample post title or its item-title slot");
        // The preview is self-contained — no links to the static build output.
        assert!(!html.contains("/static/themes/"), "self-contained (no external static link)");
        // The goo filter is defined for styles that use the goo effect.
        assert!(html.contains("id=\"sakka-goo\""), "the goo SVG filter is defined");
    }

    #[test]
    fn render_home_spaces_preview_emits_faithful_cards() {
        // The theme editor's home preview seeds its space cards from this — the
        // real home_spaces.html partial against sample data — so they are
        // byte-identical to production. The hand-written fixture that drifted
        // (using retired .space-card-header / .space-card-desc classes) is gone.
        let html = render_home_spaces_preview(&scaffold_themes_dir(), "vanilla-base")
            .expect("home-spaces preview renders");
        let def = theme_default_card_style(&scaffold_themes_dir(), "vanilla-base");
        assert!(html.contains("home-spaces"), "carries the real section wrapper");
        assert!(
            html.contains(&format!("space-grid--{def}")),
            "grid uses the theme's default card style",
        );
        assert!(
            html.contains(&format!("space-card--{def}")),
            "cards render through the universal partial in the default style",
        );
        assert!(html.contains("card-body"), "universal card body present");
        assert!(html.contains("card-nameplate"), "no-cover sample shows the nameplate");
        assert!(html.contains("Knowledge Base"), "sample spaces render");
        // The retired hand-fixture classes must never reappear.
        assert!(!html.contains("space-card-header"), "no retired header class");
        assert!(!html.contains("space-card-desc"), "no retired desc class");
    }

    #[test]
    fn theme_default_card_style_reads_image_style_validated() {
        // vanilla-base declares [components.cards] image_style = "dominant", a catalog key.
        assert_eq!(theme_default_card_style(&scaffold_themes_dir(), "vanilla-base"), "dominant");
        // An unknown theme (no manifest) falls back to dominant.
        assert_eq!(theme_default_card_style(&scaffold_themes_dir(), "does-not-exist"), "dominant");
    }

    #[test]
    fn home_grid_card_style_is_catalog_driven() {
        let graph = build_test_graph();
        let render = |sections: &str| {
            render_home(&scaffold_engine(), &graph, &scaffold_themes_dir(), sections)
                .expect("home renders")
        };
        // The grid wrapper carries the resolved style (set before the per-space
        // loop), so these are independent of any space's own theme.

        // No card_style → the theme's declared default (vanilla-base = dominant).
        assert!(
            render(r#"[{"type":"spaces"}]"#).contains("space-grid--dominant"),
            "no card_style falls back to the theme default",
        );
        // A catalog key renders directly — the whole point: no per-style branch.
        assert!(
            render(r#"[{"type":"spaces","card_style":"chapter"}]"#).contains("space-grid--chapter"),
            "a catalog key renders directly",
        );
        // A catalog key the legacy CARD_STYLES list never enumerated (glass) must
        // ALSO render directly: the [cards.*] catalog is the single source of
        // truth, not the hardcoded constant. Regression — the home grid
        // pre-filtered card_style through CARD_STYLES, silently dropping glass to
        // the default before the template could resolve it from the catalog.
        assert!(
            render(r#"[{"type":"spaces","card_style":"glass"}]"#).contains("space-grid--glass"),
            "a catalog key outside the legacy CARD_STYLES list still renders",
        );
        // Legacy alias: the old `gallery` value maps to the glass catalog entry.
        let g = render(r#"[{"type":"spaces","card_style":"gallery"}]"#);
        assert!(g.contains("space-grid--glass"), "legacy gallery aliases to glass");
        assert!(!g.contains("space-grid--gallery"), "the legacy class is not emitted");
        // An unknown style → the default, not a dead class or a 500.
        let u = render(r#"[{"type":"spaces","card_style":"nope"}]"#);
        assert!(u.contains("space-grid--dominant"), "unknown style falls back to the default");
        assert!(!u.contains("space-grid--nope"), "the unknown class is not emitted");
    }

    #[test]
    fn home_grid_legacy_custom_card_style_aliases_to_goo() {
        // A prior rename turned the "custom" catalog key into "goo"
        // ([cards.custom] -> [cards.goo]); existing homepages still have
        // "custom" stored in section.card_style (migration 0065's own comment
        // confirms real data sits on the old key). Without an alias,
        // home_spaces.html's `catalog[cs] is defined` guard clamps the unknown
        // "custom" key straight to the theme default, silently dropping the
        // goo poster on upgrade. Regression for that silent data loss.
        let graph = build_test_graph();
        let render = |sections: &str| {
            render_home(&scaffold_engine(), &graph, &scaffold_themes_dir(), sections)
                .expect("home renders")
        };
        let html = render(r#"[{"type":"spaces","card_style":"custom"}]"#);
        assert!(html.contains("space-grid--goo"), "legacy custom aliases to the goo catalog entry");
        assert!(html.contains("space-card--goo"), "cards render through the goo style, not the default");
        assert!(!html.contains("space-grid--custom"), "the retired custom class is never emitted");
        assert!(!html.contains("space-grid--dominant"), "must not silently clamp to the theme default");
        assert!(!html.contains("space-card--dominant"), "cards must not clamp to the theme default style");
    }

    #[test]
    fn home_sections_emit_data_layout() {
        let graph = build_test_graph();
        let render = |sections: &str| {
            render_home(&scaffold_engine(), &graph, &scaffold_themes_dir(), sections)
                .expect("home renders")
        };
        // Spaces: each preset reaches the container as data-layout.
        for l in ["cards", "magazine", "masonry", "list", "broadsheet"] {
            let s = format!(r#"[{{"type":"spaces","layout":"{l}"}}]"#);
            assert!(render(&s).contains(&format!(r#"data-layout="{l}""#)),
                "spaces layout {l} must reach the container");
        }
        // Absent layout → cards (unchanged homepages).
        assert!(render(r#"[{"type":"spaces"}]"#).contains(r#"data-layout="cards""#),
            "absent layout defaults to cards");
        // Unknown layout → cards (clamped, never leaks).
        assert!(render(r#"[{"type":"spaces","layout":"bogus"}]"#).contains(r#"data-layout="cards""#),
            "unknown layout clamps to cards");
        // Posts sections carry it too.
        assert!(render(r#"[{"type":"recent_posts","layout":"masonry"}]"#).contains(r#"data-layout="masonry""#),
            "recent_posts layout reaches the container");
        assert!(render(r#"[{"type":"featured_posts","layout":"list"}]"#).contains(r#"data-layout="list""#),
            "featured_posts layout reaches the container");
    }

    // ── Posts section merge (recent_posts + featured_posts -> posts+source) ──
    // These exercise `resolve_home_sections` directly (the Rust view-model
    // layer this commit unifies) rather than the full `render_home` pipeline:
    // `home.html` doesn't grow a "posts" branch until the next commit, so a
    // "posts"-typed section renders nothing end-to-end until then. What's
    // provable here — and what actually changed — is that the resolved VIEW
    // (post selection, layout, title, section_type, and the new posts_source)
    // is identical between a legacy-typed section and its "posts"+source
    // equivalent.

    fn resolve(graph: &ContentGraph, sections_json: &str) -> Vec<HomeSectionView> {
        let all_posts = all_public_posts(graph);
        let spaces_list = build_spaces_list(graph);
        resolve_home_sections(graph, sections_json, &scaffold_themes_dir(), "vanilla-base", &all_posts, &spaces_list)
    }

    #[test]
    fn posts_type_with_recent_source_resolves_like_recent_posts() {
        let graph = build_test_graph();
        let legacy = resolve(&graph, r#"[{"type":"recent_posts","count":1,"layout":"list","space":"anime"}]"#);
        let merged = resolve(&graph, r#"[{"type":"posts","source":"recent","count":1,"layout":"list","space":"anime"}]"#);

        assert_eq!(legacy[0].section_type, "recent_posts", "legacy sections keep emitting their legacy name");
        assert_eq!(merged[0].section_type, "posts", "new sections emit posts verbatim");

        // Same post selection (count+space filter) and layout for both.
        let urls = |v: &[HomeSectionView]| v[0].posts.iter().map(|p| p.url.clone()).collect::<Vec<_>>();
        assert_eq!(urls(&legacy), urls(&merged));
        assert!(!urls(&legacy).is_empty(), "the fixture space must actually match a post");
        assert_eq!(legacy[0].layout, merged[0].layout);

        // Effective source is carried for the template to read.
        assert_eq!(legacy[0].posts_source.as_deref(), Some("recent"));
        assert_eq!(merged[0].posts_source.as_deref(), Some("recent"));
    }

    #[test]
    fn posts_type_with_featured_source_resolves_like_featured_posts() {
        let graph = build_test_graph();
        let slug = "anime/dragonball/ep-001";
        let legacy = resolve(&graph, &format!(r#"[{{"type":"featured_posts","slugs":["{slug}"],"layout":"masonry"}}]"#));
        let merged = resolve(&graph, &format!(r#"[{{"type":"posts","source":"featured","slugs":["{slug}"],"layout":"masonry"}}]"#));

        assert_eq!(legacy[0].section_type, "featured_posts");
        assert_eq!(merged[0].section_type, "posts");

        let urls = |v: &[HomeSectionView]| v[0].posts.iter().map(|p| p.url.clone()).collect::<Vec<_>>();
        assert_eq!(urls(&legacy), urls(&merged));
        assert_eq!(urls(&legacy).len(), 1, "the fixture slug must resolve to exactly one post");
        assert_eq!(legacy[0].layout, merged[0].layout);

        assert_eq!(legacy[0].posts_source.as_deref(), Some("featured"));
        assert_eq!(merged[0].posts_source.as_deref(), Some("featured"));
    }

    #[test]
    fn posts_title_flows_for_both_sources_blank_is_none() {
        let graph = build_test_graph();

        // Blank/absent title -> None for both sources (the template falls
        // back to the per-source default heading — proved at the template
        // layer once home_posts.html exists).
        let recent_blank = resolve(&graph, r#"[{"type":"posts","source":"recent"}]"#);
        assert_eq!(recent_blank[0].title, None);
        let featured_blank = resolve(&graph, r#"[{"type":"posts","source":"featured","slugs":[]}]"#);
        assert_eq!(featured_blank[0].title, None);

        // An explicit title overrides, for both sources — recent_posts used
        // to hardcode None regardless of a "title" key; it now reads it too.
        let recent_titled = resolve(&graph, r#"[{"type":"posts","source":"recent","title":"Custom Recent"}]"#);
        assert_eq!(recent_titled[0].title.as_deref(), Some("Custom Recent"));
        let featured_titled = resolve(&graph, r#"[{"type":"posts","source":"featured","slugs":[],"title":"Custom Featured"}]"#);
        assert_eq!(featured_titled[0].title.as_deref(), Some("Custom Featured"));

        // The legacy recent_posts name also picks up title flowing now
        // (previously hardcoded None regardless of a "title" key).
        let legacy_recent_titled = resolve(&graph, r#"[{"type":"recent_posts","title":"Legacy Custom"}]"#);
        assert_eq!(legacy_recent_titled[0].title.as_deref(), Some("Legacy Custom"));
    }

    #[test]
    fn posts_type_with_unknown_source_clamps_to_recent() {
        // Mirrors resolve_home_layout's clamp-unknown-to-a-safe-default
        // philosophy: a garbage or missing `source` on a "posts" section
        // must not panic or drop the section — it renders as "recent" (the
        // field's own declared default in the editor schema).
        let graph = build_test_graph();
        let garbage = resolve(&graph, r#"[{"type":"posts","source":"bogus","count":1}]"#);
        assert_eq!(garbage[0].posts_source.as_deref(), Some("recent"));
        assert!(!garbage[0].posts.is_empty(), "clamped to recent selection, not dropped");

        let missing = resolve(&graph, r#"[{"type":"posts","count":1}]"#);
        assert_eq!(missing[0].posts_source.as_deref(), Some("recent"));
    }

    /// Template-level: `home_posts.html` is the ONE partial behind all three
    /// type names. A legacy-typed section must render byte-for-byte the same
    /// user-visible output as its "posts"+source equivalent — heading
    /// (blank-title default AND an explicit override), the space-name line
    /// (recent only), the featured card modifier (featured only), and the
    /// legacy class kept alongside the new stable modifier class.
    #[test]
    fn home_posts_partial_serves_all_three_type_names_with_identical_output() {
        let graph = build_test_graph();
        let render = |sections: &str| {
            render_home(&scaffold_engine(), &graph, &scaffold_themes_dir(), sections)
                .expect("home renders")
        };

        let legacy_recent = render(r#"[{"type":"recent_posts","count":2}]"#);
        let merged_recent = render(r#"[{"type":"posts","source":"recent","count":2}]"#);
        for html in [&legacy_recent, &merged_recent] {
            assert!(html.contains("<h2>Recent Posts</h2>"), "blank title falls back to the recent default heading");
            assert!(html.contains("post-card-space"), "recent shows the space-name line");
            assert!(!html.contains("post-card--featured"), "recent never gets the featured modifier");
            assert!(html.contains(r#"class="home-posts home-posts--recent home-recent-posts""#),
                "the legacy class survives alongside the new stable modifier");
        }

        let slug = "anime/dragonball/ep-001";
        let legacy_featured = render(&format!(r#"[{{"type":"featured_posts","slugs":["{slug}"]}}]"#));
        let merged_featured = render(&format!(r#"[{{"type":"posts","source":"featured","slugs":["{slug}"]}}]"#));
        for html in [&legacy_featured, &merged_featured] {
            assert!(html.contains("<h2>Featured</h2>"), "blank title falls back to the featured default heading");
            assert!(html.contains("post-card--featured"), "featured gets the card modifier");
            assert!(!html.contains("post-card-space"), "featured has no space-name line");
            assert!(html.contains(r#"class="home-posts home-posts--featured home-featured-posts""#),
                "the legacy class survives alongside the new stable modifier");
        }

        // A title override wins over the per-source default heading, for both sources.
        let titled_recent = render(r#"[{"type":"posts","source":"recent","title":"Custom Heading"}]"#);
        assert!(titled_recent.contains("<h2>Custom Heading</h2>"));
        assert!(!titled_recent.contains("<h2>Recent Posts</h2>"));

        let titled_featured = render(&format!(
            r#"[{{"type":"posts","source":"featured","slugs":["{slug}"],"title":"Custom Featured"}}]"#
        ));
        assert!(titled_featured.contains("<h2>Custom Featured</h2>"));
        assert!(!titled_featured.contains("<h2>Featured</h2>"));
    }

    #[test]
    fn builtin_card_styles_are_marker_wrapped() {
        use crate::render::card_blocks::extract_block;
        let toml = std::fs::read_to_string(scaffold_themes_dir().join("vanilla-base/theme.toml")).unwrap();
        let css = std::fs::read_to_string(scaffold_themes_dir().join("vanilla-base/static/style.css")).unwrap();
        for key in ["dominant", "glass", "chapter", "minimal", "goo"] {
            let topen = format!("# >>> sakka-card:{key}");
            let tclose = format!("# <<< sakka-card:{key}");
            assert!(extract_block(&toml, &topen, &tclose).is_some(), "{key} toml block");
            let copen = format!("/* >>> sakka-card:{key} */");
            let cclose = format!("/* <<< sakka-card:{key} */");
            let block = extract_block(&css, &copen, &cclose).unwrap_or_default();
            assert!(block.contains(&format!(".space-card--{key}")), "{key} css block");
        }
    }

    #[test]
    fn read_card_css_returns_the_marker_block() {
        let css = read_card_css(&scaffold_themes_dir(), "vanilla-base", "chapter");
        assert!(css.contains(".space-card--chapter"));
        assert!(read_card_css(&scaffold_themes_dir(), "vanilla-base", "nope").is_empty());
    }

    #[test]
    fn hero_catalog_resolves_across_inheritance() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("base");
        std::fs::create_dir_all(base.join("static")).unwrap();
        std::fs::write(
            base.join("theme.toml"),
            "name=\"base\"\n[heroes.focus]\nstyle=\"focus\"\nmode=\"focus\"\n[hero_decorators.rune]\nstyle=\"rune\"\naccepts_image=true\n"
        ).unwrap();
        std::fs::write(
            base.join("static/style.css"),
            "/* >>> sakka-hero:focus */\n.hero--focus{display:grid}\n/* <<< sakka-hero:focus */\n"
        ).unwrap();
        let child = dir.path().join("child");
        std::fs::create_dir_all(&child).unwrap();
        std::fs::write(
            child.join("theme.toml"),
            "name=\"child\"\ninherits=\"base\"\n"
        ).unwrap();

        let heroes = build_hero_catalog(dir.path(), "child");
        assert!(heroes.contains_key("focus"), "child inherits base hero");
        let decos = build_hero_decorator_catalog(dir.path(), "child");
        assert!(decos["rune"].accepts_image);
        assert!(read_hero_css(dir.path(), "base", "focus").contains(".hero--focus"));
    }

    #[test]
    fn hero_partial_focus_mode_renders_expected_structure() {
        use tera::Context;
        // Verify partials/hero.html is syntactically valid Tera and renders the
        // expected structural markers for focus mode (focus lead + marquee sidebar).
        let themes_dir = scaffold_themes_dir();
        let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"])
            .expect("load vanilla-base scaffold theme");
        let mut ctx = Context::new();
        ctx.insert("section", &serde_json::json!({
            "section_type": "hero",
            "style": "focus",
            "mode": "focus",
            "slots": [],
            "items": [
                {
                    "link": "/b/tales/post-one/",
                    "cover": "/media/cover1.jpg",
                    "title": "First Post Title",
                    "summary": "Summary of the first post.",
                    "kicker": "fiction",
                    "date": "2026-06-01",
                },
                {
                    "link": "/b/tales/post-two/",
                    "cover": "/media/cover2.jpg",
                    "title": "Second Post Title",
                    "summary": "Summary of the second post.",
                    "kicker": "fantasy",
                    "date": "2026-06-05",
                },
                {
                    "link": "/b/tales/post-three/",
                    "cover": "/media/cover3.jpg",
                    "title": "Third Post Title",
                    "summary": "Summary of the third post.",
                    "kicker": "sci-fi",
                    "date": "2026-06-10",
                },
            ],
            "props": {
                "decorator": "rune",
            },
        }));
        ctx.insert("space", &serde_json::json!({
            "name": "The Rune Tales",
            "base_path": "/b/tales",
            "description": "Stories from the rune world.",
        }));
        ctx.insert("categories", &serde_json::json!([
            { "slug": "fiction", "name": "Fiction" },
            { "slug": "essays", "name": "Essays" },
        ]));
        ctx.insert("site", &serde_json::json!({ "base_url": "" }));

        let html = engine
            .render("vanilla-base", "partials/hero.html", &ctx)
            .expect("hero partial renders without template error");

        // Outer decorator frame with the correct variant class.
        assert!(
            html.contains("hero-deco--rune"),
            "decorator class rendered; html snippet: {}",
            &html[..html.len().min(600)]
        );
        // Inner hero variant class.
        assert!(html.contains("hero--focus"), "hero style class rendered");
        // Focus mode sidebar: the marquee index element.
        assert!(html.contains("np-index"), "np-index sidebar rendered in focus mode");
        // Focus lead article.
        assert!(html.contains("focus-lead"), "focus-lead article rendered");
        // No carousel markup in focus mode.
        assert!(!html.contains("sakka-carousel"), "carousel must not appear in focus mode");
    }

    #[test]
    fn hero_partial_carousel_mode_renders_expected_structure() {
        use tera::Context;
        // Verify partials/hero.html carousel mode renders carousel-slide elements.
        let themes_dir = scaffold_themes_dir();
        let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"])
            .expect("load vanilla-base scaffold theme");
        let mut ctx = Context::new();
        ctx.insert("section", &serde_json::json!({
            "section_type": "hero",
            "style": "carousel",
            "mode": "carousel",
            "slots": [],
            "items": [
                {
                    "link": "/b/blog/slide-one/",
                    "cover": "/media/slide1.jpg",
                    "title": "Slide One",
                    "summary": "First slide summary.",
                    "kicker": "news",
                    "date": "2026-06-01",
                },
                {
                    "link": "/b/blog/slide-two/",
                    "cover": "/media/slide2.jpg",
                    "title": "Slide Two",
                    "summary": "Second slide summary.",
                    "kicker": "tech",
                    "date": "2026-06-02",
                },
            ],
            "props": {},
        }));
        ctx.insert("space", &serde_json::json!({
            "name": "Sample Blog",
            "base_path": "/b/blog",
            "description": "A sample blog.",
        }));
        ctx.insert("categories", &serde_json::json!([
            { "slug": "news", "name": "News" },
        ]));
        ctx.insert("site", &serde_json::json!({ "base_url": "" }));

        let html = engine
            .render("vanilla-base", "partials/hero.html", &ctx)
            .expect("hero partial carousel renders without template error");

        // Carousel mode: the sakka-carousel hook and slide elements.
        assert!(html.contains("sakka-carousel"), "sakka-carousel class rendered");
        assert!(html.contains("carousel-slide"), "carousel-slide articles rendered");
        // No focus-mode sidebar in carousel mode.
        assert!(!html.contains("np-index"), "np-index must not appear in carousel mode");
    }

    #[test]
    fn hero_catalog_presence_and_css_blocks_in_vanilla_base() {
        // RED phase: fails until [heroes.focus], [heroes.carousel], [hero_decorators.rune]
        // are added to theme.toml and their CSS marker blocks are added to style.css.
        let dir = scaffold_themes_dir();

        // Catalog: focus + carousel hero styles are present with correct mode strings.
        let hero_styles: std::collections::HashMap<_, _> =
            theme_hero_styles(&dir, "vanilla-base").into_iter().collect();
        assert!(
            hero_styles.contains_key("focus"),
            "vanilla-base must declare [heroes.focus]; keys: {:?}",
            hero_styles.keys().collect::<Vec<_>>()
        );
        assert_eq!(
            hero_styles.get("focus").map(String::as_str),
            Some("focus"),
            "focus mode must be \"focus\"",
        );
        assert!(
            hero_styles.contains_key("carousel"),
            "vanilla-base must declare [heroes.carousel]",
        );
        assert_eq!(
            hero_styles.get("carousel").map(String::as_str),
            Some("carousel"),
            "carousel mode must be \"carousel\"",
        );

        // Catalog: rune decorator with accepts_image = true.
        let decos: std::collections::HashMap<_, _> =
            theme_hero_decorators(&dir, "vanilla-base").into_iter().collect();
        assert!(
            decos.contains_key("rune"),
            "vanilla-base must declare [hero_decorators.rune]; keys: {:?}",
            decos.keys().collect::<Vec<_>>()
        );
        assert_eq!(
            decos.get("rune").copied(),
            Some(true),
            "rune decorator must have accepts_image = true",
        );

        // CSS blocks: focus block is non-empty and contains .hero--focus.
        let focus_css = read_hero_css(&dir, "vanilla-base", "focus");
        assert!(
            !focus_css.is_empty(),
            "sakka-hero:focus CSS block must not be empty",
        );
        assert!(
            focus_css.contains(".hero--focus"),
            "sakka-hero:focus block must contain .hero--focus",
        );

        // CSS blocks: rune deco block is non-empty and contains .hero-deco--rune.
        let rune_css = read_hero_deco_css(&dir, "vanilla-base", "rune");
        assert!(
            !rune_css.is_empty(),
            "sakka-hero-deco:rune CSS block must not be empty",
        );
        assert!(
            rune_css.contains(".hero-deco--rune"),
            "sakka-hero-deco:rune block must contain .hero-deco--rune",
        );
    }

    #[test]
    fn render_home_renders_catalog_hero_for_spaces_source() {
        // Wires the catalog-driven hero arm: resolve_home_sections now calls
        // resolve_hero + home_hero_feed (no longer dead_code) and the home
        // includes partials/hero.html (not the retired home_hero.html).
        let graph = build_test_graph();
        let sections = r#"[{"type":"hero","hero_style":"focus","decorator":"rune","source":"spaces","limit":5}]"#;
        let html = render_home(&scaffold_engine(), &graph, &scaffold_themes_dir(), sections)
            .expect("home renders with catalog hero");
        assert!(html.contains("hero-stage"), "home must render the catalog hero shell");
        assert!(html.contains("hero--focus"), "focus hero style hook present");
    }

    #[test]
    fn hero_style_preview_renders_sample() {
        let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scaffold/themes");
        // Skip if scaffold path differs in CI; the assertion is structural.
        if !themes.join("vanilla-base/theme.toml").exists() {
            return;
        }
        let html = render_hero_style_preview(&themes, "vanilla-base", "focus").unwrap();
        assert!(html.contains("hero--focus"));
    }

    #[test]
    fn hero_decorator_preview_renders_sample() {
        let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scaffold/themes");
        // Skip if scaffold path differs in CI; the assertion is structural.
        if !themes.join("vanilla-base/theme.toml").exists() {
            return;
        }
        let html = render_hero_decorator_preview(&themes, "vanilla-base", "rune").unwrap();
        assert!(html.contains("hero-deco--rune"));
    }

    #[test]
    fn render_hero_fragment_uses_real_partial_with_section_props() {
        let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scaffold/themes");
        // Skip if scaffold path differs in CI; the assertion is structural.
        if !themes.join("vanilla-base/theme.toml").exists() {
            return;
        }
        let props = serde_json::json!({
            "hero_style": "focus", "decorator": "rune", "top_bar": true,
            "sidebar_bg": "solid", "mascot_size": "lg",
        });
        let html = render_hero_fragment(&themes, "vanilla-base", &props).unwrap();
        assert!(html.contains("hero-stage"), "renders the real hero partial");
        assert!(html.contains("hero--focus"));
        assert!(html.contains("hero-deco--rune"), "carries the section's decorator");
        assert!(!html.contains("<!DOCTYPE"), "fragment only — no page wrapper");
    }

    /// The mascot src renders as `/media/{hero_image}`, so the stored value is
    /// the media-relative path — and a legacy "media/…"-prefixed value (the old
    /// hand-typed placeholder suggested it; the first media-picker wiring stored
    /// it) must normalize to the same src instead of the 404ing
    /// `/media/media/…` double prefix that made mascots invisibly break.
    /// `hero_image` is normalized server-side (`normalize_media_src`) and the
    /// template renders it through a single `{{ img }}` interpolation. Tera's
    /// autoescape leaves `/` unescaped (only `< > & " '` are escaped), so the
    /// resolved src keeps raw slashes — same as `item.cover` and the
    /// card-visual `src` elsewhere in this file.
    #[test]
    fn hero_mascot_src_tolerates_media_prefixed_values() {
        let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scaffold/themes");
        if !themes.join("vanilla-base/theme.toml").exists() {
            return;
        }
        for stored in ["test-mascot.png", "media/test-mascot.png"] {
            let props = serde_json::json!({
                "hero_style": "focus", "decorator": "rune", "hero_image": stored,
            });
            let html = render_hero_fragment(&themes, "vanilla-base", &props).unwrap();
            assert!(
                html.contains("/media/test-mascot.png"),
                "stored {stored:?} must render the media-relative src (Tera-escaped); got: {}",
                html.split("mascot-photo").nth(1).map(|s| &s[..s.len().min(120)]).unwrap_or("<no mascot>"),
            );
            assert!(
                !html.contains("media/media"),
                "stored {stored:?} must not double the /media prefix"
            );
        }
    }

    /// `hero_image` values can also be absolute URLs: an S3/CDN-backed media
    /// library returns `{backend_base_url}/{filename}`, e.g.
    /// `https://cdn.example.com/x.png` (see `config::backend_base_url_s3`).
    /// `normalize_media_src` must pass an absolute URL or an already-rooted
    /// path through unchanged, and only prefix `/media/` onto a bare local
    /// filename — otherwise a CDN-backed mascot renders
    /// `src="/media/https://cdn.example.com/x.png"` and 404s.
    #[test]
    fn hero_mascot_src_passes_through_absolute_and_rooted_urls() {
        let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scaffold/themes");
        if !themes.join("vanilla-base/theme.toml").exists() {
            return;
        }
        let render_src = |hero_image: &str| {
            let props = serde_json::json!({
                "hero_style": "focus", "decorator": "rune", "hero_image": hero_image,
            });
            render_hero_fragment(&themes, "vanilla-base", &props).unwrap()
        };

        // An S3/CDN absolute URL passes through unchanged — no /media/ prefix.
        let html = render_src("https://cdn.example.com/x.png");
        assert!(
            html.contains("src=\"https://cdn.example.com/x.png\""),
            "absolute URL must render verbatim (Tera-escaped), no /media/ prefix; got: {}",
            html.split("mascot-photo").nth(1).map(|s| &s[..s.len().min(160)]).unwrap_or("<no mascot>"),
        );
        assert!(!html.contains("media/https"), "must not prefix /media/ onto an absolute URL");

        // A bare local filename still gets the /media/ prefix.
        let html = render_src("mascot.png");
        assert!(
            html.contains("src=\"/media/mascot.png\""),
            "bare filename must still resolve to /media/mascot.png; got: {}",
            html.split("mascot-photo").nth(1).map(|s| &s[..s.len().min(160)]).unwrap_or("<no mascot>"),
        );

        // An already-rooted path passes through unchanged too.
        let html = render_src("/custom/x.png");
        assert!(
            html.contains("src=\"/custom/x.png\""),
            "rooted path must pass through unchanged; got: {}",
            html.split("mascot-photo").nth(1).map(|s| &s[..s.len().min(160)]).unwrap_or("<no mascot>"),
        );
    }

    #[test]
    fn render_home_preview_reflects_card_style_chrome_and_mode() {
        let dir = scaffold_themes_dir();
        let graph = build_test_graph();
        let engine = TemplateEngine::load(&dir, &["vanilla-base"])
            .expect("load vanilla-base scaffold theme");

        // Use the correct JSON key ("type") that resolve_home_sections expects.
        let sections = r#"[{"type":"spaces","card_style":"minimal"}]"#;
        let chrome = PreviewChrome { footer_text: "MY FOOTER".into(), show_title: true, ..Default::default() };

        let html = render_home_preview(&engine, &graph, &dir, sections, &chrome, "dark").unwrap();

        assert!(html.contains("space-card--minimal"), "spaces section must render the chosen card_style");
        assert!(html.contains("MY FOOTER"), "footer must reflect the unsaved chrome, not saved settings");
        assert!(
            html.contains(r#"setAttribute('data-theme',"dark")"#)
                || html.contains(r#"data-theme="dark""#),
            "mode must be forced to dark"
        );
    }

    /// A minimal site-only graph (no spaces/content — irrelevant to `<html>`
    /// attribute emission) with a chosen `admin_bar_style` override. Isolates
    /// the test from `build_test_graph()`'s fixture, which always leaves the
    /// setting unset.
    fn graph_with_admin_bar_style(style: Option<&str>) -> ContentGraph {
        use crate::config::SiteConfig;
        let config = SiteConfig {
            title: "Test".to_string(),
            base_url: "https://example.com".to_string(),
            description: None,
            default_theme: None,
            homepage_theme: None,
            api_token_hash: None,
            setup_token_hash: None,
            instance_host: None,
            trusted_proxies: Vec::new(),
            posts_per_page: None,
            locale: None,
            date_format: None,
            headers: Default::default(),
            git: Default::default(),
            media: Default::default(),
            hooks: Default::default(),
            editor: Default::default(),
            default_license: None,
            default_visibility: None,
            icon: None,
            oidc: vec![],
            footer_text: None,
            admin_bar_style: style.map(str::to_string),
            show_license_footer: true,
            show_license_badge: true,
            nav_links: vec![],
            nav_pages: vec![],
            logo_url: String::new(),
            logo_position: String::new(),
            logo_size: String::new(),
            show_title: true,
            snippets: vec![],
            security: Default::default(),
            monitoring: Default::default(),
            server: Default::default(),
        };
        ContentGraph::load(std::path::Path::new("__no_such_admin_bar_fixture_dir__"), config, false, None)
            .expect("load site-only graph")
    }

    /// The stored instance setting becomes the reader bar's default via a
    /// `<html data-admin-bar>` attribute — `site.admin_bar_style` was already
    /// stored and editable but nothing rendered it, so it had no effect.
    #[test]
    fn admin_bar_style_setting_becomes_the_html_data_attribute() {
        let graph = graph_with_admin_bar_style(Some("strip"));
        let out = render_page(&scaffold_engine(), &graph, "Test Page", "html", "<p>hi</p>")
            .expect("render page");
        assert!(
            out.contains(r#"data-admin-bar="strip""#),
            "<html> should carry the instance admin-bar-style default when the setting is 'strip'; got: {}",
            out.lines().find(|l| l.contains("<html")).unwrap_or("<no <html> line>"),
        );
    }

    /// An unset instance setting must render an empty attribute — never the
    /// literal "None", never a silently baked-in mode. reader.js's own
    /// hardcoded 'floating' fallback (not the template) owns that default.
    #[test]
    fn admin_bar_style_unset_yields_empty_html_data_attribute() {
        let graph = graph_with_admin_bar_style(None);
        let out = render_page(&scaffold_engine(), &graph, "Test Page", "html", "<p>hi</p>")
            .expect("render page");
        assert!(
            out.contains("data-admin-bar=\"\">"),
            "unset admin_bar_style must render an empty attribute; got: {}",
            out.lines().find(|l| l.contains("<html")).unwrap_or("<no <html> line>"),
        );
    }
}
