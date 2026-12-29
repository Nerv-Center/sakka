//! Loads the site settings and optional analytics snippet from one public TOML read.

use anyhow::{Context, Result};
use sakka_content::config::SiteConfig;
use std::path::Path;

pub(super) struct BuildConfig {
    pub(super) site: SiteConfig,
    #[cfg(feature = "analytics")]
    pub(super) analytics_snippet: Option<String>,
}

impl BuildConfig {
    pub(super) fn load(project: &Path) -> Result<Self> {
        let path = project.join("sakka.toml");
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("Failed to read {}", path.display()))?;
        let site = SiteConfig::from_project_toml(project, &text)?;
        Ok(Self {
            site,
            #[cfg(feature = "analytics")]
            analytics_snippet: analytics_snippet(&text),
        })
    }
}

#[cfg(feature = "analytics")]
fn analytics_snippet(text: &str) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Partial {
        analytics: Option<sakka_analytics::AnalyticsConfig>,
    }

    let snippet = toml::from_str::<Partial>(text).ok()?.analytics?.snippet();
    (!snippet.is_empty()).then_some(snippet)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_lock_one_config_applies_the_secret_overlay_and_normalizes_the_url() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(
            tmp.path().join("sakka.toml"),
            "title = 'Test'\nbase_url = 'https://old.test/'\n[git]\ntoken = 'legacy-fixture'\n",
        )
        .unwrap();
        std::fs::write(
            tmp.path().join(".secrets.toml"),
            "[git]\ntoken = 'overlay-fixture'\n",
        )
        .unwrap();

        let config = BuildConfig::load(tmp.path()).unwrap();
        assert_eq!(config.site.base_url, "https://old.test");
        assert_eq!(config.site.git.token.as_deref(), Some("overlay-fixture"));
    }
}
