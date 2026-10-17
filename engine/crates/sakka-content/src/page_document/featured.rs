//! Catalog-driven post features and section bands retained from space layouts.
//! These fields are data choices, never raw template paths or inline scripts.

use super::*;

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SectionBand {
    #[serde(default)]
    pub full_bleed: bool,
    #[serde(default)]
    pub background_color: String,
    #[serde(default)]
    pub background_image: String,
    #[serde(default)]
    pub sticky: bool,
    #[serde(default)]
    pub sticky_height: String,
}

impl SectionBand {
    pub(super) fn validate(&self) -> Result<()> {
        let color = &self.background_color;
        if !color.is_empty()
            && !(color.chars().all(|c| c.is_ascii_alphabetic())
                || (color.starts_with('#')
                    && [4, 5, 7, 9].contains(&color.len())
                    && color[1..].chars().all(|c| c.is_ascii_hexdigit())))
        {
            bail!("Invalid section background color");
        }
        validate_local_media(
            &self.background_image,
            &["png", "jpg", "jpeg", "webp", "avif", "gif", "svg"],
        )?;
        if !self.sticky_height.is_empty() {
            let n = ["px", "vh", "vw", "%", "rem"]
                .iter()
                .find_map(|unit| self.sticky_height.strip_suffix(unit));
            if !n.is_some_and(|n| {
                !n.is_empty()
                    && n.chars().all(|c| c.is_ascii_digit() || c == '.')
                    && n.parse::<f64>().is_ok_and(|n| n > 0.0 && n <= 10000.0)
            }) {
                bail!("Invalid section scroll distance");
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FeaturedPosts {
    #[serde(default = "recent")]
    pub source: String,
    #[serde(default = "limit")]
    pub limit: u32,
    #[serde(default)]
    pub slugs: Vec<String>,
    #[serde(default)]
    pub hero_style: String,
    #[serde(default)]
    pub decorator: String,
    #[serde(default)]
    pub top_bar: bool,
    #[serde(default = "transparent")]
    pub sidebar_bg: String,
    #[serde(default)]
    pub hero_image: String,
    #[serde(default = "large")]
    pub mascot_size: String,
    #[serde(default = "behind")]
    pub mascot_layer: String,
    #[serde(default = "bottom_right")]
    pub mascot_anchor: String,
    #[serde(default)]
    pub mascot_flip: bool,
}
fn recent() -> String {
    "recent".into()
}
fn limit() -> u32 {
    5
}
fn transparent() -> String {
    "transparent".into()
}
fn large() -> String {
    "lg".into()
}
fn behind() -> String {
    "behind".into()
}
fn bottom_right() -> String {
    "bottom-right".into()
}

impl FeaturedPosts {
    pub(super) fn validate(&self) -> Result<()> {
        if !(1..=100).contains(&self.limit) {
            bail!("Featured posts count must be 1–100");
        }
        for (value, choices) in [
            (self.source.as_str(), &["recent", "picked", "spaces"][..]),
            (self.sidebar_bg.as_str(), &["transparent", "solid"][..]),
            (self.mascot_size.as_str(), &["sm", "md", "lg", "xl"][..]),
            (self.mascot_layer.as_str(), &["behind", "front"][..]),
            (
                self.mascot_anchor.as_str(),
                &["bottom-right", "bottom-left", "right", "bottom-center"][..],
            ),
        ] {
            if !choices.contains(&value) {
                bail!("Invalid featured posts option: {value}");
            }
        }
        for id in [&self.hero_style, &self.decorator] {
            if !id.is_empty() && !valid_identifier(id) {
                bail!("Invalid featured posts style");
            }
        }
        if self.slugs.len() > 64
            || self.slugs.iter().any(|s| {
                s.len() > 512
                    || s.split('/').count() != 3
                    || s.split('/').any(|part| !valid_identifier(part))
            })
        {
            bail!("Invalid featured post paths");
        }
        validate_url(&self.hero_image, true)
    }
}
