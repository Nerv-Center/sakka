//! Coordinates local emergency account maintenance with live servers.
//! The stable lock file is never removed; shared databases on different
//! project directories still require deployment-level coordination.

use anyhow::{Context, Result};
use sakka_content::private_file::{SERVER_LOCK, close_lock_of_root};
use std::fs::File;
use std::path::Path;

fn open(project: &Path) -> Result<File> {
    // The folder may be reached through a link, which `lock_file` refuses.
    project
        .canonicalize()
        .map_err(anyhow::Error::from)
        .and_then(|project| crate::project_lock::lock_file(&project.join(SERVER_LOCK)))
        .context("could not open the project maintenance lock")
}

pub(crate) fn serving(project: &Path) -> Result<MaintenanceLease> {
    let file = open(project)?;
    fs2::FileExt::try_lock_shared(&file)
        .context("account maintenance is running; retry starting the server when it finishes")?;
    close_lock_of_root(&file);
    Ok(MaintenanceLease {
        _sources: None,
        _server_exclusion: file,
    })
}

pub(crate) struct MaintenanceLease {
    _sources: Option<crate::project_lock::SourceLease>,
    _server_exclusion: File,
}

#[cfg(unix)]
impl Drop for MaintenanceLease {
    fn drop(&mut self) {
        // A child can hold an inherited descriptor between fork and exec.
        // Unlock explicitly so its descriptor cannot extend this lease.
        drop(self._sources.take());
        let _ = fs2::FileExt::unlock(&self._server_exclusion);
    }
}

pub(crate) fn exclusive(project: &Path) -> Result<MaintenanceLease> {
    let file = open(project)?;
    fs2::FileExt::try_lock_exclusive(&file)
        .context("stop all servers for this project before account maintenance")?;
    let mut lease = MaintenanceLease {
        _sources: None,
        _server_exclusion: file,
    };
    lease._sources = Some(crate::project_lock::source(project)?);
    Ok(lease)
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

    #[cfg(target_os = "linux")]
    #[test]
    fn serving_releases_lock_with_inherited_descriptor_open() {
        let project = tempfile::tempdir().unwrap();
        let lease = serving(project.path()).unwrap();
        let inherited = lease._server_exclusion.try_clone().unwrap();

        assert!(exclusive(project.path()).is_err());
        drop(lease);
        assert!(exclusive(project.path()).is_ok());
        drop(inherited);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn maintenance_releases_both_locks_with_inherited_descriptors_open() {
        let project = tempfile::tempdir().unwrap();
        let lease = exclusive(project.path()).unwrap();
        let inherited_exclusion = lease._server_exclusion.try_clone().unwrap();
        let inherited_sources = lease._sources.as_ref().unwrap().try_clone_file().unwrap();

        assert!(serving(project.path()).is_err());
        assert!(crate::project_lock::source(project.path()).is_err());
        drop(lease);
        let serving_available = serving(project.path()).is_ok();
        let sources_available = crate::project_lock::source(project.path()).is_ok();
        assert_eq!((serving_available, sources_available), (true, true));
        drop((inherited_exclusion, inherited_sources));
    }

    #[test]
    fn unrelated_projects_do_not_block_each_other() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let _server = serving(first.path()).unwrap();
        let _reset = exclusive(second.path()).unwrap();
    }

    #[test]
    fn maintenance_refuses_pending_filesystem_recovery() {
        let project = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(project.path().join(".sakka-mutations/operations/pending"))
            .unwrap();
        assert!(exclusive(project.path()).is_err());
        assert!(serving(project.path()).is_ok());
    }
}
