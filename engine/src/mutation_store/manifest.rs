//! Bounded append-only metadata. An incomplete last record precedes any action
//! it could have authorized, so recovery can discard it before appending.

use crate::mutation_store::actions::Action;
use crate::mutation_store::cleanup;
use crate::mutation_store::paths::{State, ordinary, relative, valid_id};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;

const LIMIT: u64 = 4 * 1024 * 1024;
const ACTION_LIMIT: usize = 16_384;
const ARTIFACT_LIMIT: usize = 65_536;
pub(crate) const NAME: &str = "manifest.jsonl";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Resolution {
    Committed,
    Aborted,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "record", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Record {
    Header { version: u8, operation_id: String },
    Artifact { name: String },
    Action { action: Action },
    Resolution { outcome: Resolution },
    Undone { count: usize },
    Cleanup { digest: String },
}

pub(crate) struct Manifest {
    pub(crate) artifacts: Vec<String>,
    pub(crate) actions: Vec<Action>,
    pub(crate) resolution: Option<Resolution>,
    pub(crate) undone: usize,
    pub(crate) cleanup: Option<String>,
    owned: HashSet<String>,
    used: HashSet<String>,
}

pub(crate) fn artifact_name(name: &str) -> bool {
    name.strip_prefix("artifact-").is_some_and(valid_id)
}

fn encoded(record: &Record) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec(record)?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub(crate) fn move_metadata_bound(from: &str, to: &str) -> u64 {
    encoded(&Record::Action {
        action: Action::Move {
            from: from.into(),
            to: to.into(),
            before: State::File {
                digest: "0".repeat(64),
            },
        },
    })
    .map(|bytes| bytes.len() as u64 + 128)
    .unwrap_or(u64::MAX)
}

/// The most metadata a journaled removal of `path` can append: the record of
/// its backup name and the removal itself.
pub(crate) fn remove_metadata_bound(path: &str) -> u64 {
    let backup = format!("artifact-{}", uuid::Uuid::nil());
    let artifact = encoded(&Record::Artifact {
        name: backup.clone(),
    });
    let removal = encoded(&Record::Action {
        action: Action::Remove {
            path: path.into(),
            before: State::File {
                digest: "0".repeat(64),
            },
            backup,
        },
    });
    match (artifact, removal) {
        (Ok(artifact), Ok(removal)) => (artifact.len() + removal.len()) as u64 + 128,
        _ => u64::MAX,
    }
}

impl Manifest {
    fn empty() -> Self {
        Self {
            artifacts: Vec::new(),
            actions: Vec::new(),
            resolution: None,
            undone: 0,
            cleanup: None,
            owned: HashSet::new(),
            used: HashSet::new(),
        }
    }

    pub(crate) fn create(path: &Path, id: &str) -> Result<(Self, u64)> {
        let bytes = encoded(&Record::Header {
            version: 1,
            operation_id: id.into(),
        })?;
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        Ok((Self::empty(), bytes.len() as u64))
    }

    pub(crate) fn load(directory: &Path, id: &str) -> Result<Self> {
        let path = directory.join(NAME);
        let Some(metadata) = ordinary(&path)? else {
            cleanup::validate_empty_remnant(directory, id)?;
            return Ok(Self::create(&path, id)?.0);
        };
        ensure!(
            metadata.is_file() && metadata.len() <= LIMIT,
            "Oversized or invalid filesystem manifest"
        );
        let mut bytes = Vec::new();
        File::open(&path)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= LIMIT, "Oversized filesystem manifest");
        let end = bytes
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |index| index + 1);
        if end == 0 {
            let header = encoded(&Record::Header {
                version: 1,
                operation_id: id.into(),
            })?;
            ensure!(
                header.starts_with(&bytes),
                "Unrecognized interrupted journal header"
            );
            let mut file = OpenOptions::new().write(true).truncate(true).open(&path)?;
            file.write_all(&header)?;
            file.sync_all()?;
            return Ok(Self::empty());
        }
        let mut records = bytes[..end - 1].split(|byte| *byte == b'\n');
        let header: Record =
            serde_json::from_slice(records.next().expect("split yields at least one record"))?;
        ensure!(
            matches!(header, Record::Header { version: 1, operation_id } if operation_id == id),
            "Unrecognized filesystem journal header"
        );
        let mut manifest = Self::empty();
        for record in records {
            let record = serde_json::from_slice(record)?;
            manifest.validate(&record)?;
            manifest.push(record);
        }
        if end != bytes.len() {
            let partial = &bytes[end..];
            let known = [
                b"{\"record\":\"artifact\",".as_slice(),
                b"{\"record\":\"action\",",
                b"{\"record\":\"resolution\",",
                b"{\"record\":\"undone\",",
                b"{\"record\":\"cleanup\",",
            ];
            ensure!(
                known
                    .iter()
                    .any(|prefix| prefix.starts_with(partial) || partial.starts_with(prefix)),
                "Unrecognized incomplete journal record"
            );
            match serde_json::from_slice::<Record>(partial) {
                Ok(record) => manifest.validate(&record)?,
                Err(error) => ensure!(error.is_eof(), "Malformed incomplete journal record"),
            }
            let file = OpenOptions::new().write(true).open(&path)?;
            file.set_len(end as u64)?;
            file.sync_all()?;
        }
        Ok(manifest)
    }

    fn validate(&self, record: &Record) -> Result<()> {
        match record {
            Record::Header { .. } => anyhow::bail!("Repeated journal header"),
            Record::Artifact { name } => {
                ensure!(
                    self.resolution.is_none() && self.artifacts.len() < ARTIFACT_LIMIT,
                    "Journal no longer accepts artifacts"
                );
                ensure!(
                    artifact_name(name) && !self.owned.contains(name),
                    "Invalid or repeated journal artifact"
                );
            }
            Record::Action { action } => {
                ensure!(
                    self.resolution.is_none()
                        && self.actions.len() < ACTION_LIMIT
                        && action.valid_states(),
                    "Invalid filesystem action"
                );
                for path in action.paths() {
                    ensure!(
                        relative(Path::new(path))? == path,
                        "Invalid filesystem action path"
                    );
                }
                let names = action.artifacts();
                let unique: HashSet<_> = names.iter().copied().collect();
                ensure!(
                    unique.len() == names.len()
                        && names.iter().all(|name| self.owned.contains(*name)),
                    "Unowned or repeated filesystem action artifact"
                );
                ensure!(
                    !unique.iter().any(|name| self.used.contains(*name)),
                    "Journal artifact already used by another action"
                );
            }
            Record::Resolution { outcome } => ensure!(
                self.resolution.is_none_or(|old| old == *outcome),
                "Contradictory filesystem outcome"
            ),
            Record::Undone { count } => ensure!(
                self.resolution == Some(Resolution::Aborted)
                    && self.cleanup.is_none()
                    && *count == self.undone + 1
                    && *count <= self.actions.len(),
                "Invalid filesystem undo progress"
            ),
            Record::Cleanup { digest } => {
                ensure!(
                    self.resolution.is_some()
                        && (self.resolution != Some(Resolution::Aborted)
                            || self.undone == self.actions.len()),
                    "Cleanup precedes filesystem resolution"
                );
                ensure!(
                    self.cleanup.as_ref().is_none_or(|old| old == digest)
                        && crate::mutation_store::paths::State::File {
                            digest: digest.clone()
                        }
                        .valid(),
                    "Invalid cleanup record"
                );
            }
        }
        Ok(())
    }

    fn push(&mut self, record: Record) {
        match record {
            Record::Artifact { name } => {
                self.owned.insert(name.clone());
                self.artifacts.push(name);
            }
            Record::Action { action } => {
                for name in action.artifacts() {
                    self.used.insert(name.into());
                }
                self.actions.push(action);
            }
            Record::Resolution { outcome } => self.resolution = Some(outcome),
            Record::Undone { count } => self.undone = count,
            Record::Cleanup { digest } => self.cleanup = Some(digest),
            Record::Header { .. } => unreachable!(),
        }
    }

    pub(crate) fn owns(&self, name: &str) -> bool {
        self.owned.contains(name)
    }

    pub(crate) fn append(&mut self, path: &Path, record: Record) -> Result<u64> {
        self.validate(&record)?;
        let bytes = encoded(&record)?;
        let length = ordinary(path)?
            .filter(|m| m.is_file())
            .ok_or_else(|| anyhow::anyhow!("Journal metadata is missing"))?
            .len();
        let recovery_margin = if matches!(record, Record::Artifact { .. } | Record::Action { .. }) {
            512 + (self.actions.len() as u64 + 1) * 128
        } else {
            0
        };
        ensure!(
            length + bytes.len() as u64 + recovery_margin <= LIMIT,
            "Filesystem journal metadata limit reached"
        );
        let mut file = OpenOptions::new().append(true).open(path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        self.push(record);
        Ok(bytes.len() as u64)
    }
}
