//! File inputs consumed before templates load. Only the values used by the
//! captured build need to match after compilation. SQL overrides are protected
//! by the public revision.
use crate::builder::ThemeExclusion;
use anyhow::Result;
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
    availability: HashMap<String, bool>,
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
            if needed(&name) && entry.file_type()?.is_dir() {
                files.directories.insert(name.clone());
                files.load_manifest(&entry.path(), &name, true);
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

    // Availability follows metadata on the assigned path, including directory
    // links and case-insensitive matches. Structure keys come from read_dir
    // and only include ordinary directories, as in the original preload.
    pub(super) fn select(&mut self, themes: &Path, selected: HashSet<String>) {
        for name in selected {
            let path = themes.join(&name);
            let present = path.is_dir();
            if present && !self.directories.contains(&name) {
                self.load_manifest(&path, &name, false);
            }
            self.availability.insert(name, present);
        }
    }

    pub(super) fn include_structures(&mut self, names: Vec<&str>, pages: &[String]) {
        self.used.extend(names.into_iter().map(str::to_owned));
        self.used.extend(pages.iter().cloned());
    }

    pub(super) fn available(&self, name: &str) -> bool {
        self.availability.get(name).copied().unwrap_or(false)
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

    pub(super) async fn structures(
        &mut self,
        pool: &sakka_db::Pool,
    ) -> Result<HashMap<String, Structure>> {
        let mut out = HashMap::new();
        for (theme, manifest) in &self.manifests {
            let Some(mut values) = manifest.structure.clone() else {
                continue;
            };
            if let Some(v) =
                sakka_db::theme_configs::get(pool, theme, "default", "structure").await?
                && let Ok(delta) = serde_json::from_value::<Structure>(v)
            {
                values.extend(delta.clone());
                self.structure_overrides.insert(theme.clone(), delta);
            }
            if !values.is_empty() {
                out.insert(theme.clone(), values);
            }
        }
        Ok(out)
    }

    pub(super) fn unchanged(&self, themes: &Path) -> Result<bool> {
        if self
            .availability
            .iter()
            .any(|(name, present)| themes.join(name).is_dir() != *present)
        {
            return Ok(false);
        }
        let mut now = Self::read_matching(themes, |name| {
            self.used.contains(name) || self.manifest_cards.contains(name)
        })?;
        for name in &self.manifest_cards {
            if !now.directories.contains(name) && self.available(name) {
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
            let effective = |snapshot: &Self| {
                let mut values = snapshot.manifests.get(name)?.structure.clone()?;
                if let Some(delta) = self.structure_overrides.get(name) {
                    values.extend(delta.clone());
                }
                Some(values)
            };
            if effective(self) != effective(&now) {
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
}
