//! What `sakka init` gives only a new site: the example, the themes other than
//! the default one, and the settings.
//!
//! The user owns these files from then on. A folder in which the user already
//! has something is left as it is.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::Path;

use anyhow::{Context, Result, anyhow, ensure};
use include_dir::{Dir, DirEntry};

use super::{extract_dir_overwrite, refuse_link};
use crate::builder::BASE_THEME;

/// Write the example and the themes of `scaffold`.
pub(super) fn add(scaffold: &Dir<'_>, project_dir: &Path) -> Result<()> {
    let folder = |name| {
        scaffold
            .get_dir(name)
            .ok_or_else(|| anyhow!("Scaffold missing {name}"))
    };
    // The example post imports the example library. With another library, or
    // without one, the site would not build.
    add_together(&[folder("lib")?, folder("content")?], project_dir)?;
    for theme in folder("themes")?.dirs() {
        if !theme.path().ends_with(BASE_THEME) {
            add_together(&[theme], project_dir)?;
        }
    }
    Ok(())
}

/// Write all of `folders`, or none if the user has something in one of them.
fn add_together(folders: &[&Dir<'_>], project_dir: &Path) -> Result<()> {
    for folder in folders {
        if !is_unused(folder, project_dir)? {
            return Ok(());
        }
    }
    for folder in folders {
        extract_dir_overwrite(folder, &project_dir.join(folder.path()), false)?;
    }
    Ok(())
}

/// Whether the site has nothing in `folder` except what a run that stopped left
/// there. The last file of such a run can be cut short.
fn is_unused(folder: &Dir<'_>, project_dir: &Path) -> Result<bool> {
    let path = project_dir.join(folder.path());
    if path.is_symlink() {
        return Ok(false);
    }
    let entries = match fs::read_dir(&path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error).with_context(|| failed_to_read(&path)),
    };
    for entry in entries {
        let entry = entry.with_context(|| failed_to_read(&path))?;
        let kind = entry.file_type().with_context(|| failed_to_read(&path))?;
        let unused = match folder.get_entry(folder.path().join(entry.file_name())) {
            Some(DirEntry::Dir(shipped)) => kind.is_dir() && is_unused(shipped, project_dir)?,
            Some(DirEntry::File(shipped)) => {
                kind.is_file()
                    && fs::read(entry.path())
                        .is_ok_and(|present| shipped.contents().starts_with(&present))
            }
            None => false,
        };
        if !unused {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The text of the settings, or `None` if there are none. An empty file counts
/// as none: no command accepts it, and a container can have it as a mount.
pub(super) fn read_settings(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text).filter(|text| !text.is_empty())),
        Err(error) if error.kind() == ErrorKind::NotFound && !path.is_symlink() => Ok(None),
        Err(error) => Err(error).with_context(|| failed_to_read(path)),
    }
}

/// Write the settings of a site that has none. A link to an empty file is an
/// error, so that nothing outside the site is written.
pub(super) fn write_settings(path: &Path, text: &str) -> Result<()> {
    refuse_link(path)?;
    let failed = || format!("Failed to write {}", path.display());
    let mut file = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .with_context(failed)?;
    ensure!(
        file.metadata().with_context(failed)?.len() == 0,
        "Another program wrote {} at the same time. Run `sakka init` again.",
        path.display()
    );
    let written = file.write_all(text.as_bytes());
    if written.is_err() {
        // With half of its settings the folder would count as a site.
        let _ = file.set_len(0);
    }
    written.with_context(failed)
}

fn failed_to_read(path: &Path) -> String {
    format!("Failed to read {}", path.display())
}
