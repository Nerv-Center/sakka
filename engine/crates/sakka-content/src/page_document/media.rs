//! Bounded authored media data and explicit video-provider URL validation.
//! Remote player URLs are normalized here and are never arbitrary iframe HTML.
use super::PageSection;
use anyhow::{Result, bail};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub(super) fn enabled() -> bool {
    true
}
pub(super) fn slide_interval() -> u32 {
    5000
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Reveal {
    #[default]
    None,
    FadeUp,
    FadeDown,
    FadeLeft,
    FadeRight,
    FadeIn,
    ZoomIn,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LayerPlacement {
    Background,
    #[default]
    Foreground,
    Left,
    Right,
    Logo,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct HeroLayer {
    pub id: String,
    pub src: String,
    #[serde(default)]
    pub mobile_src: String,
    #[serde(default)]
    pub alt: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alt_decorative: bool,
    #[serde(default)]
    pub placement: LayerPlacement,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CarouselSlide {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub heading_image: String,
    #[serde(default)]
    pub details: Vec<SlideDetail>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub image: String,
    #[serde(default)]
    pub mobile_image: String,
    #[serde(default)]
    pub alt: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alt_decorative: bool,
    #[serde(default)]
    pub thumbnail: String,
    #[serde(default)]
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<crate::navigation::Destination>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_id: Option<String>,
    #[serde(default)]
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SlideDetail {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PageTab {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub sections: Vec<PageSection>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VideoPresentation {
    #[default]
    Inline,
    Overlay,
}

/// Validated player source. Remote players always use the privacy-enhanced host.
#[derive(Serialize)]
pub struct VideoSource {
    pub url: String,
    pub remote: bool,
}

/// Local library media only; excludes URL decoding ambiguities and endpoint paths.
pub fn validate_local_media(raw: &str, extensions: &[&str]) -> Result<()> {
    if raw.is_empty() {
        return Ok(());
    }
    super::validate_url(raw, true)?;
    let path = raw.strip_prefix("/media/").unwrap_or(raw);
    if path.starts_with('/')
        || path.contains([':', '%', '?', '#'])
        || path.trim() != path
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || !path.rsplit_once('.').is_some_and(|(_, ext)| {
            extensions
                .iter()
                .any(|allowed| ext.eq_ignore_ascii_case(allowed))
        })
    {
        bail!("Choose a supported file from the media library");
    }
    Ok(())
}

pub fn video_source(raw: &str) -> Result<VideoSource> {
    super::validate_url(raw, true)?;
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(VideoSource {
            url: String::new(),
            remote: false,
        });
    }
    if let Ok(url) = url::Url::parse(raw) {
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
        {
            bail!("Video provider URLs must use HTTPS without credentials or ports");
        }
        let id = match url.host_str().unwrap_or_default() {
            "youtu.be" => url.path().strip_prefix('/').map(str::to_owned),
            "youtube.com" | "www.youtube.com" | "www.youtube-nocookie.com" => {
                if url.path() == "/watch" {
                    url.query_pairs()
                        .find(|(key, _)| key == "v")
                        .map(|(_, value)| value.into_owned())
                } else {
                    url.path().strip_prefix("/embed/").map(str::to_owned)
                }
            }
            _ => None,
        };
        let Some(id) = id.filter(|id| {
            id.len() == 11
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        }) else {
            bail!("Use a local video or a valid YouTube video URL");
        };
        return Ok(VideoSource {
            url: format!("https://www.youtube-nocookie.com/embed/{id}"),
            remote: true,
        });
    }
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if path.starts_with('/') && !path.starts_with("/media/") {
        bail!("Local videos must be in the media library");
    }
    if path.split('/').any(|segment| segment == "..")
        || ![".mp4", ".webm", ".ogv"]
            .iter()
            .any(|ext| path.to_ascii_lowercase().ends_with(ext))
    {
        bail!("Choose an MP4, WebM or OGV video");
    }
    Ok(VideoSource {
        url: raw.to_owned(),
        remote: false,
    })
}
