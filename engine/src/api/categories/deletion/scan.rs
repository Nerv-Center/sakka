//! Read a category's legacy post sources before any row changes.

use crate::api::categories::*;
use std::{
    collections::HashSet,
    path::{Path as FsPath, PathBuf},
};

/// The category's legacy paths, checked before any of its rows change.
pub(super) struct CategoryScan {
    pub(super) config_bytes: Option<Vec<u8>>,
    pub(super) posts: Vec<ScannedPost>,
}

pub(super) struct ScannedPost {
    pub(super) path: PathBuf,
    pub(super) slug: String,
    pub(super) chosen: bool,
    pub(super) destination: PathBuf,
}

pub(super) fn observe_posts(
    posts: Vec<ScannedPost>,
) -> impl Iterator<
    Item = Result<
        (
            ScannedPost,
            sakka_content::content::frontmatter::Frontmatter,
        ),
        ApiError,
    >,
> {
    posts.into_iter().map(|post| {
        let raw = std::fs::read_to_string(&post.path)?;
        let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(&raw)?;
        Ok((post, fm))
    })
}

/// Read the category config and enumerate source paths, refusing non-post files
/// and occupied destinations. Selected posts go to `target`, the rest to `general`.
pub(super) fn scan_category(
    source: &FsPath,
    config: &FsPath,
    selected: &HashSet<String>,
    target: &FsPath,
    general: &FsPath,
) -> Result<CategoryScan, ApiError> {
    let config_bytes = if config.is_file() {
        Some(std::fs::read(config)?)
    } else {
        None
    };
    let mut posts = Vec::new();
    if source.exists() {
        for entry in std::fs::read_dir(source)? {
            let entry = entry?;
            let path = entry.path();
            if path == config {
                continue;
            }
            if !entry.file_type()?.is_file()
                || path.extension().and_then(|e| e.to_str()) != Some("typ")
            {
                return Err(ApiError::conflict(
                    "Move non-post files out of the category before deleting it",
                ));
            }
            let post_slug = path
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or_else(|| ApiError::bad_request("Invalid post filename"))?
                .to_owned();
            validate_slug(&post_slug)?;
            let chosen = selected.contains(&post_slug);
            let directory = if chosen { target } else { general };
            let destination = directory.join(format!("{post_slug}.typ"));
            if destination.exists() {
                return Err(ApiError::conflict(format!(
                    "Post '{post_slug}' already exists in target category"
                )));
            }
            posts.push(ScannedPost {
                path,
                slug: post_slug,
                chosen,
                destination,
            });
        }
    }
    Ok(CategoryScan {
        config_bytes,
        posts,
    })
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
