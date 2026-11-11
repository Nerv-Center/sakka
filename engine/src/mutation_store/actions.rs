//! Apply/undo recorded actions, refusing states that no journal action explains.

use crate::mutation_store::paths::{State, checked, ordinary, state};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Action {
    Replace {
        path: String,
        before: Option<State>,
        after: State,
        backup: Option<String>,
        staged: String,
    },
    Remove {
        path: String,
        before: State,
        backup: String,
    },
    Move {
        from: String,
        to: String,
        before: State,
    },
    CreateDirectory {
        path: String,
    },
    RemoveDirectory {
        path: String,
    },
}

#[derive(Clone)]
pub(crate) enum Expected {
    Snapshot(Option<State>),
    Directory,
}

impl Action {
    pub(crate) fn paths(&self) -> Vec<&str> {
        match self {
            Self::Replace { path, .. }
            | Self::Remove { path, .. }
            | Self::CreateDirectory { path }
            | Self::RemoveDirectory { path } => vec![path],
            Self::Move { from, to, .. } => vec![from, to],
        }
    }

    pub(crate) fn artifacts(&self) -> Vec<&str> {
        match self {
            Self::Replace { backup, staged, .. } => backup
                .iter()
                .map(String::as_str)
                .chain([staged.as_str()])
                .collect(),
            Self::Remove { backup, .. } => vec![backup],
            _ => Vec::new(),
        }
    }

    pub(crate) fn valid_states(&self) -> bool {
        match self {
            Self::Replace {
                before,
                after,
                backup,
                ..
            } => {
                before.as_ref().is_none_or(State::valid)
                    && after.valid()
                    && before.is_some() == backup.is_some()
                    && before
                        .as_ref()
                        .is_none_or(|value| value.directory() == after.directory())
            }
            Self::Move { before, .. } | Self::Remove { before, .. } => before.valid(),
            _ => true,
        }
    }

    pub(crate) fn verify_artifacts(&self, directory: &Path) -> Result<()> {
        let checks = match self {
            Self::Replace {
                before,
                after,
                backup,
                staged,
                ..
            } => {
                let mut checks = vec![(staged.as_str(), after)];
                if let (Some(backup), Some(before)) = (backup, before) {
                    checks.push((backup, before));
                }
                checks
            }
            Self::Remove { before, backup, .. } => vec![(backup.as_str(), before)],
            _ => Vec::new(),
        };
        for (name, expected) in checks {
            if let Some(actual) = state(&directory.join(name))? {
                ensure!(&actual == expected, "Journal artifact changed unexpectedly");
            }
        }
        Ok(())
    }

    pub(crate) fn apply(&self, project: &Path, artifacts: &Path) -> Result<()> {
        match self {
            Self::Replace {
                path,
                before,
                after,
                backup,
                staged,
            } => {
                let path = checked(project, path)?;
                ensure!(
                    state(&path)? == *before,
                    "Source changed before replacement"
                );
                let staged = artifacts.join(staged);
                ensure!(
                    state(&staged)?.as_ref() == Some(after),
                    "Staged replacement changed"
                );
                if before.is_some() {
                    let backup = artifacts.join(backup.as_ref().unwrap());
                    ensure!(
                        ordinary(&backup)?.is_none(),
                        "Replacement backup already occupied"
                    );
                    fs::rename(&path, backup)?;
                }
                if !after.directory() {
                    fs::hard_link(&staged, &path)?;
                    fs::remove_file(staged)?;
                } else {
                    fs::rename(staged, path)?;
                }
            }
            Self::Remove {
                path,
                before,
                backup,
            } => {
                let path = checked(project, path)?;
                ensure!(
                    state(&path)?.as_ref() == Some(before),
                    "Source changed before removal"
                );
                let backup = artifacts.join(backup);
                ensure!(
                    ordinary(&backup)?.is_none(),
                    "Removal backup already occupied"
                );
                fs::rename(path, backup)?;
            }
            Self::Move { from, to, before } => {
                let (from, to) = (checked(project, from)?, checked(project, to)?);
                ensure!(
                    state(&from)?.as_ref() == Some(before) && ordinary(&to)?.is_none(),
                    "Move paths changed"
                );
                fs::rename(from, to)?;
            }
            Self::CreateDirectory { path } => fs::create_dir(checked(project, path)?)?,
            Self::RemoveDirectory { path } => fs::remove_dir(checked(project, path)?)?,
        }
        Ok(())
    }

    pub(crate) fn undo(&self, project: &Path, artifacts: &Path) -> Result<()> {
        match self {
            Self::Replace {
                path,
                before,
                after,
                backup,
                staged,
            } => {
                let path = checked(project, path)?;
                let current = state(&path)?;
                let saved = backup.as_ref().map(|name| artifacts.join(name));
                if current == *before && saved.as_ref().is_none_or(|path| !path.exists()) {
                    return Ok(());
                }
                ensure!(
                    current.as_ref() == Some(after) || current.is_none(),
                    "Unexpected source during replacement recovery"
                );
                if let Some(before) = before {
                    let backup = artifacts.join(backup.as_ref().unwrap());
                    ensure!(
                        state(&backup)?.as_ref() == Some(before),
                        "Replacement backup changed or is missing"
                    );
                    if current.as_ref().is_some_and(State::directory) {
                        let staged = artifacts.join(staged);
                        ensure!(
                            ordinary(&staged)?.is_none(),
                            "Recovery staging path is occupied"
                        );
                        fs::rename(&path, staged)?;
                    }
                    fs::rename(backup, path)?;
                } else if after.directory() {
                    let staged = artifacts.join(staged);
                    ensure!(
                        ordinary(&staged)?.is_none(),
                        "Recovery staging path is occupied"
                    );
                    fs::rename(path, staged)?;
                } else {
                    fs::remove_file(path)?;
                }
            }
            Self::Remove {
                path,
                before,
                backup,
            } => {
                let path = checked(project, path)?;
                if state(&path)?.as_ref() == Some(before) {
                    return Ok(());
                }
                ensure!(
                    ordinary(&path)?.is_none(),
                    "Removed path was occupied before recovery"
                );
                let backup = artifacts.join(backup);
                ensure!(
                    state(&backup)?.as_ref() == Some(before),
                    "Removal backup changed or is missing"
                );
                fs::rename(backup, path)?;
            }
            Self::Move { from, to, before } => {
                let (from, to) = (checked(project, from)?, checked(project, to)?);
                if state(&from)?.as_ref() == Some(before) && ordinary(&to)?.is_none() {
                    return Ok(());
                }
                ensure!(
                    ordinary(&from)?.is_none() && state(&to)?.as_ref() == Some(before),
                    "Move paths changed before recovery"
                );
                fs::rename(to, from)?;
            }
            Self::CreateDirectory { path } => {
                let path = checked(project, path)?;
                if ordinary(&path)?.is_some() {
                    fs::remove_dir(path)?;
                }
            }
            Self::RemoveDirectory { path } => {
                let path = checked(project, path)?;
                if let Some(metadata) = ordinary(&path)? {
                    ensure!(
                        metadata.is_dir(),
                        "Removed directory was replaced by another object"
                    );
                } else {
                    fs::create_dir(path)?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn expected(&self) -> Vec<(&str, Expected)> {
        match self {
            Self::Replace { path, after, .. } => {
                vec![(path, Expected::Snapshot(Some(after.clone())))]
            }
            Self::Remove { path, .. } | Self::RemoveDirectory { path } => {
                vec![(path, Expected::Snapshot(None))]
            }
            Self::Move { from, to, before } => vec![
                (from, Expected::Snapshot(None)),
                (to, Expected::Snapshot(Some(before.clone()))),
            ],
            Self::CreateDirectory { path } => vec![(path, Expected::Directory)],
        }
    }
}
