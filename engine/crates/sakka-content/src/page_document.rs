//! Versioned section-page authoring contract. Validation bounds authored data
//! and scopes CSS; named JavaScript remains trusted administrator code.

use anyhow::{Result, bail};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

mod media;
pub use media::*;
mod collections;
mod compatibility;
pub use collections::*;
mod featured;
pub use featured::*;

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct PageDocument {
    #[serde(default = "version")]
    pub version: u32,
    #[serde(default)]
    pub theme: Option<String>,
    #[serde(default)]
    pub space: Option<String>,
    #[serde(default)]
    pub css: String,
    #[serde(default)]
    pub css_enabled: bool,
    #[serde(default)]
    pub script: Option<String>,
    #[serde(default)]
    pub script_enabled: bool,
    #[serde(default)]
    pub sections: Vec<PageSection>,
}

fn version() -> u32 {
    3
}
fn count() -> Option<u32> {
    Some(6)
}
fn cards() -> String {
    "cards".into()
}

impl Default for PageDocument {
    fn default() -> Self {
        Self {
            version: version(),
            theme: None,
            space: None,
            css: String::new(),
            css_enabled: false,
            script: None,
            script_enabled: false,
            sections: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PageSection {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub links: std::collections::BTreeMap<String, crate::navigation::LinkDestination>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_on: Option<crate::sidebar_document::SectionAudience>,
    #[serde(default)]
    pub style: String,
    #[serde(default)]
    pub band: SectionBand,
    #[serde(default)]
    pub reveal: Reveal,
    #[serde(default)]
    pub css: String,
    #[serde(default)]
    pub css_enabled: bool,
    #[serde(default)]
    pub script: Option<String>,
    #[serde(default)]
    pub script_enabled: bool,
    #[serde(flatten)]
    pub props: PageSectionProps,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PageSectionProps {
    FeaturedPosts {
        #[serde(flatten)]
        feature: FeaturedPosts,
    },
    Masthead {},
    Hero {
        #[serde(default)]
        title: String,
        #[serde(default)]
        subtitle: String,
        #[serde(default)]
        cta_text: String,
        #[serde(default)]
        cta_url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cta_target: Option<crate::navigation::Destination>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cta_section_id: Option<String>,
        #[serde(default)]
        hero_image: String,
        #[serde(default)]
        background_video: String,
        #[serde(default)]
        video_poster: String,
        #[serde(default)]
        video_autoplay: bool,
        #[serde(default)]
        video_loop: bool,
        #[serde(default)]
        hero_style: HeroStyle,
        #[serde(default)]
        layers: Vec<HeroLayer>,
        #[serde(default)]
        buttons: Vec<PageButton>,
    },
    Carousel {
        #[serde(default)]
        title: String,
        #[serde(default)]
        slides: Vec<CarouselSlide>,
        #[serde(default = "enabled")]
        loop_slides: bool,
        #[serde(default)]
        autoplay: bool,
        #[serde(default = "slide_interval")]
        interval: u32,
    },
    Video {
        #[serde(default)]
        title: String,
        #[serde(default)]
        url: String,
        #[serde(default)]
        poster: String,
        #[serde(default)]
        presentation: VideoPresentation,
    },
    Tabs {
        #[serde(default)]
        title: String,
        #[serde(default)]
        tabs: Vec<PageTab>,
    },
    Group {
        #[serde(default)]
        sections: Vec<PageSection>,
    },
    Gallery {
        #[serde(default)]
        title: String,
        #[serde(default)]
        images: Vec<GalleryImage>,
    },
    Text {
        #[serde(default)]
        title: String,
        #[serde(default)]
        body: String,
    },
    Buttons {
        #[serde(default)]
        title: String,
        #[serde(default)]
        body: String,
        #[serde(default)]
        items: Vec<PageButton>,
    },
    Posts {
        #[serde(default)]
        title: String,
        #[serde(default)]
        source: PostsSource,
        #[serde(default = "post_count")]
        count: Option<u32>,
        #[serde(default)]
        pagination: bool,
        #[serde(default)]
        space: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        category: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tag: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        byline: Option<String>,
        #[serde(default)]
        slugs: Vec<String>,
        #[serde(default)]
        allocation: PostsAllocation,
        #[serde(default)]
        presentation: PostsPresentation,
    },
    Spaces {
        #[serde(default)]
        title: String,
        // None lists every public space.
        #[serde(default = "count")]
        count: Option<u32>,
        #[serde(default = "cards")]
        layout: String,
        #[serde(default = "standard")]
        card_style: String,
    },
}
fn standard() -> String {
    "standard".into()
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HeroStyle {
    #[default]
    Split,
    Stack,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PostsSource {
    #[default]
    Recent,
    Featured,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GalleryImage {
    pub src: String,
    #[serde(default)]
    pub alt: String,
    #[serde(default)]
    pub caption: String,
    #[serde(default)]
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<crate::navigation::Destination>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PageButton {
    pub label: String,
    #[serde(default)]
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<crate::navigation::Destination>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_id: Option<String>,
    #[serde(default)]
    pub image: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PageDraft {
    pub title: String,
    pub document: PageDocument,
    pub in_nav: bool,
    #[serde(default)]
    pub nav_order: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PageEditorState {
    pub slug: String,
    pub draft: PageDraft,
    pub revision: i64,
    pub published_revision: Option<i64>,
    #[serde(default)]
    pub publication: Option<crate::publication_operation::PublicationOperation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ManagedSnippet {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "type")]
    pub snippet_type: String,
    pub code: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub sort_order: i32,
    #[serde(default)]
    pub placement: SnippetPlacement,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SnippetPlacement {
    #[default]
    Site,
    Pages,
}

/// Names safe for an unescaped CSS ID selector and a single path component.
pub fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 96
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Validate before persistence and again before rendering. Disabled CSS is
/// checked too, so enabling it later cannot reveal an unvalidated payload.
impl PageDocument {
    pub fn validate(&self, slug: &str) -> Result<()> {
        if !matches!(self.version, 2 | 3) {
            bail!("Unsupported page document version");
        }
        if !valid_identifier(slug) {
            bail!("Invalid section-page slug");
        }
        if self.sections.len() > 64 {
            bail!("A page supports at most 64 sections");
        }
        if serde_json::to_vec(self)?.len() > 1024 * 1024 {
            bail!("Page document exceeds 1 MiB");
        }
        for name in [&self.theme, &self.space].into_iter().flatten() {
            if !valid_identifier(name) {
                bail!("Invalid theme or space identifier");
            }
        }
        let mut all_sections = Vec::new();
        collect_sections(&self.sections, 0, &mut all_sections)?;
        let css_size: usize =
            self.css.len() + all_sections.iter().map(|s| s.css.len()).sum::<usize>();
        if css_size > 64 * 1024 {
            bail!("Page CSS exceeds 64 KiB");
        }
        scoped_css(&self.css, &format!("page-{slug}"))?;
        validate_script_id(self.script.as_deref())?;
        let mut ids = HashSet::new();
        let mut paginated = false;
        for section in all_sections {
            if self.version < 3 && section.has_portable_links() {
                bail!("Portable links require page document version 3");
            }
            if section.links.len() > 100 {
                bail!("A section supports at most 100 text links");
            }
            for (marker, link) in &section.links {
                if !crate::navigation::valid_map_key(marker) {
                    bail!("Invalid text link identity");
                }
                link.validate()?;
            }
            match &section.props {
                PageSectionProps::Text { body, .. } | PageSectionProps::Buttons { body, .. } => {
                    crate::navigation::resolve::validate_rich_text_markers(body, &section.links)?;
                }
                PageSectionProps::Carousel { slides, .. } => {
                    for slide in slides {
                        crate::navigation::resolve::validate_rich_text_markers(
                            &slide.body,
                            &section.links,
                        )?;
                    }
                }
                _ => {}
            }
            if !valid_identifier(&section.id) || !ids.insert(&section.id) {
                bail!("Section IDs must be valid and unique");
            }
            if section.name.len() > 256 {
                bail!("Section name exceeds 256 bytes");
            }
            if !section.style.is_empty() && !valid_identifier(&section.style) {
                bail!("Invalid section style");
            }
            section.band.validate()?;
            scoped_css(&section.css, &format!("section-{}", section.id))?;
            validate_script_id(section.script.as_deref())?;
            match &section.props {
                PageSectionProps::FeaturedPosts { feature } => feature.validate()?,
                PageSectionProps::Masthead {} => {}
                PageSectionProps::Hero {
                    cta_url,
                    cta_target,
                    cta_section_id,
                    hero_image,
                    background_video,
                    video_poster,
                    layers,
                    buttons,
                    ..
                } => {
                    crate::navigation::validate_authored_link(
                        cta_url,
                        cta_target.as_ref(),
                        cta_section_id.as_deref(),
                    )?;
                    validate_url(hero_image, true)?;
                    validate_local_media(background_video, &["mp4", "webm", "ogv"])?;
                    validate_local_media(
                        video_poster,
                        &["png", "jpg", "jpeg", "webp", "avif", "gif"],
                    )?;
                    validate_items(layers.iter().map(|l| l.id.as_str()), 16)?;
                    for layer in layers {
                        validate_url(&layer.src, true)?;
                        validate_url(&layer.mobile_src, true)?;
                    }
                    validate_buttons(buttons)?;
                }
                PageSectionProps::Gallery { images, .. } => {
                    if images.len() > 32 {
                        bail!("A gallery supports at most 32 images");
                    }
                    for image in images {
                        validate_url(&image.src, true)?;
                        crate::navigation::validate_authored_link(
                            &image.url,
                            image.target.as_ref(),
                            image.section_id.as_deref(),
                        )?;
                    }
                }
                PageSectionProps::Buttons { items, .. } => {
                    validate_buttons(items)?;
                }
                PageSectionProps::Posts {
                    count,
                    pagination,
                    slugs,
                    space,
                    category,
                    tag,
                    byline,
                    allocation,
                    presentation,
                    ..
                } => {
                    validate_posts(*count, *allocation, presentation, *pagination)?;
                    if *pagination {
                        if paginated {
                            bail!(
                                "Only one Posts section can paginate, with at least one post per page"
                            );
                        }
                        paginated = true;
                    }
                    if slugs.len() > 64
                        || slugs.iter().any(|s| {
                            s.len() > 512
                                || s.contains(['\\', '\0'])
                                || s.split('/').any(|p| !valid_identifier(p))
                        })
                    {
                        bail!("Invalid or excessive post slugs");
                    }
                    if space
                        .as_ref()
                        .is_some_and(|s| !s.is_empty() && !valid_identifier(s))
                    {
                        bail!("Invalid posts space");
                    }
                    if category
                        .as_ref()
                        .is_some_and(|s| !s.is_empty() && !valid_identifier(s))
                    {
                        bail!("Invalid posts category");
                    }
                    if tag
                        .as_ref()
                        .is_some_and(|s| s.len() > 128 || s.chars().any(char::is_control))
                    {
                        bail!("Invalid posts tag");
                    }
                    if byline
                        .as_ref()
                        .is_some_and(|s| s.len() > 256 || s.chars().any(char::is_control))
                    {
                        bail!("Invalid posts byline");
                    }
                }
                PageSectionProps::Spaces {
                    count,
                    layout,
                    card_style,
                    ..
                } => {
                    validate_collection(*count, layout)?;
                    if !valid_identifier(card_style) {
                        bail!("Invalid card style");
                    }
                }
                PageSectionProps::Carousel {
                    slides, interval, ..
                } => {
                    validate_items(slides.iter().map(|s| s.id.as_str()), 32)?;
                    if !(1000..=60000).contains(interval) {
                        bail!("Slide interval must be 1000–60000 ms");
                    }
                    for slide in slides {
                        validate_url(&slide.heading_image, true)?;
                        if slide.details.len() > 32 {
                            bail!("A slide supports at most 32 details");
                        }
                        validate_url(&slide.image, true)?;
                        validate_url(&slide.mobile_image, true)?;
                        validate_url(&slide.thumbnail, true)?;
                        crate::navigation::validate_authored_link(
                            &slide.url,
                            slide.target.as_ref(),
                            slide.section_id.as_deref(),
                        )?;
                    }
                }
                PageSectionProps::Video { url, poster, .. } => {
                    video_source(url)?;
                    validate_url(poster, true)?;
                }
                PageSectionProps::Tabs { tabs, .. } => {
                    validate_items(tabs.iter().map(|t| t.id.as_str()), 16)?;
                    if tabs
                        .iter()
                        .any(|t| t.label.trim().is_empty() || t.label.len() > 256)
                    {
                        bail!("Tab labels must contain 1–256 bytes");
                    }
                }
                PageSectionProps::Text { .. } | PageSectionProps::Group { .. } => {}
            }
        }
        Ok(())
    }
}

fn collect_sections<'a>(
    sections: &'a [PageSection],
    depth: usize,
    out: &mut Vec<&'a PageSection>,
) -> Result<()> {
    for section in sections {
        out.push(section);
        if out.len() > 64 {
            bail!("A page supports at most 64 sections");
        }
        match &section.props {
            PageSectionProps::Tabs { tabs, .. } => {
                if depth >= 2 {
                    bail!("Sections support at most two container levels");
                }
                for tab in tabs {
                    collect_sections(&tab.sections, depth + 1, out)?;
                }
            }
            PageSectionProps::Group { sections } => {
                if depth >= 2 {
                    bail!("Sections support at most two container levels");
                }
                collect_sections(sections, depth + 1, out)?;
            }
            _ => {}
        }
    }
    Ok(())
}

impl PageDocument {
    /// Return bounded section targets in document order, including nested children.
    pub fn all_sections(&self) -> Result<Vec<&PageSection>> {
        let mut out = Vec::new();
        collect_sections(&self.sections, 0, &mut out)?;
        Ok(out)
    }
}

impl PageSection {
    pub fn has_portable_links(&self) -> bool {
        !self.links.is_empty()
            || match &self.props {
                PageSectionProps::Hero {
                    cta_target,
                    buttons,
                    ..
                } => cta_target.is_some() || buttons.iter().any(|b| b.target.is_some()),
                PageSectionProps::Buttons { items, .. } => items.iter().any(|b| b.target.is_some()),
                PageSectionProps::Gallery { images, .. } => {
                    images.iter().any(|i| i.target.is_some())
                }
                PageSectionProps::Carousel { slides, .. } => {
                    slides.iter().any(|s| s.target.is_some())
                }
                _ => false,
            }
    }
}

fn validate_items<'a>(items: impl Iterator<Item = &'a str>, max: usize) -> Result<()> {
    let mut ids = HashSet::new();
    for id in items {
        if !valid_identifier(id) || !ids.insert(id) || ids.len() > max {
            bail!("Collection IDs must be valid, unique and within the item limit");
        }
    }
    Ok(())
}
fn validate_buttons(items: &[PageButton]) -> Result<()> {
    if items.len() > 32 {
        bail!("A buttons section supports at most 32 buttons");
    }
    for item in items {
        crate::navigation::validate_authored_link(
            &item.url,
            item.target.as_ref(),
            item.section_id.as_deref(),
        )?;
        validate_url(&item.image, true)?;
    }
    Ok(())
}

fn validate_collection(count: Option<u32>, layout: &str) -> Result<()> {
    if count.is_some_and(|n| n > 64) || !valid_identifier(layout) {
        bail!("Invalid collection count or layout");
    }
    Ok(())
}

fn validate_script_id(id: Option<&str>) -> Result<()> {
    if id.is_some_and(|id| !valid_identifier(id)) {
        bail!("Invalid script identifier");
    }
    Ok(())
}

pub fn validate_url(raw: &str, media: bool) -> Result<()> {
    if raw.len() > 4096 || raw.chars().any(|c| c.is_control() || c == '\\') {
        bail!("Invalid URL");
    }
    let url = raw.trim();
    if url.starts_with("//") {
        bail!("Protocol-relative URLs are not supported");
    }
    let scheme = url.split(['/', '?', '#']).next().unwrap_or_default();
    if let Some((scheme, _)) = scheme.split_once(':') {
        let scheme = scheme.to_ascii_lowercase();
        if !matches!(scheme.as_str(), "https" | "http")
            && (media || !matches!(scheme.as_str(), "mailto" | "tel"))
        {
            bail!("Unsupported URL scheme");
        }
    }
    Ok(())
}

/// Return only scanner-approved CSS bound to one page or section root.
pub fn scoped_css(css: &str, id: &str) -> Result<String> {
    if css.trim().is_empty() {
        return Ok(String::new());
    }
    let result = crate::sakka_css::scan(
        css,
        &crate::sakka_css::ScanContext {
            scope_selector: format!("#{id}"),
            addon_id: id.to_string(),
        },
    );
    if result.rejected {
        bail!(
            "Invalid CSS: {}",
            result
                .findings
                .iter()
                .map(|f| f.message.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        );
    }
    Ok(result.scoped_css.unwrap_or_default())
}

impl PageDraft {
    pub fn validate(&self, slug: &str) -> Result<()> {
        if self.title.trim().is_empty() || self.title.len() > 512 {
            bail!("Page title must contain 1–512 bytes");
        }
        self.document.validate(slug)
    }
}

#[cfg(test)]
mod tests;
