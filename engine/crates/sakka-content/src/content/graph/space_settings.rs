//! The settings a graph loads for a space folder: the database row when rows
//! are given, otherwise the folder's `_space.toml`. Also which spaces need a
//! role, including the ones a public load leaves out of the graph.

use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;

use super::PreloadedConfig;
use crate::content::space::SpaceConfig;
use crate::content::space_visibility::SpaceVisibility;
use crate::navigation::identity::{ContentKind, ReferenceAddress};
use crate::navigation::private_spaces::PrivateSpaces;

/// The settings of the space `slug` in the folder `path`.
pub(super) fn settings(
    path: &Path,
    slug: &str,
    preloaded: Option<&PreloadedConfig>,
) -> Result<SpaceConfig> {
    if let Some(rows) = preloaded {
        return Ok(rows
            .spaces
            .get(slug)
            .cloned()
            .unwrap_or_else(|| unconfigured(slug)));
    }
    let file = path.join("_space.toml");
    if file.exists() {
        let content = std::fs::read_to_string(&file)?;
        Ok(SpaceConfig::from_toml_file(&content, &file)?)
    } else {
        Ok(unconfigured(slug))
    }
}

/// Which spaces a load found, by slug, and whether each needs a role.
#[derive(Debug, Default)]
pub(super) struct SpaceAccess {
    private: HashMap<String, bool>,
}

impl SpaceAccess {
    /// Start with every row, because a stored space can lack a folder.
    pub(super) fn new(preloaded: Option<&PreloadedConfig>) -> Self {
        let mut access = Self::default();
        for (slug, settings) in preloaded.iter().flat_map(|rows| &rows.spaces) {
            access.record(slug, settings.visibility);
        }
        access
    }

    pub(super) fn record(&mut self, slug: &str, visibility: SpaceVisibility) {
        self.private
            .insert(slug.to_owned(), !visibility.is_readable_without_role());
    }

    /// Record a space whose slug breaks the identifier rule, and give whether
    /// it needs a role. Settings that are missing from the rows or cannot be
    /// read count as private, and do not stop the build.
    pub(super) fn record_left_out(
        &mut self,
        path: &Path,
        slug: &str,
        preloaded: Option<&PreloadedConfig>,
    ) -> bool {
        let visibility = if preloaded.is_some_and(|rows| !rows.spaces.contains_key(slug)) {
            SpaceVisibility::Private
        } else {
            settings(path, slug, preloaded)
                .map_or(SpaceVisibility::Private, |settings| settings.visibility)
        };
        self.record(slug, visibility);
        !visibility.is_readable_without_role()
    }

    /// The spaces that need a role. Of the spaces in `references` that the
    /// load did not find, one whose slug breaks the identifier rule counts as
    /// private, so that its slug is not published. One with a valid slug does
    /// not, so a link to it stays an error.
    pub(super) fn private_spaces(&self, references: &[ReferenceAddress]) -> PrivateSpaces {
        let found = self
            .private
            .iter()
            .filter(|(_, private)| **private)
            .map(|(slug, _)| slug);
        let unknown = references
            .iter()
            .filter(|r| r.kind == ContentKind::Space && !r.names_are_valid())
            .map(|r| &r.slug)
            .filter(|slug| !self.private.contains_key(*slug));
        PrivateSpaces::new(found.chain(unknown).cloned(), references)
    }
}

fn unconfigured(slug: &str) -> SpaceConfig {
    SpaceConfig {
        name: slug.to_owned(),
        description: None,
        theme: None,
        space_type: "blog".to_string(),
        layout: None,
        sections: None,
        cover: None,
        cover_focal: None,
        cover_video: None,
        theme_card_default: None,
        card_label: None,
        accent_color: None,
        card_source: None,
        card_animation: None,
        visibility: SpaceVisibility::Public,
        default_visibility: None,
        default_license: None,
        backend_name: None,
    }
}

#[cfg(test)]
mod tests;
