use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct SiteConfig {
    pub title: String,
    pub base_url: String,
    pub description: Option<String>,
    pub default_theme: Option<String>,
    pub api_token: Option<String>,
    pub posts_per_page: Option<usize>,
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
