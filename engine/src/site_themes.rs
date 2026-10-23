//! The themes the public site renders with, resolved the way the build
//! resolves them: `sakka.toml` with the database settings `site.default_theme`
//! and `site.homepage_theme` laid over it. The site default and the homepage
//! theme live only there; `theme_assignments` holds the other scopes (each
//! space, the login and invitation pages), which fall back to the site
//! default.

use std::path::Path;

use sakka_content::config::{
    SiteConfig, SiteOverrides, effective_default_theme, effective_home_theme,
};

/// The site's default theme and the theme its homepage renders with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SiteThemes {
    pub default: String,
    pub homepage: String,
}

impl SiteThemes {
    /// From a loaded `sakka.toml` and the settings laid over it, the way the
    /// build renders. Callers that already hold both use this.
    pub(crate) fn from(config: &SiteConfig, overrides: &SiteOverrides) -> Self {
        Self::from_values(
            overrides
                .default_theme
                .as_deref()
                .or(config.default_theme.as_deref()),
            overrides
                .homepage_theme
                .as_deref()
                .or(config.homepage_theme.as_deref()),
        )
    }

    fn from_values(default_theme: Option<&str>, homepage_theme: Option<&str>) -> Self {
        let default = effective_default_theme(default_theme);
        SiteThemes {
            default: default.to_string(),
            homepage: effective_home_theme(homepage_theme, default).to_string(),
        }
    }
}

/// The theme keys of `sakka.toml`; the rest of the file is not needed here.
#[derive(serde::Deserialize, Default)]
struct TomlThemes {
    default_theme: Option<String>,
    homepage_theme: Option<String>,
}

/// Resolve the site and homepage themes: one settings query and an async read
/// of `sakka.toml`. Only a missing `sakka.toml` falls back to the built-in
/// theme; a file that can't be read or parsed is an error.
pub(crate) async fn resolve(
    pool: &sakka_db::Pool,
    project_dir: &Path,
) -> anyhow::Result<SiteThemes> {
    let (default_setting, homepage_setting) = sakka_db::settings::get_theme_settings(pool).await?;
    let toml = match tokio::fs::read_to_string(project_dir.join("sakka.toml")).await {
        Ok(text) => toml::from_str::<TomlThemes>(&text)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => TomlThemes::default(),
        Err(error) => return Err(error.into()),
    };
    Ok(SiteThemes::from_values(
        default_setting.as_deref().or(toml.default_theme.as_deref()),
        homepage_setting
            .as_deref()
            .or(toml.homepage_theme.as_deref()),
    ))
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

    /// A project with `sakka.toml` (holding `toml`) and a folder per theme.
    fn project(toml: &str, themes: &[&str]) -> tempfile::TempDir {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(
            tmp.path().join("sakka.toml"),
            format!(
                "title = \"T\"
base_url = \"https://example.com\"
{toml}"
            ),
        )
        .unwrap();
        for theme in themes {
            std::fs::create_dir_all(tmp.path().join("themes").join(theme)).unwrap();
        }
        tmp
    }

    const THEMES: &[&str] = &["vanilla-base", "editorial", "terminal", "harbour"];

    #[tokio::test]
    async fn the_homepage_follows_the_settings_not_an_assignment() {
        let tmp = project("", THEMES);
        let pool = sakka_db::test_support::pool().await;
        sakka_db::theme_assignments::set(&pool, "homepage", "editorial")
            .await
            .unwrap();

        let unset = resolve(&pool, tmp.path()).await.unwrap();
        assert_eq!(unset.homepage, unset.default);

        sakka_db::settings::set(&pool, SITE_DEFAULT_THEME, "terminal")
            .await
            .unwrap();
        assert_eq!(
            resolve(&pool, tmp.path()).await.unwrap(),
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
        let tmp = project(
            "default_theme = \"editorial\"
homepage_theme = \"editorial\"
",
            THEMES,
        );
        let pool = sakka_db::test_support::pool().await;

        let from_toml = resolve(&pool, tmp.path()).await.unwrap();
        assert_eq!(from_toml.default, "editorial");
        assert_eq!(from_toml.homepage, "editorial");

        sakka_db::settings::set(&pool, SITE_DEFAULT_THEME, "terminal")
            .await
            .unwrap();
        sakka_db::settings::set(&pool, HOMEPAGE_THEME, "harbour")
            .await
            .unwrap();
        assert_eq!(
            resolve(&pool, tmp.path()).await.unwrap(),
            SiteThemes {
                default: "terminal".into(),
                homepage: "harbour".into()
            }
        );
    }

    /// An empty homepage theme in sakka.toml means "unset", as an empty
    /// setting does.
    #[tokio::test]
    async fn an_empty_toml_homepage_theme_is_unset() {
        let tmp = project(
            "default_theme = \"editorial\"
homepage_theme = \"\"
",
            THEMES,
        );
        let pool = sakka_db::test_support::pool().await;

        assert_eq!(
            resolve(&pool, tmp.path()).await.unwrap().homepage,
            "editorial"
        );
    }

    /// Only a missing sakka.toml falls back to the built-in theme; a file that
    /// can't be read or parsed is an error.
    #[tokio::test]
    async fn only_a_missing_sakka_toml_falls_back() {
        let pool = sakka_db::test_support::pool().await;

        let missing = tempfile::TempDir::new().unwrap();
        assert_eq!(
            resolve(&pool, missing.path()).await.unwrap().default,
            "vanilla-base"
        );

        let broken = tempfile::TempDir::new().unwrap();
        std::fs::write(broken.path().join("sakka.toml"), "default_theme = [").unwrap();
        assert!(resolve(&pool, broken.path()).await.is_err());
    }
}
