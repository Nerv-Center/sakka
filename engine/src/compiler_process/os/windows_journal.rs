//! Durable intents for reclaiming only this application's abandoned worker
//! identities and grants. A private file lock distinguishes live owners.

use crate::compiler_process::{
    CompileError,
    os::{windows_lock::Lock, windows_profile::recover_profile},
};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Grant {
    pub path: PathBuf,
    pub identity: [u32; 3],
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Entry {
    Profile(String),
    Grant(Grant),
}

pub(super) struct Journal {
    file: Option<File>,
    path: PathBuf,
}

fn failed(error: impl std::fmt::Display) -> CompileError {
    CompileError::IsolationUnavailable(format!("Compiler recovery journal failed: {error}"))
}

/// The folder every Sakka process of this user shares, so a launch can
/// reclaim records left by any crashed owner.
pub(super) fn default_root() -> Result<PathBuf, CompileError> {
    let base =
        std::env::var_os("LOCALAPPDATA").ok_or_else(|| failed("LOCALAPPDATA unavailable"))?;
    Ok(PathBuf::from(base).join("Sakka/compiler-workers"))
}

fn directory(root: &Path) -> Result<PathBuf, CompileError> {
    std::fs::create_dir_all(root).map_err(failed)?;
    use std::os::windows::fs::MetadataExt;
    if std::fs::symlink_metadata(root)
        .map_err(failed)?
        .file_attributes()
        & 0x400
        != 0
    {
        return Err(failed("reparse journal directory"));
    }
    root.canonicalize().map_err(failed)
}

impl Journal {
    pub fn begin(root: &Path, name: &str) -> Result<Self, CompileError> {
        let _lock = Lock::acquire()?;
        Self::recover(root)?;
        let path = directory(root)?.join(format!("{name}.jsonl"));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(failed)?;
        fs2::FileExt::try_lock_exclusive(&file).map_err(failed)?;
        let mut journal = Self {
            file: Some(file),
            path,
        };
        journal.append(Entry::Profile(name.to_owned()))?;
        Ok(journal)
    }
    fn append(&mut self, entry: Entry) -> Result<(), CompileError> {
        let mut bytes = serde_json::to_vec(&entry).map_err(failed)?;
        bytes.push(b'\n');
        let file = self.file.as_mut().ok_or_else(|| failed("journal closed"))?;
        file.write_all(&bytes).map_err(failed)?;
        file.sync_all().map_err(failed)
    }
    pub fn grant(&mut self, grant: Grant) -> Result<(), CompileError> {
        self.append(Entry::Grant(grant))
    }
    pub fn complete(&mut self) -> Result<(), CompileError> {
        let _lock = Lock::acquire()?;
        drop(self.file.take());
        std::fs::remove_file(&self.path).map_err(failed)
    }
    pub fn recover(root: &Path) -> Result<(), CompileError> {
        let _lock = Lock::acquire()?;
        for (count, entry) in std::fs::read_dir(directory(root)?)
            .map_err(failed)?
            .enumerate()
        {
            if count > 4096 {
                return Err(failed("too many recovery records"));
            }
            let path = entry.map_err(failed)?.path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if !name.starts_with("Sakka.Compiler.") || !name.ends_with(".jsonl") {
                continue;
            }
            use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
            use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
            let mut file = OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&path)
                .map_err(failed)?;
            if file.metadata().map_err(failed)?.file_attributes() & 0x400 != 0 {
                return Err(failed("reparse recovery record"));
            }
            match fs2::FileExt::try_lock_exclusive(&file) {
                Ok(()) => {}
                Err(error)
                    if error.raw_os_error() == fs2::lock_contended_error().raw_os_error() =>
                {
                    continue;
                }
                Err(error) => return Err(failed(error)),
            }
            let mut bytes = Vec::new();
            (&mut file)
                .take(65537)
                .read_to_end(&mut bytes)
                .map_err(failed)?;
            if bytes.len() > 65536 {
                return Err(failed("oversized recovery record"));
            }
            // A partial last intent precedes the corresponding OS mutation and
            // can be discarded. Complete intents were flushed before mutation.
            let end = bytes
                .iter()
                .rposition(|byte| *byte == b'\n')
                .map_or(0, |index| index + 1);
            let mut profile = None;
            let mut grants = Vec::new();
            for line in bytes[..end]
                .split(|byte| *byte == b'\n')
                .filter(|line| !line.is_empty())
            {
                match serde_json::from_slice::<Entry>(line).map_err(failed)? {
                    Entry::Profile(name) if profile.is_none() && grants.is_empty() => {
                        profile = Some(name);
                    }
                    Entry::Grant(grant) if profile.is_some() => grants.push(grant),
                    _ => return Err(failed("invalid recovery record order")),
                }
            }
            if let Some(profile) = profile {
                let suffix = profile
                    .strip_prefix("Sakka.Compiler.")
                    .ok_or_else(|| failed("invalid profile name"))?;
                if suffix.len() != 32
                    || !suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
                    || name != format!("{profile}.jsonl")
                {
                    return Err(failed("invalid profile identity"));
                }
                recover_profile(&profile, &grants)?;
            }
            drop(file);
            std::fs::remove_file(path).map_err(failed)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_profile_creation_is_recoverable_and_live_owners_are_left_alone() {
        let name = format!("Sakka.Compiler.{:032x}", rand::random::<u128>());
        let root = default_root().unwrap();
        let journal = Journal::begin(&root, &name).unwrap();
        let path = journal.path.clone();
        assert!(Journal::recover(&root).is_ok());
        assert!(path.exists(), "A live journal owner must be left alone");
        drop(journal);
        let recovered = Journal::recover(&root);
        let removed = !path.exists();
        // Remove only this test's unfulfilled creation intent if recovery fails.
        if !removed {
            std::fs::remove_file(&path).unwrap();
        }
        assert!(
            recovered.is_ok(),
            "An intent may outlive failed profile creation: {recovered:?}"
        );
        assert!(removed);
    }
}
