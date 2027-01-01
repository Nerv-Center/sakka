//! The settings a graph loads for a space folder: the database row when rows
//! are given, otherwise the folder's `_space.toml`.

use std::path::Path;

use anyhow::Result;

use super::PreloadedConfig;
use crate::content::space::SpaceConfig;
use crate::content::space_visibility::SpaceVisibility;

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
