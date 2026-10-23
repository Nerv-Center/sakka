//! The themes the public site renders with, resolved the way the build
//! resolves them: `sakka.toml` with the database settings `site.default_theme`
//! and `site.homepage_theme` laid over it. The site default and the homepage
//! theme live only there; `theme_assignments` holds the other scopes (each
//! space, the login and invitation pages), which fall back to the site
//! default.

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

/// The site's default theme (see [`resolve`]).
pub(crate) async fn default_theme(
    pool: &sakka_db::Pool,
    project_dir: &Path,
) -> anyhow::Result<String> {
    Ok(resolve(pool, project_dir).await?.default)
}

/// The theme a customization scope renders with: `default` and `homepage`
/// from [`resolve`], every other scope from its `theme_assignments` row, else
/// the site default.
pub(crate) async fn scope_theme(
    pool: &sakka_db::Pool,
    project_dir: &Path,
    scope: &str,
) -> anyhow::Result<String> {
    let site = resolve(pool, project_dir).await?;
    Ok(match scope {
        "default" => site.default,
        "homepage" => site.homepage,
        other => sakka_db::theme_assignments::get(pool, other)
            .await?
            .unwrap_or(site.default),
    })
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
