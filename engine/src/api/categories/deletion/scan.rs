//! Read a category's legacy post sources before any row changes.

use super::step::{StepError, StopReason};
use crate::api::categories::*;
use std::{
    collections::HashSet,
    path::{Path as FsPath, PathBuf},
};

fn fault(error: std::io::Error) -> StepError {
    StepError::Fault(ApiError::from(error))
}

/// The slug of a post file in a category folder, `None` for the category
/// config, or a stop for anything else.
fn post_slug(entry: &std::fs::DirEntry, config: &FsPath) -> Result<Option<String>, StepError> {
    let path = entry.path();
    if path == config {
        return Ok(None);
    }
    if !entry.file_type().map_err(fault)?.is_file()
        || path.extension().and_then(|e| e.to_str()) != Some("typ")
    {
        return Err(StepError::Stop(StopReason::NotAPost));
    }
    let slug = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or(StepError::Stop(StopReason::NotAPost))?
        .to_owned();
    if validate_slug(&slug).is_err() {
        return Err(StepError::Stop(StopReason::NotAPost));
    }
    Ok(Some(slug))
}

#[cfg(test)]
pub(crate) static FOLDER_ENTRIES_READ: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

pub(super) struct FolderPage {
    pub(super) slugs: Vec<String>,
    pub(super) finished: bool,
}

pub(super) fn observe_post(
    path: &FsPath,
) -> Result<(String, sakka_content::content::frontmatter::Frontmatter), ApiError> {
    let raw = std::fs::read_to_string(path)?;
    let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(&raw)?;
    Ok((raw, fm))
}

/// Read up to one more post file than this batch can take.
pub(super) fn take_post_files(
    source: &FsPath,
    config: &FsPath,
    limit: usize,
) -> Result<FolderPage, StepError> {
    if !source.exists() {
        return Ok(FolderPage {
            slugs: Vec::new(),
            finished: true,
        });
    }
    let mut slugs = Vec::new();
    for entry in std::fs::read_dir(source).map_err(fault)? {
        let entry = entry.map_err(fault)?;
        #[cfg(test)]
        FOLDER_ENTRIES_READ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Some(slug) = post_slug(&entry, config)? {
            slugs.push(slug);
            if slugs.len() > limit {
                break;
            }
        }
    }
    let finished = slugs.len() <= limit;
    slugs.truncate(limit);
    slugs.sort_unstable();
    Ok(FolderPage { slugs, finished })
}

/// Every post slug in the category folder, sorted. Anything in the folder
/// other than post files and the category config stops the delete.
pub(super) fn scan_category(source: &FsPath, config: &FsPath) -> Result<Vec<String>, StepError> {
    let mut slugs = Vec::new();
    if source.exists() {
        for entry in std::fs::read_dir(source).map_err(fault)? {
            if let Some(slug) = post_slug(&entry.map_err(fault)?, config)? {
                slugs.push(slug);
            }
        }
    }
    slugs.sort_unstable();
    Ok(slugs)
}

/// The files looked up for a taken address, with the thread that looked.
#[cfg(test)]
pub(super) static LOOKED_UP_ON: std::sync::Mutex<Vec<(PathBuf, std::thread::ThreadId)>> =
    std::sync::Mutex::new(Vec::new());

/// Stops at the first post whose address in the folder it moves to is taken.
/// A category can hold any number of posts and each needs a file lookup, so
/// the lookups run on the blocking pool.
pub(super) async fn check_destinations(
    slugs: &[String],
    selected: &HashSet<String>,
    target: &FsPath,
    general: &FsPath,
) -> Result<(), StopReason> {
    let files: Vec<_> = slugs
        .iter()
        .map(|slug| {
            let directory = if selected.contains(slug) {
                target
            } else {
                general
            };
            (slug.clone(), directory.join(format!("{slug}.typ")))
        })
        .collect();
    let taken = crate::blocking::run(move || {
        files.into_iter().find(|(_, file)| {
            #[cfg(test)]
            LOOKED_UP_ON
                .lock()
                .unwrap()
                .push((file.clone(), std::thread::current().id()));
            file.exists()
        })
    })
    .await;
    taken.map_or(Ok(()), |(slug, _)| Err(StopReason::AddressInUse(slug)))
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
