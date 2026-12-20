//! Read a category's legacy post sources before any row changes.

use super::step::{StepError, StopReason};
use crate::api::categories::*;
use std::{
    collections::HashSet,
    path::{Path as FsPath, PathBuf},
};

/// The category's legacy paths, checked before any of its rows change.
pub(super) struct CategoryScan {
    pub(super) config_bytes: Option<Vec<u8>>,
    pub(super) slugs: Vec<String>,
}

pub(super) fn observe_posts(
    posts: Vec<(String, PathBuf)>,
) -> impl Iterator<
    Item = Result<
        (
            String,
            PathBuf,
            sakka_content::content::frontmatter::Frontmatter,
        ),
        ApiError,
    >,
> {
    posts.into_iter().map(|(slug, path)| {
        let raw = std::fs::read_to_string(&path)?;
        let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(&raw)?;
        Ok((slug, path, fm))
    })
}

/// Read the category config and enumerate the category's legacy post slugs.
pub(super) fn scan_category(source: &FsPath, config: &FsPath) -> Result<CategoryScan, StepError> {
    let config_bytes = if config.is_file() {
        Some(std::fs::read(config).map_err(|error| StepError::Fault(ApiError::from(error)))?)
    } else {
        None
    };
    let mut slugs = Vec::new();
    if source.exists() {
        for entry in
            std::fs::read_dir(source).map_err(|error| StepError::Fault(ApiError::from(error)))?
        {
            let entry = entry.map_err(|error| StepError::Fault(ApiError::from(error)))?;
            let path = entry.path();
            if path == config {
                continue;
            }
            if !entry
                .file_type()
                .map_err(|error| StepError::Fault(ApiError::from(error)))?
                .is_file()
                || path.extension().and_then(|e| e.to_str()) != Some("typ")
            {
                return Err(StepError::Stop(StopReason::NotAPost));
            }
            let post_slug = path
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or(StepError::Stop(StopReason::NotAPost))?
                .to_owned();
            if validate_slug(&post_slug).is_err() {
                return Err(StepError::Stop(StopReason::NotAPost));
            }
            slugs.push(post_slug);
        }
    }
    slugs.sort_unstable();
    Ok(CategoryScan {
        config_bytes,
        slugs,
    })
}

pub(super) fn check_destinations(
    slugs: &[String],
    selected: &HashSet<String>,
    target: &FsPath,
    general: &FsPath,
) -> Result<(), StopReason> {
    for slug in slugs {
        let directory = if selected.contains(slug) {
            target
        } else {
            general
        };
        if directory.join(format!("{slug}.typ")).exists() {
            return Err(StopReason::AddressInUse(slug.clone()));
        }
    }
    Ok(())
}

pub(super) async fn ensure_general_in(
    tx: &mut sakka_db::Transaction<'_>,
    project_dir: &FsPath,
    space: &str,
    operation: &crate::api::mutation::Operation,
) -> Result<PathBuf, ApiError> {
    if sakka_db::categories::get_in(tx, space, "general")
        .await?
        .is_none()
    {
        sakka_db::categories::insert_in(
            tx,
            &CategoryRow {
                space: space.into(),
                slug: "general".into(),
                name: "General".into(),
                description: None,
                icon: None,
                color: None,
                sort_order: 0,
            },
        )
        .await?;
    }
    let space_dir = project_dir.join("content").join(space);
    let general = space_dir.join("general");
    operation.mkdir(&general).await?;
    Ok(general)
}
