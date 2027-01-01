//! Disk intent records and artifact ownership for reversible filesystem work.

use crate::mutation_store::actions::{Action, Expected};
use crate::mutation_store::cleanup;
use crate::mutation_store::manifest::{self, Manifest, Record, Resolution, artifact_name};
use crate::mutation_store::paths::{self, State, checked, ordinary, relative, state};
use crate::project_lock::Access;
use anyhow::{Result, ensure};
use sakka_db::filesystem_mutations::Outcome;
use std::collections::BTreeMap;
use std::fs;
#[cfg(any(all(not(windows), not(target_os = "linux")), test))]
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

pub(crate) struct Journal {
    project: PathBuf,
    directory: PathBuf,
    manifest: Manifest,
    poisoned: bool,
    #[cfg(test)]
    metadata_written: std::cell::Cell<u64>,
}

impl Journal {
    pub(crate) fn create(project: &Path, id: &str) -> Result<Self> {
        ensure!(paths::valid_id(id), "Invalid filesystem operation ID");
        let directory = paths::store(project)?.join("operations").join(id);
        ensure!(
            ordinary(&directory)?.is_none(),
            "Filesystem journal already exists"
        );
        paths::private_directory(&directory)?;
        let (manifest, written) = Manifest::create(&directory.join(manifest::NAME), id)?;
        #[cfg(not(test))]
        let _ = written;
        Ok(Self {
            project: project.canonicalize()?,
            directory,
            manifest,
            poisoned: false,
            #[cfg(test)]
            metadata_written: std::cell::Cell::new(written),
        })
    }

    pub(crate) fn open(project: &Path, id: &str) -> Result<Self> {
        ensure!(paths::valid_id(id), "Invalid filesystem operation ID");
        let directory = paths::store(project)?.join("operations").join(id);
        ensure!(
            ordinary(&directory)?.is_some_and(|m| m.is_dir()),
            "Filesystem journal is missing"
        );
        paths::private_directory(&directory)?;
        let manifest = Manifest::load(&directory, id)?;
        let journal = Self {
            project: project.canonicalize()?,
            directory,
            manifest,
            poisoned: false,
            #[cfg(test)]
            metadata_written: std::cell::Cell::new(0),
        };
        journal.check_contents()?;
        Ok(journal)
    }

    fn record(&mut self, record: Record) -> Result<()> {
        match self
            .manifest
            .append(&self.directory.join(manifest::NAME), record)
        {
            Ok(written) => {
                #[cfg(test)]
                self.metadata_written
                    .set(self.metadata_written.get() + written);
                #[cfg(not(test))]
                let _ = written;
                Ok(())
            }
            Err(error) => {
                self.poisoned = true;
                Err(error)
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn metadata_written(&self) -> u64 {
        self.metadata_written.get()
    }

    #[cfg(test)]
    pub(crate) fn manifest_path(&self) -> PathBuf {
        self.directory.join(manifest::NAME)
    }

    fn writable(&self) -> Result<()> {
        ensure!(
            !self.poisoned,
            "Journal metadata write failed; recover before continuing"
        );
        ensure!(
            self.manifest.resolution.is_none(),
            "Filesystem journal is already resolving"
        );
        Ok(())
    }

    fn reserve(&mut self) -> Result<String> {
        self.writable()?;
        let name = format!("artifact-{}", uuid::Uuid::new_v4());
        self.record(Record::Artifact { name: name.clone() })?;
        Ok(name)
    }

    fn apply(&mut self, action: Action) -> Result<()> {
        self.writable()?;
        self.record(Record::Action {
            action: action.clone(),
        })?;
        action.apply(&self.project, &self.directory)
    }

    fn parent(&mut self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            self.mkdir(parent)?;
        }
        Ok(())
    }

    pub(crate) fn write(&mut self, path: &Path, bytes: &[u8]) -> Result<()> {
        self.replace_file(path, bytes, false, Access::Kept)
    }

    /// Writes a file that only its owner can open.
    pub(crate) fn write_private(&mut self, path: &Path, bytes: &[u8]) -> Result<()> {
        self.replace_file(path, bytes, false, Access::OwnerOnly)
    }

    pub(crate) fn create_file(&mut self, path: &Path, bytes: &[u8]) -> Result<()> {
        self.replace_file(path, bytes, true, Access::Kept)
    }

    fn replace_file(
        &mut self,
        path: &Path,
        bytes: &[u8],
        create_only: bool,
        access: Access,
    ) -> Result<()> {
        self.writable()?;
        let relative_path = relative(path)?;
        let absolute = checked(&self.project, &relative_path)?;
        let before = state(&absolute)?;
        ensure!(
            !create_only || before.is_none(),
            "Filesystem destination is occupied"
        );
        ensure!(
            before.as_ref().is_none_or(|s| !s.directory()),
            "Cannot replace a directory with a file"
        );
        self.parent(path)?;
        let backup = if before.is_some() {
            Some(self.reserve()?)
        } else {
            None
        };
        let staged = self.reserve()?;
        let staged_path = self.directory.join(&staged);
        #[cfg(windows)]
        let mut file = {
            let _ = access;
            crate::project_lock::windows::stage_file(&staged_path, &absolute)?
        };
        #[cfg(target_os = "linux")]
        let mut file = crate::project_lock::linux::stage_file(&staged_path, &absolute)?;
        #[cfg(all(not(windows), not(target_os = "linux")))]
        let mut file = match access {
            Access::OwnerOnly => crate::project_lock::private_file(&staged_path)?,
            Access::Kept => OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&staged_path)?,
        };
        file.set_len(0)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        #[cfg(target_os = "linux")]
        crate::project_lock::linux::finish_file(&file, &absolute, access)?;
        drop(file);
        #[cfg(all(not(windows), not(target_os = "linux")))]
        if before.is_some() && access == Access::Kept {
            fs::set_permissions(&staged_path, fs::metadata(&absolute)?.permissions())?;
        }
        let after = state(&staged_path)?
            .ok_or_else(|| anyhow::anyhow!("Staged replacement disappeared"))?;
        self.apply(Action::Replace {
            path: relative_path,
            before,
            after,
            backup,
            staged,
        })
    }

    pub(crate) fn move_path(&mut self, from: &Path, to: &Path) -> Result<()> {
        let (from_name, to_name) = (relative(from)?, relative(to)?);
        ensure!(
            from != to && !to.starts_with(from) && !from.starts_with(to),
            "Overlapping move paths"
        );
        let from_path = checked(&self.project, &from_name)?;
        let to_path = checked(&self.project, &to_name)?;
        let before = state(&from_path)?.ok_or_else(|| anyhow::anyhow!("Move source is missing"))?;
        ensure!(
            ordinary(&to_path)?.is_none(),
            "Move destination is occupied"
        );
        self.parent(to)?;
        self.apply(Action::Move {
            from: from_name,
            to: to_name,
            before,
        })
    }

    pub(crate) fn remove(&mut self, path: &Path) -> Result<()> {
        let name = relative(path)?;
        let before = state(&checked(&self.project, &name)?)?
            .ok_or_else(|| anyhow::anyhow!("Removal source is missing"))?;
        let backup = self.reserve()?;
        self.apply(Action::Remove {
            path: name,
            before,
            backup,
        })
    }

    /// Remove `path` only while it is a regular file holding `expected`, the
    /// bytes the caller checked. `false` leaves anything else in place.
    pub(crate) fn remove_if_holds(&mut self, path: &Path, expected: &[u8]) -> Result<bool> {
        let name = relative(path)?;
        let full = checked(&self.project, &name)?;
        if !ordinary(&full)?.is_some_and(|metadata| metadata.is_file()) {
            return Ok(false);
        }
        // Recorded before the comparison, so that the action refuses a file that
        // is saved after it.
        let Some(before) = state(&full)? else {
            return Ok(false);
        };
        if before.directory() || fs::read(&full)? != expected {
            return Ok(false);
        }
        let backup = self.reserve()?;
        self.apply(Action::Remove {
            path: name,
            before,
            backup,
        })?;
        Ok(true)
    }

    pub(crate) fn mkdir(&mut self, path: &Path) -> Result<()> {
        self.writable()?;
        let name = relative(path)?;
        let mut current = PathBuf::new();
        for component in name.split('/') {
            current.push(component);
            let name = relative(&current)?;
            match ordinary(&checked(&self.project, &name)?)? {
                Some(metadata) => {
                    ensure!(metadata.is_dir(), "Directory path is occupied by a file");
                }
                None => {
                    // Publish a previously fingerprinted empty object so undo
                    // can distinguish our directory from unexpected edits.
                    let stage = self.stage_directory()?;
                    self.install_tree(&current, &stage, false)?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn remove_empty_dir(&mut self, path: &Path) -> Result<()> {
        let name = relative(path)?;
        let absolute = checked(&self.project, &name)?;
        ensure!(
            ordinary(&absolute)?.is_some_and(|m| m.is_dir()),
            "Expected an empty directory"
        );
        ensure!(
            fs::read_dir(absolute)?.next().is_none(),
            "Directory is not empty"
        );
        // Retain the directory object itself, including ACL, mode and identity.
        // Recreating it on abort would silently inherit different permissions.
        self.remove(path)
    }

    pub(crate) fn stage_directory(&mut self) -> Result<PathBuf> {
        let name = self.reserve()?;
        let path = self.directory.join(name);
        paths::private_directory(&path)?;
        Ok(path)
    }

    pub(crate) fn install_tree(&mut self, path: &Path, stage: &Path, replace: bool) -> Result<()> {
        let staged = stage
            .strip_prefix(&self.directory)?
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("Invalid staged tree"))?
            .to_owned();
        ensure!(
            artifact_name(&staged) && self.manifest.owns(&staged),
            "Staged tree is not journal-owned"
        );
        let name = relative(path)?;
        let before = state(&checked(&self.project, &name)?)?;
        ensure!(
            replace || before.is_none(),
            "Filesystem destination is occupied"
        );
        ensure!(
            before.as_ref().is_none_or(State::directory),
            "Cannot replace a file with a directory"
        );
        self.parent(path)?;
        #[cfg(any(windows, target_os = "linux"))]
        let staged = {
            let name = self.reserve()?;
            #[cfg(windows)]
            crate::project_lock::windows::prepare_tree(
                stage,
                &checked(&self.project, &relative(path)?)?,
                &self.directory.join(&name),
            )?;
            #[cfg(target_os = "linux")]
            crate::project_lock::linux::prepare_tree(
                stage,
                &checked(&self.project, &relative(path)?)?,
                &self.directory.join(&name),
            )?;
            name
        };
        #[cfg(any(windows, target_os = "linux"))]
        let prepared = self.directory.join(&staged);
        #[cfg(any(windows, target_os = "linux"))]
        let stage = prepared.as_path();
        let after = state(stage)?
            .filter(State::directory)
            .ok_or_else(|| anyhow::anyhow!("Staged tree is missing"))?;
        let backup = if before.is_some() {
            Some(self.reserve()?)
        } else {
            None
        };
        self.apply(Action::Replace {
            path: name,
            before,
            after,
            backup,
            staged,
        })
    }

    fn check_contents(&self) -> Result<()> {
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("Invalid journal entry name"))?;
            ensure!(
                name == manifest::NAME || name == cleanup::NAME || self.manifest.owns(&name),
                "Unrecognized filesystem journal entry"
            );
            ordinary(&entry.path())?;
        }
        Ok(())
    }

    fn verify_committed(&self) -> Result<()> {
        let mut expected = BTreeMap::<PathBuf, Expected>::new();
        for action in &self.manifest.actions {
            for (path, value) in action.expected() {
                let path = PathBuf::from(path);
                let replaced: Vec<_> = expected
                    .range(path.clone()..)
                    .take_while(|(key, _)| key.starts_with(&path))
                    .map(|(key, _)| key.clone())
                    .collect();
                for key in replaced {
                    expected.remove(&key);
                }
                for ancestor in path.ancestors().skip(1) {
                    if let Some(value @ Expected::Snapshot(Some(State::Directory { .. }))) =
                        expected.get_mut(ancestor)
                    {
                        *value = Expected::Directory;
                    }
                }
                expected.insert(path, value);
            }
        }
        for (path, expected) in expected {
            let path = checked(&self.project, &relative(&path)?)?;
            match expected {
                Expected::Snapshot(expected) => ensure!(
                    state(&path)? == expected,
                    "Committed filesystem state changed"
                ),
                Expected::Directory => ensure!(
                    ordinary(&path)?.is_some_and(|m| m.is_dir()),
                    "Committed directory is missing"
                ),
            }
        }
        Ok(())
    }

    fn prepare_cleanup(&mut self) -> Result<()> {
        if self.manifest.cleanup.is_some() {
            return Ok(());
        }
        let id = self
            .directory
            .file_name()
            .and_then(|s| s.to_str())
            .expect("journal directory is named by its operation id");
        let digest = cleanup::prepare(&self.directory, id, &self.manifest)?;
        // The plan must describe the same verified artifacts as the operation.
        for action in &self.manifest.actions {
            action.verify_artifacts(&self.directory)?;
        }
        self.record(Record::Cleanup { digest })
    }

    pub(crate) fn resolve(&mut self, outcome: Outcome) -> Result<()> {
        if self.poisoned {
            let id = self
                .directory
                .file_name()
                .and_then(|s| s.to_str())
                .expect("journal directory is named by its operation id")
                .to_owned();
            self.manifest = Manifest::load(&self.directory, &id)?;
            self.poisoned = false;
        }
        self.check_contents()?;
        let resolution = match outcome {
            Outcome::Committed => Resolution::Committed,
            Outcome::Aborted => Resolution::Aborted,
        };
        ensure!(
            self.manifest.resolution.is_none_or(|old| old == resolution),
            "Contradictory filesystem resolution"
        );
        if self.manifest.cleanup.is_none() {
            for action in &self.manifest.actions {
                action.verify_artifacts(&self.directory)?;
            }
            if self.manifest.resolution.is_none() {
                self.record(Record::Resolution {
                    outcome: resolution,
                })?;
            }
            if resolution == Resolution::Committed {
                self.verify_committed()?;
            } else {
                while self.manifest.undone < self.manifest.actions.len() {
                    let index = self.manifest.actions.len() - self.manifest.undone - 1;
                    self.manifest.actions[index].undo(&self.project, &self.directory)?;
                    self.record(Record::Undone {
                        count: self.manifest.undone + 1,
                    })?;
                }
            }
            self.prepare_cleanup()?;
        }
        let id = self
            .directory
            .file_name()
            .and_then(|s| s.to_str())
            .expect("journal directory is named by its operation id");
        cleanup::finish(
            &self.directory,
            id,
            self.manifest
                .cleanup
                .as_ref()
                .expect("prepare_cleanup records the cleanup plan"),
            &self.manifest,
        )
    }
}

pub(crate) fn pending(project: &Path) -> Result<Vec<String>> {
    let Some(root) = paths::existing_store(project)? else {
        return Ok(Vec::new());
    };
    let root = root.join("operations");
    let mut ids = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let id = entry
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("Invalid filesystem journal ID"))?;
        ensure!(
            paths::valid_id(&id) && ordinary(&entry.path())?.is_some_and(|m| m.is_dir()),
            "Unrecognized pending filesystem journal"
        );
        ids.push(id);
    }
    ids.sort_unstable();
    Ok(ids)
}

#[cfg(test)]
mod recovery_tests;
