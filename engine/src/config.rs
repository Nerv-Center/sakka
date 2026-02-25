use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct SiteConfig {
    pub title: String,
    pub base_url: String,
    pub description: Option<String>,
    pub default_theme: Option<String>,
    pub api_token_hash: Option<String>,
    pub posts_per_page: Option<usize>,
    #[serde(default)]
    pub headers: HeadersConfig,
    #[serde(default)]
    pub git: GitConfig,
    #[serde(default)]
    pub media: MediaConfig,
}

#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct GitConfig {
    #[serde(default)]
    pub enabled: bool,
    pub remote_url: Option<String>,
    pub auth_method: Option<String>,
    pub username: Option<String>,
    pub token: Option<String>,
    pub ssh_key_path: Option<String>,
}

/// Configurable HTTP security headers. All fields are optional:
/// - absent → sensible default is applied
/// - `""` (empty string) → header is disabled
/// - any value → used as-is
#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct HeadersConfig {
    pub content_security_policy: Option<String>,
    pub x_frame_options: Option<String>,
    pub cross_origin_opener_policy: Option<String>,
    pub x_content_type_options: Option<String>,
    pub referrer_policy: Option<String>,
    pub permissions_policy: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct MediaConfig {
    #[serde(default = "default_media_backend")]
    pub backend: String,
    pub endpoint: Option<String>,
    pub bucket: Option<String>,
    pub region: Option<String>,
    pub access_key: Option<String>,
    pub secret_key: Option<String>,
    pub public_url: Option<String>,
    #[serde(default)]
    pub path_style: bool,
}

fn default_media_backend() -> String {
    "local".into()
}

impl Default for MediaConfig {
    fn default() -> Self {
        Self {
            backend: default_media_backend(),
            endpoint: None,
            bucket: None,
            region: None,
            access_key: None,
            secret_key: None,
            public_url: None,
            path_style: false,
        }
    }
}

/// API-safe projection of SiteConfig. Has no token field at all —
/// the compiler prevents accidental token leakage.
#[derive(Debug, Serialize, Clone)]
pub struct SiteConfigPublic {
    pub title: String,
    pub base_url: String,
    pub description: Option<String>,
    pub default_theme: Option<String>,
    pub posts_per_page: Option<usize>,
}

impl From<&SiteConfig> for SiteConfigPublic {
    fn from(c: &SiteConfig) -> Self {
        SiteConfigPublic {
            title: c.title.clone(),
            base_url: c.base_url.clone(),
            description: c.description.clone(),
            default_theme: c.default_theme.clone(),
            posts_per_page: c.posts_per_page,
        }
    }
}

impl SiteConfig {
    pub fn load(project_dir: &Path) -> Result<Self> {
        let path = project_dir.join("sakka.toml");
        let content = std::fs::read_to_string(&path)
            .with_context(|| format!("Failed to read {}", path.display()))?;
        let config: SiteConfig = toml::from_str(&content)?;
        Ok(config)
    }

    pub fn theme(&self) -> &str {
        self.default_theme.as_deref().unwrap_or("default")
    }

    pub fn per_page(&self) -> usize {
        self.posts_per_page.unwrap_or(10)
    }
}
