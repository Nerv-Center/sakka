//! Versioned section-page authoring contract. Validation bounds authored data
//! and scopes CSS; named JavaScript remains trusted administrator code.

use anyhow::{Result, bail};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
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
    1
}
fn count() -> u32 {
    6
}
fn cards() -> String {
    "cards".into()
}

impl Default for PageDocument {
    fn default() -> Self {
        Self {
            version: 1,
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
    Hero {
        #[serde(default)]
        title: String,
        #[serde(default)]
        subtitle: String,
        #[serde(default)]
        cta_text: String,
        #[serde(default)]
        cta_url: String,
        #[serde(default)]
        hero_image: String,
        #[serde(default)]
        hero_style: HeroStyle,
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
        #[serde(default = "count")]
        count: u32,
        #[serde(default)]
        space: Option<String>,
        #[serde(default)]
        slugs: Vec<String>,
        #[serde(default = "cards")]
        layout: String,
    },
    Spaces {
        #[serde(default)]
        title: String,
        #[serde(default = "count")]
        count: u32,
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
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PageButton {
    pub label: String,
    pub url: String,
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
        if self.version != 1 {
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
        let css_size: usize =
            self.css.len() + self.sections.iter().map(|s| s.css.len()).sum::<usize>();
        if css_size > 64 * 1024 {
            bail!("Page CSS exceeds 64 KiB");
        }
        scoped_css(&self.css, &format!("page-{slug}"))?;
        validate_script_id(self.script.as_deref())?;
        let mut ids = HashSet::new();
        for section in &self.sections {
            if !valid_identifier(&section.id) || !ids.insert(&section.id) {
                bail!("Section IDs must be valid and unique");
            }
            if section.name.len() > 256 {
                bail!("Section name exceeds 256 bytes");
            }
            scoped_css(&section.css, &format!("section-{}", section.id))?;
            validate_script_id(section.script.as_deref())?;
            match &section.props {
                PageSectionProps::Hero {
                    cta_url,
                    hero_image,
                    ..
                } => {
                    validate_url(cta_url, false)?;
                    validate_url(hero_image, true)?;
                }
                PageSectionProps::Gallery { images, .. } => {
                    if images.len() > 32 {
                        bail!("A gallery supports at most 32 images");
                    }
                    for image in images {
                        validate_url(&image.src, true)?;
                    }
                }
                PageSectionProps::Buttons { items, .. } => {
                    if items.len() > 32 {
                        bail!("A buttons section supports at most 32 buttons");
                    }
                    for item in items {
                        validate_url(&item.url, false)?;
                    }
                }
                PageSectionProps::Posts {
                    count,
                    slugs,
                    space,
                    layout,
                    ..
                } => {
                    validate_collection(*count, layout)?;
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
                PageSectionProps::Text { .. } => {}
            }
        }
        Ok(())
    }
}

fn validate_collection(count: u32, layout: &str) -> Result<()> {
    if count > 64 || !valid_identifier(layout) {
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
