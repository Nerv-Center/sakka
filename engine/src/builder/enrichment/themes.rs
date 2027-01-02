//! File inputs consumed before templates load. Only the values used by the
//! captured build need to match after compilation. SQL overrides are protected
//! by the public revision.
use crate::builder::ThemeExclusion;
use anyhow::Result;
use sakka_content::content::graph::ContentGraph;
use sakka_content::render::manifest::ThemeManifest;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
};

type Structure = BTreeMap<String, String>;

#[derive(Default)]
struct Defaults {
    structure: Option<Structure>,
    card: Option<String>,
}

#[derive(Default)]
pub(super) struct ThemeInputs {
    directories: HashSet<String>,
    manifests: HashMap<String, Defaults>,
    links: HashSet<String>,
    selected: HashSet<String>,
    used: HashSet<String>,
    structure_overrides: HashMap<String, Structure>,
    cards: HashMap<String, Option<String>>,
    manifest_cards: HashSet<String>,
}

impl ThemeInputs {
    pub(super) fn read(themes: &Path) -> Result<Self> {
        Self::read_matching(themes, |_| true)
    }

    fn read_matching(themes: &Path, needed: impl Fn(&str) -> bool) -> Result<Self> {
        let mut files = Self::default();
        for entry in std::fs::read_dir(themes)? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let kind = entry.file_type()?;
            if kind.is_dir() {
                if needed(&name) {
                    files.load_manifest(&entry.path(), &name, true);
                }
                files.directories.insert(name);
            } else if kind.is_symlink() && entry.path().is_dir() {
                files.links.insert(name);
            }
        }
        Ok(files)
    }

    fn load_manifest(&mut self, path: &Path, name: &str, structure: bool) {
        if let Ok(Some(manifest)) = ThemeManifest::load(path) {
            self.manifests.insert(
                name.to_owned(),
                Defaults {
                    structure: structure.then(|| manifest.structure_defaults()),
                    card: manifest
                        .components
                        .get("cards")
                        .and_then(|c| c.get("image_style"))
                        .cloned(),
                },
            );
        }
    }

    // Match site_themes::theme_exists by exact directory entry name. Directory
    // links provide card defaults, but only ordinary folders supply structure.
    pub(super) fn select(&mut self, themes: &Path, selected: HashSet<String>) {
        for name in &selected {
            if self.links.contains(name) {
                self.load_manifest(&themes.join(name), name, false);
            }
        }
        self.selected = selected;
    }

    pub(super) fn include_structures(&mut self, names: Vec<&str>, pages: &[String]) {
        self.used.extend(names.into_iter().map(str::to_owned));
        self.used.extend(pages.iter().cloned());
    }

    /// Only retained spaces consume the captured card defaults. Availability
    /// still controls dangling assignment notices for every preloaded space.
    pub(super) fn retain_space_cards(&mut self, graph: &ContentGraph) {
        let space_themes: HashSet<_> = graph
            .spaces()
            .into_iter()
            .filter_map(|(_, space)| space.config.theme.as_deref())
            .collect();
        self.manifest_cards
            .retain(|name| space_themes.contains(name.as_str()));
    }

    pub(super) fn available(&self, name: &str) -> bool {
        self.directories.contains(name) || self.links.contains(name)
    }

    pub(super) async fn space(
        &mut self,
        pool: &sakka_db::Pool,
        scope: &str,
        assigned: String,
        default_theme: &str,
    ) -> Result<(Option<String>, Option<String>, Option<ThemeExclusion>)> {
        let (theme, notice) = if self.available(&assigned) {
            (assigned, None)
        } else {
            let reason = format!(
                "theme assignment for scope '{scope}' points to missing theme '{assigned}'; falling back to default theme '{default_theme}'"
            );
            tracing::warn!("{reason}");
            (
                default_theme.to_string(),
                Some(ThemeExclusion {
                    theme: assigned,
                    reason,
                }),
            )
        };
        let card = if let Some(style) = self.cards.get(&theme) {
            style.clone()
        } else {
            let stored = sakka_db::theme_configs::get(pool, &theme, "component", "cards")
                .await?
                .and_then(|cfg| {
                    cfg.get("image_style")
                        .and_then(|s| s.as_str())
                        .map(String::from)
                });
            let style = stored.or_else(|| {
                self.manifest_cards.insert(theme.clone());
                self.card(&theme).cloned()
            });
            self.cards.insert(theme.clone(), style.clone());
            style
        };
        Ok((Some(theme), card, notice))
    }

    fn card(&self, theme: &str) -> Option<&String> {
        self.manifests.get(theme)?.card.as_ref()
    }

    fn effective_structure(
        &self,
        theme: &str,
        overrides: &HashMap<String, Structure>,
    ) -> Option<Structure> {
        let mut values = self.manifests.get(theme)?.structure.clone()?;
        if let Some(delta) = overrides.get(theme) {
            values.extend(delta.clone());
        }
        (!values.is_empty()).then_some(values)
    }

    pub(super) async fn structures(
        &mut self,
        pool: &sakka_db::Pool,
    ) -> Result<HashMap<String, Structure>> {
        // A stored override is dormant until a valid manifest exists. Capture
        // it now so a new manifest can be checked without another SQL pass.
        let scopes: Vec<_> = self
            .directories
            .iter()
            .map(|theme| (theme.clone(), "default".to_owned()))
            .collect();
        self.structure_overrides =
            sakka_db::theme_configs::get_many_for_key(pool, "structure", &scopes)
                .await?
                .into_iter()
                .filter_map(|((theme, _), raw)| {
                    serde_json::from_value::<Structure>(raw)
                        .ok()
                        .map(|values| (theme, values))
                })
                .collect();
        let mut out = HashMap::new();
        for theme in &self.directories {
            if let Some(values) = self.effective_structure(theme, &self.structure_overrides) {
                out.insert(theme.clone(), values);
            }
        }
        Ok(out)
    }

    pub(super) fn unchanged(&self, themes: &Path) -> Result<bool> {
        let mut now = Self::read_matching(themes, |name| {
            self.used.contains(name) || self.manifest_cards.contains(name)
        })?;
        if self
            .selected
            .iter()
            .any(|name| now.available(name) != self.available(name))
        {
            return Ok(false);
        }
        for name in &self.manifest_cards {
            if now.links.contains(name) {
                now.load_manifest(&themes.join(name), name, false);
            }
        }
        if self
            .manifest_cards
            .iter()
            .any(|name| self.card(name) != now.card(name))
        {
            return Ok(false);
        }
        for name in &self.used {
            // A new directory had no overrides in the preload. Only a valid
            // manifest could make a dormant override take effect.
            let uncaptured_override = !self.directories.contains(name)
                && now
                    .manifests
                    .get(name)
                    .is_some_and(|defaults| defaults.structure.is_some());
            if uncaptured_override
                || self.effective_structure(name, &self.structure_overrides)
                    != now.effective_structure(name, &self.structure_overrides)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
pub(in crate::builder) async fn resolve_space_theme(
    pool: &sakka_db::Pool,
    themes_dir: &Path,
    scope: &str,
    default_theme: &str,
    cache: &mut HashMap<String, Option<String>>,
) -> Result<(Option<String>, Option<String>, Option<ThemeExclusion>)> {
    let dir = themes_dir.to_owned();
    let assigned = sakka_db::theme_assignments::get(pool, scope)
        .await?
        .unwrap_or_else(|| default_theme.to_string());
    let selected = HashSet::from([assigned.clone(), default_theme.to_owned()]);
    let mut themes = tokio::task::spawn_blocking(move || {
        let mut themes = ThemeInputs::read(&dir)?;
        themes.select(&dir, selected);
        Ok::<_, anyhow::Error>(themes)
    })
    .await??;
    themes.cards = std::mem::take(cache);
    let resolved = themes.space(pool, scope, assigned, default_theme).await;
    *cache = themes.cards;
    resolved
}
#[cfg(test)]
pub(in crate::builder) async fn resolve_structure_by_theme(
    project: &Path,
    pool: &sakka_db::Pool,
) -> Result<HashMap<String, Structure>> {
    let dir = project.join("themes");
    tokio::task::spawn_blocking(move || ThemeInputs::read(&dir))
        .await??
        .structures(pool)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn build_lock_listing_rejects_paths_during_both_theme_checks() {
        let project = tempfile::tempdir().unwrap();
        let themes = project.path().join("themes");
        fs::create_dir(&themes).unwrap();
        let outside = project.path().join("outside");
        fs::create_dir(&outside).unwrap();
        let mut captured = ThemeInputs::read(&themes).unwrap();
        captured.select(
            &themes,
            HashSet::from(["../outside".into(), "Editorial".into()]),
        );
        assert!(!captured.available("../outside"));
        assert!(captured.unchanged(&themes).unwrap());
        fs::remove_dir(&outside).unwrap();
        assert!(captured.unchanged(&themes).unwrap());
        fs::create_dir(themes.join("Editorial")).unwrap();
        assert!(!captured.unchanged(&themes).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn build_lock_listing_keeps_directory_links_out_of_structure_keys() {
        let project = tempfile::tempdir().unwrap();
        let themes = project.path().join("themes");
        let target = project.path().join("linked");
        fs::create_dir(&themes).unwrap();
        fs::create_dir(&target).unwrap();
        std::os::unix::fs::symlink(&target, themes.join("Editorial")).unwrap();
        let manifest = target.join("theme.toml");
        fs::write(&manifest, "[components.cards]\nimage_style = 'gallery'\n").unwrap();
        let mut captured = ThemeInputs::read(&themes).unwrap();
        captured.select(&themes, HashSet::from(["Editorial".into()]));
        captured.manifest_cards.insert("Editorial".into());
        assert!(captured.available("Editorial"));
        assert!(!captured.directories.contains("Editorial"));
        assert_eq!(
            captured.card("Editorial").map(String::as_str),
            Some("gallery")
        );
        assert!(captured.unchanged(&themes).unwrap());
        fs::write(&manifest, "[components.cards]\nimage_style = 'banner'\n").unwrap();
        assert!(!captured.unchanged(&themes).unwrap());
    }

    #[tokio::test]
    async fn build_lock_unrelated_themes_and_overridden_values_do_not_force_retries() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let active = dir.join("active");
        let other = dir.join("other");
        fs::create_dir(&active).unwrap();
        fs::create_dir(&other).unwrap();
        let write = |folder: &Path, style: &str| {
            fs::write(
                folder.join("theme.toml"),
                format!("name='Test'\n[components.cards]\nimage_style='{style}'\n"),
            )
            .unwrap();
        };
        write(&active, "dominant");
        write(&other, "dominant");
        let mut themes = ThemeInputs::read(dir).unwrap();
        themes.select(dir, HashSet::from(["active".into(), "missing".into()]));
        themes.include_structures(vec!["active"], &[]);
        let pool = sakka_db::test_support::pool().await;
        assert_eq!(
            themes
                .space(&pool, "space.news", "missing".into(), "active")
                .await
                .unwrap()
                .1
                .as_deref(),
            Some("dominant")
        );
        write(&other, "banner");
        assert!(themes.unchanged(dir).unwrap());
        write(&active, "banner");
        assert!(!themes.unchanged(dir).unwrap());
        sakka_db::theme_configs::set(
            &pool,
            "active",
            "component",
            "cards",
            &serde_json::json!({"image_style":"banner"}),
        )
        .await
        .unwrap();
        let mut themes = ThemeInputs::read(dir).unwrap();
        themes.select(dir, HashSet::from(["active".into(), "missing".into()]));
        themes.include_structures(vec!["active"], &[]);
        assert_eq!(
            themes
                .space(&pool, "space.news", "missing".into(), "active")
                .await
                .unwrap()
                .1
                .as_deref(),
            Some("banner")
        );
        write(&active, "dominant");
        assert!(themes.unchanged(dir).unwrap());
        fs::create_dir(dir.join("missing")).unwrap();
        assert!(!themes.unchanged(dir).unwrap());
    }

    async fn adding_empty_manifest(with_override: bool) {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let folder = dir.join("editorial");
        fs::create_dir(&folder).unwrap();
        let pool = sakka_db::test_support::pool().await;
        if with_override {
            sakka_db::theme_configs::set(
                &pool,
                "editorial",
                "default",
                "structure",
                &serde_json::json!({"density":"compact"}),
            )
            .await
            .unwrap();
        }
        let mut themes = ThemeInputs::read(dir).unwrap();
        themes.select(dir, HashSet::from(["editorial".into()]));
        themes.include_structures(vec!["editorial"], &[]);
        let before = themes.structures(&pool).await.unwrap();
        assert!(before.is_empty());
        fs::write(folder.join("theme.toml"), "name='Editorial'").unwrap();
        let after = ThemeInputs::read(dir)
            .unwrap()
            .structures(&pool)
            .await
            .unwrap();
        assert_eq!(after.contains_key("editorial"), with_override);
        assert_eq!(themes.unchanged(dir).unwrap(), before == after);
    }

    #[tokio::test]
    async fn build_lock_empty_manifest_preserves_structure() {
        adding_empty_manifest(false).await;
    }

    #[tokio::test]
    async fn build_lock_empty_manifest_activates_dormant_override() {
        adding_empty_manifest(true).await;
    }

    #[test]
    fn build_lock_standalone_directory_without_manifest_keeps_structure() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let folder = dir.join("editorial");
        let capture = || {
            let mut themes = ThemeInputs::read(dir).unwrap();
            themes.include_structures(vec![], &["editorial".into()]);
            themes
        };
        let missing = capture();
        fs::create_dir(&folder).unwrap();
        assert!(missing.unchanged(dir).unwrap());
        fs::write(folder.join("theme.toml"), "invalid = [").unwrap();
        assert!(missing.unchanged(dir).unwrap());
        let malformed = capture();
        fs::rename(&folder, dir.join("unused")).unwrap();
        assert!(malformed.unchanged(dir).unwrap());

        // A newly valid manifest can activate an override outside the capture.
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("theme.toml"), "name='Editorial'").unwrap();
        assert!(!missing.unchanged(dir).unwrap());
    }
}
