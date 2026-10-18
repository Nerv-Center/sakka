//! Coordinates local emergency account maintenance with live servers.
//! The stable lock file is never removed; shared databases on different
//! project directories still require deployment-level coordination.

use anyhow::{Context, Result};
use std::fs::{File, OpenOptions};
use std::path::Path;

fn open(project: &Path) -> Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(project.join(".sakka-maintenance.lock"))
        .context("could not open the project maintenance lock")
}

pub(crate) fn serving(project: &Path) -> Result<File> {
    let file = open(project)?;
    fs2::FileExt::try_lock_shared(&file)
        .context("account maintenance is running; retry starting the server when it finishes")?;
    Ok(file)
}

pub(crate) fn exclusive(project: &Path) -> Result<File> {
    let file = open(project)?;
    fs2::FileExt::try_lock_exclusive(&file)
        .context("stop all servers for this project before resetting a password")?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_live_server_must_exit_before_emergency_reset() {
        let project = tempfile::tempdir().unwrap();
        let first = serving(project.path()).unwrap();
        let second = serving(project.path()).unwrap();
        assert!(exclusive(project.path()).is_err());
        drop(first);
        assert!(exclusive(project.path()).is_err());
        drop(second);
        let reset = exclusive(project.path()).unwrap();
        assert!(serving(project.path()).is_err());
        assert!(exclusive(project.path()).is_err());
        drop(reset);
        assert!(serving(project.path()).is_ok());
    }

    #[test]
    fn unrelated_projects_do_not_block_each_other() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let _server = serving(first.path()).unwrap();
        let _reset = exclusive(second.path()).unwrap();
    }
}
