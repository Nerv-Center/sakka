//! Confined journal paths and streamed object fingerprints. Links are refused.

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, Metadata};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub(crate) const STORE: &str = ".sakka-mutations";
const FORMAT: &[u8] = b"sakka-mutations-v1\n";

pub(crate) fn valid_id(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok_and(|value| value.to_string() == id)
}

pub(crate) fn ordinary(path: &Path) -> Result<Option<Metadata>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    ensure!(
        !metadata.file_type().is_symlink(),
        "Journal path is a symbolic link"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "Journal path is a reparse point"
        );
    }
    ensure!(
        metadata.is_file() || metadata.is_dir(),
        "Journal path is not an ordinary file or directory"
    );
    Ok(Some(metadata))
}

pub(crate) fn private_directory(path: &Path) -> Result<()> {
    if let Some(metadata) = ordinary(path)? {
        ensure!(
            metadata.is_dir(),
            "Journal metadata path is not a directory"
        );
        return Ok(());
    }
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    match builder.create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            ensure!(
                ordinary(path)?.is_some_and(|m| m.is_dir()),
                "Journal directory creation raced another object"
            );
        }
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

/// Create only the lock's parent; the caller initializes metadata under its gate.
pub(crate) fn lock_directory(project: &Path) -> Result<PathBuf> {
    let project = project.canonicalize()?;
    ensure!(
        ordinary(&project)?.is_some_and(|m| m.is_dir()),
        "Project is not a directory"
    );
    let root = project.join(STORE);
    private_directory(&root)?;
    Ok(root)
}

pub(crate) fn store(project: &Path) -> Result<PathBuf> {
    let root = lock_directory(project)?;
    let marker = root.join("format");
    match ordinary(&marker)? {
        Some(metadata) => {
            ensure!(
                metadata.is_file() && metadata.len() <= FORMAT.len() as u64,
                "Invalid journal format marker"
            );
            let bytes = fs::read(&marker)?;
            if bytes != FORMAT {
                ensure!(FORMAT.starts_with(&bytes), "Unrecognized journal format");
                // Initialization publishes this marker before any operation can
                // exist. A partial marker with later metadata is not ours to repair.
                for entry in fs::read_dir(&root)? {
                    let entry = entry?;
                    ensure!(
                        entry.file_name() == "format" || entry.file_name() == "writer.lock",
                        "Interrupted format marker has unexpected metadata"
                    );
                    ensure!(
                        ordinary(&entry.path())?.is_some_and(|m| m.is_file()),
                        "Invalid initialization metadata"
                    );
                }
                use std::io::Write;
                let mut file = fs::OpenOptions::new()
                    .write(true)
                    .truncate(true)
                    .open(&marker)?;
                file.write_all(FORMAT)?;
                file.sync_all()?;
            }
        }
        None => {
            for entry in fs::read_dir(&root)? {
                let entry = entry?;
                ensure!(
                    entry.file_name() == "writer.lock",
                    "Unrecognized contents in journal metadata directory"
                );
                ensure!(
                    ordinary(&entry.path())?.is_some_and(|m| m.is_file()),
                    "Invalid journal lock file"
                );
            }
            use std::io::Write;
            let mut marker = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(marker)?;
            marker.write_all(FORMAT)?;
            marker.sync_all()?;
        }
    }
    private_directory(&root.join("operations"))?;
    Ok(root)
}

/// Inspect initialization without publishing metadata under a shared reader.
/// No operation can exist before the complete format marker and operations dir.
pub(crate) fn existing_store(project: &Path) -> Result<Option<PathBuf>> {
    let root = project.join(STORE);
    let Some(metadata) = ordinary(&root)? else {
        return Ok(None);
    };
    ensure!(metadata.is_dir(), "Journal metadata is not a directory");
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        ensure!(
            matches!(
                entry.file_name().to_str(),
                Some("format" | "writer.lock" | "operations")
            ),
            "Unrecognized journal metadata entry"
        );
    }
    let marker = root.join("format");
    let bytes = if let Some(metadata) = ordinary(&marker)? {
        ensure!(
            metadata.is_file() && metadata.len() <= FORMAT.len() as u64,
            "Invalid journal format marker"
        );
        let bytes = fs::read(marker)?;
        ensure!(FORMAT.starts_with(&bytes), "Unrecognized journal format");
        Some(bytes)
    } else {
        None
    };
    match ordinary(&root.join("operations"))? {
        None => Ok(None),
        Some(metadata) => {
            ensure!(
                metadata.is_dir() && bytes.as_deref() == Some(FORMAT),
                "Uninitialized operations directory"
            );
            Ok(Some(root))
        }
    }
}

pub(crate) fn relative(path: &Path) -> Result<String> {
    let mut parts = Vec::new();
    for component in path.components() {
        let Component::Normal(value) = component else {
            anyhow::bail!("Filesystem action requires a confined relative path");
        };
        let value = value
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("Non-Unicode journal path"))?;
        ensure!(
            !value.contains(['\\', ':', '\0']) && value.len() <= 255,
            "Invalid journal path component"
        );
        parts.push(value);
    }
    ensure!(
        !parts.is_empty() && !parts[0].eq_ignore_ascii_case(STORE),
        "Reserved journal path"
    );
    let value = parts.join("/");
    ensure!(value.len() <= 4096, "Filesystem action path is too long");
    Ok(value)
}

pub(crate) fn checked(project: &Path, relative_path: &str) -> Result<PathBuf> {
    ensure!(
        relative(Path::new(relative_path))? == relative_path,
        "Noncanonical journal path"
    );
    let mut path = project.to_owned();
    for component in relative_path.split('/') {
        path.push(component);
        ordinary(&path)?;
    }
    Ok(path)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum State {
    File { digest: String },
    Directory { digest: String },
}

impl State {
    pub(crate) fn directory(&self) -> bool {
        matches!(self, Self::Directory { .. })
    }

    pub(crate) fn valid(&self) -> bool {
        let (Self::File { digest } | Self::Directory { digest }) = self;
        digest.len() == 64
            && digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }
}

fn hash_file(path: &Path, hash: &mut Sha256) -> Result<()> {
    ensure!(
        ordinary(path)?.is_some_and(|m| m.is_file()),
        "Expected an ordinary file"
    );
    let mut file = File::open(path)?;
    let mut bytes = [0; 64 * 1024];
    loop {
        let count = file.read(&mut bytes)?;
        if count == 0 {
            break;
        }
        hash.update(&bytes[..count]);
    }
    Ok(())
}

fn digest(hash: Sha256) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    hash.finalize()
        .iter()
        .flat_map(|byte| {
            [
                HEX[(byte >> 4) as usize] as char,
                HEX[(byte & 15) as usize] as char,
            ]
        })
        .collect()
}

pub(crate) fn state(path: &Path) -> Result<Option<State>> {
    let Some(metadata) = ordinary(path)? else {
        return Ok(None);
    };
    let mut hash = Sha256::new();
    if metadata.is_file() {
        hash_file(path, &mut hash)?;
        return Ok(Some(State::File {
            digest: digest(hash),
        }));
    }
    let mut entries = walkdir::WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort_by(|a, b| a.path().cmp(b.path()));
    for entry in entries {
        let metadata = ordinary(entry.path())?
            .ok_or_else(|| anyhow::anyhow!("Tree changed while recording filesystem action"))?;
        let name = entry
            .path()
            .strip_prefix(path)?
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("Non-Unicode tree entry"))?;
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name.as_bytes());
        hash.update([u8::from(metadata.is_file())]);
        if metadata.is_file() {
            hash.update(metadata.len().to_le_bytes());
            hash_file(entry.path(), &mut hash)?;
        }
    }
    Ok(Some(State::Directory {
        digest: digest(hash),
    }))
}
