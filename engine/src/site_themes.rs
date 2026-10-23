//! The themes the public site renders its ordinary pages and its homepage
//! with, resolved the way the build resolves them: `sakka.toml` with the
//! database settings `site.default_theme` and `site.homepage_theme` laid over
//! it. The homepage theme lives only there; a `homepage` row in
//! `theme_assignments` is never read.

use std::path::Path;

use sakka_content::config::SiteConfig;

/// The site's default theme and the theme its homepage renders with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SiteThemes {
    pub default: String,
    pub homepage: String,
}

/// Resolve the site and homepage themes. A project without `sakka.toml` (a
/// test fixture) resolves from the database settings alone.
pub(crate) async fn resolve(
    pool: &sakka_db::Pool,
    project_dir: &Path,
) -> anyhow::Result<SiteThemes> {
    let overrides = sakka_db::settings::get_site_overrides(pool).await?;
    let mut config = match SiteConfig::load(project_dir) {
        Ok(config) => config,
        Err(_) => {
            let default = match overrides.default_theme.as_deref() {
                Some("default") | Some("") | None => {
                    sakka_db::theme_assignments::BUILTIN_THEME.to_string()
                }
                Some(theme) => theme.to_string(),
            };
            let homepage = overrides
                .homepage_theme
                .clone()
                .unwrap_or_else(|| default.clone());
            return Ok(SiteThemes { default, homepage });
        }
    };
    config.apply_overrides(&overrides);
    Ok(SiteThemes {
        default: config.theme().to_string(),
        homepage: config.home_theme().to_string(),
    })
}

/// The theme a customization scope renders with: the homepage from
/// [`resolve`], every other scope from its `theme_assignments` row (falling back
/// to the `default` row).
pub(crate) async fn scope_theme(
    pool: &sakka_db::Pool,
    project_dir: &Path,
    scope: &str,
) -> anyhow::Result<String> {
    if scope == "homepage" {
        return Ok(resolve(pool, project_dir).await?.homepage);
    }
    sakka_db::theme_assignments::resolve(pool, scope).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use sakka_db::settings::{HOMEPAGE_THEME, SITE_DEFAULT_THEME};

    #[tokio::test]
    async fn the_homepage_follows_the_settings_not_an_assignment() {
        let tmp = tempfile::TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        sakka_db::theme_assignments::set(&pool, "homepage", "ignored")
            .await
            .unwrap();

        let unset = resolve(&pool, tmp.path()).await.unwrap();
        assert_eq!(unset.homepage, unset.default);

        sakka_db::settings::set(&pool, SITE_DEFAULT_THEME, "terminal")
            .await
            .unwrap();
        let by_default = resolve(&pool, tmp.path()).await.unwrap();
        assert_eq!(
            by_default,
            SiteThemes {
                default: "terminal".into(),
                homepage: "terminal".into()
            }
        );

        sakka_db::settings::set(&pool, HOMEPAGE_THEME, "harbour")
            .await
            .unwrap();
        assert_eq!(
            resolve(&pool, tmp.path()).await.unwrap().homepage,
            "harbour"
        );
        assert_eq!(
            scope_theme(&pool, tmp.path(), "homepage").await.unwrap(),
            "harbour"
        );
    }

    #[tokio::test]
    async fn sakka_toml_is_the_base_the_settings_override() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(
            tmp.path().join("sakka.toml"),
            "title = \"T\"\nbase_url = \"https://example.com\"\ndefault_theme = \"editorial\"\n",
        )
        .unwrap();
        let pool = sakka_db::test_support::pool().await;

        let from_toml = resolve(&pool, tmp.path()).await.unwrap();
        assert_eq!(from_toml.default, "editorial");
        assert_eq!(from_toml.homepage, "editorial");

        sakka_db::settings::set(&pool, SITE_DEFAULT_THEME, "terminal")
            .await
            .unwrap();
        assert_eq!(
            resolve(&pool, tmp.path()).await.unwrap().default,
            "terminal"
        );
    }
}
