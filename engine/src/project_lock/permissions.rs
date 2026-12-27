//! Gives the private folders of a project their permissions back.
//!
//! Many ways of copying a project drop them, and every use of the folders is refused then.
//! Commands and the server call this once at start; permissions that change while a server
//! runs stay refused. A folder with an unfinished change is left as it is, because another
//! account may have changed what a recovery would write.

use anyhow::{Context, Result, ensure};
use std::fs;
use std::path::{Path, PathBuf};

use super::{MEDIA_LOCKS, STORE, is_private, make_private, ordinary};

pub(crate) fn restore(project: &Path) -> Result<()> {
    let store = project.join(STORE);
    let operations = store.join("operations");
    let changes = entries(&operations)?;
    let mut lost = Vec::new();
    for folder in [&store, &operations].into_iter().chain(&changes) {
        if lost_permissions(folder)? {
            lost.push(folder.clone());
        }
    }
    ensure!(
        lost.is_empty() || changes.is_empty(),
        "{}",
        unfinished_change(&store)
    );
    let locks = project.join(MEDIA_LOCKS);
    if lost_permissions(&locks)? {
        lost.push(locks);
    }
    // Windows opens a file by its path whatever the folder around it allows.
    let files = ["writer.lock", "format"].map(|name| store.join(name));
    if lost.contains(&store) {
        for file in &files {
            if find(file)?.is_some_and(|metadata| metadata.is_file()) {
                close(file)?;
            }
        }
    }
    for folder in lost {
        close(&folder)?;
        ensure!(
            !lost_permissions(&folder)?,
            "The disk with {} does not store permissions. Move the site to another disk.",
            folder.display()
        );
    }
    Ok(())
}

fn close(path: &Path) -> Result<()> {
    make_private(path)
        .with_context(|| format!("cannot change the permissions of {}", path.display()))
}

fn find(path: &Path) -> Result<Option<fs::Metadata>> {
    ordinary(path).with_context(|| format!("cannot open {}", path.display()))
}

/// A missing folder is created when it is needed, and whatever else stands in its place is
/// reported by the code that uses it.
fn lost_permissions(folder: &Path) -> Result<bool> {
    let Some(metadata) = find(folder)?.filter(fs::Metadata::is_dir) else {
        return Ok(false);
    };
    match is_private(folder, &metadata) {
        Ok(private) => Ok(!private),
        // A running server finished its change in the meantime.
        Err(_) if find(folder)?.is_none() => Ok(false),
        Err(error) => Err(error.context(format!(
            "cannot read the permissions of {}",
            folder.display()
        ))),
    }
}

fn entries(operations: &Path) -> Result<Vec<PathBuf>> {
    if find(operations)?.is_none_or(|metadata| !metadata.is_dir()) {
        return Ok(Vec::new());
    }
    fs::read_dir(operations)
        .and_then(|entries| {
            entries
                .map(|entry| entry.map(|entry| entry.path()))
                .collect()
        })
        .with_context(|| format!("cannot open {}", operations.display()))
}

fn unfinished_change(store: &Path) -> String {
    let store = store.display();
    let mut message = format!(
        "{store} holds an unfinished change, and its permissions changed, for example because \
         the site was copied. Start Sakka on the original site to finish the change, stop it \
         and copy the site again."
    );
    if cfg!(unix) {
        message.push_str(&format!(
            " Without the original site, run: chmod go-rwx '{store}' '{store}/operations' \
             '{store}/operations/'*"
        ));
    }
    message
}

#[cfg(test)]
mod tests;
