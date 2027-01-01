//! The themes the public site renders with, resolved the way the build
//! resolves them: `sakka.toml` with the database settings `site.default_theme`
//! and `site.homepage_theme` laid over it. The site default and the homepage
//! theme live only there; `theme_assignments` holds the other scopes (each
//! space, the login and invitation pages), which fall back to the site
//! default.

use std::path::Path;

use sakka_content::config::{
    SiteConfig, SiteOverrides, effective_default_theme, effective_home_theme, stored_default_theme,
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
            stored_default_theme(overrides.default_theme.as_deref())
                .or(config.default_theme.as_deref()),
            overrides
                .homepage_theme
                .as_deref()
                .or(config.homepage_theme.as_deref()),
        )
    }

    /// The same themes with a homepage theme whose folder is missing replaced
    /// by the default, as the render does (`clear_unavailable_themes`), so
    /// everything that follows the homepage theme matches what is rendered.
    pub(crate) async fn with_rendered_homepage(mut self, themes_dir: &Path) -> Self {
        if !theme_exists(themes_dir, &self.homepage).await {
            self.homepage = self.default.clone();
        }
        self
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
        stored_default_theme(default_setting.as_deref()).or(toml.default_theme.as_deref()),
        homepage_setting
            .as_deref()
            .or(toml.homepage_theme.as_deref()),
    )
    .with_rendered_homepage(&project_dir.join("themes"))
    .await)
}

/// Whether `themes_dir` holds a folder spelled exactly `theme`. The name is
/// looked up in the folder's listing, so a path to somewhere else is not a
/// theme, and neither is another spelling that a filesystem which ignores
/// letter case would open.
pub(crate) async fn theme_exists(themes_dir: &Path, theme: &str) -> bool {
    let Ok(mut entries) = tokio::fs::read_dir(themes_dir).await else {
        return false;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        if entry.file_name().to_str() == Some(theme) {
            return tokio::fs::metadata(entry.path())
                .await
                .is_ok_and(|meta| meta.is_dir());
        }
    }
    false
}

/// The site's default theme (see [`resolve`]).
pub(crate) async fn default_theme(
    pool: &sakka_db::Pool,
    project_dir: &Path,
) -> anyhow::Result<String> {
    Ok(resolve(pool, project_dir).await?.default)
}

/// The theme a customization scope renders with: `default` and `homepage`
/// from [`resolve`], every other scope from its `theme_assignments` row when
/// that theme's folder exists (as the build checks for spaces), else the site
/// default.
pub(crate) async fn scope_theme(
    pool: &sakka_db::Pool,
    project_dir: &Path,
    scope: &str,
) -> anyhow::Result<String> {
    let site = resolve(pool, project_dir).await?;
    Ok(match scope {
        "default" => site.default,
        "homepage" => site.homepage,
        other => match sakka_db::theme_assignments::get(pool, other).await? {
            Some(theme) if theme_exists(&project_dir.join("themes"), &theme).await => theme,
            _ => site.default,
        },
    })
}

/// Resolve the theme of a reader-visible scope. A private or missing space
/// has no public CSS, even when its authoring settings contain overrides.
pub(crate) async fn public_scope_theme(
    pool: &sakka_db::Pool,
    project_dir: &Path,
    scope: &str,
) -> anyhow::Result<Option<String>> {
    match scope {
        "default" | "homepage" => Ok(Some(scope_theme(pool, project_dir, scope).await?)),
        _ => {
            let Some(slug) = scope.strip_prefix("space.").filter(|slug| !slug.is_empty()) else {
                return Ok(None);
            };
            let Some(space) = sakka_db::spaces::get(pool, slug).await? else {
                return Ok(None);
            };
            if !space.visibility.is_readable_without_role() {
                return Ok(None);
            }
            Ok(Some(scope_theme(pool, project_dir, scope).await?))
        }
    }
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

    /// The sign-in page reads files of the default theme for everyone, so a
    /// value stored before writes checked it must not name a folder elsewhere.
    /// The theme of `sakka.toml` applies instead, here and in the site build.
    #[tokio::test]
    async fn a_stored_default_theme_that_is_a_path_is_not_used() {
        let tmp = project("default_theme = \"terminal\"\n", THEMES);
        std::fs::create_dir_all(tmp.path().join("content")).unwrap();
        let pool = sakka_db::test_support::pool().await;
        let outside = tmp.path().join("content").to_string_lossy().into_owned();
        for path in ["..", "../content", "terminal/../../content", &outside] {
            sakka_db::settings::set(&pool, SITE_DEFAULT_THEME, path)
                .await
                .unwrap();
            assert_eq!(
                default_theme(&pool, tmp.path()).await.unwrap(),
                "terminal",
                "{path}"
            );
            let mut config = SiteConfig::load(tmp.path()).unwrap();
            let overrides = sakka_db::settings::get_site_overrides(&pool).await.unwrap();
            assert_eq!(
                SiteThemes::from(&config, &overrides).default,
                "terminal",
                "{path}"
            );
            config.apply_overrides(&overrides);
            assert_eq!(config.theme(), "terminal", "{path}");
        }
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

    /// The render falls back to the default when the homepage theme's folder
    /// is missing; the resolution says so too, so everything that follows the
    /// homepage theme matches what is rendered.
    #[tokio::test]
    async fn a_missing_homepage_theme_resolves_to_the_default() {
        let tmp = project(
            "default_theme = \"editorial\"
",
            THEMES,
        );
        let pool = sakka_db::test_support::pool().await;
        sakka_db::settings::set(&pool, HOMEPAGE_THEME, "deleted")
            .await
            .unwrap();

        assert_eq!(
            resolve(&pool, tmp.path()).await.unwrap().homepage,
            "editorial"
        );
        assert_eq!(
            scope_theme(&pool, tmp.path(), "homepage").await.unwrap(),
            "editorial"
        );
    }

    /// An assignment naming a theme without a folder falls back to the site
    /// default, as the build does for spaces.
    #[tokio::test]
    async fn a_dangling_assignment_resolves_to_the_default() {
        let tmp = project(
            "default_theme = \"editorial\"
",
            THEMES,
        );
        let pool = sakka_db::test_support::pool().await;
        for scope in ["login", "invitation", "space.blog"] {
            sakka_db::theme_assignments::set(&pool, scope, "deleted")
                .await
                .unwrap();
            assert_eq!(
                scope_theme(&pool, tmp.path(), scope).await.unwrap(),
                "editorial",
                "{scope}"
            );
            sakka_db::theme_assignments::set(&pool, scope, "terminal")
                .await
                .unwrap();
            assert_eq!(
                scope_theme(&pool, tmp.path(), scope).await.unwrap(),
                "terminal",
                "{scope}"
            );
        }
    }
}
