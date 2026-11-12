//! Confined journal paths and streamed object fingerprints. Links are refused.

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub(crate) use crate::project_lock::{FORMAT, STORE, lock_directory, ordinary, private_directory};

pub(crate) fn valid_id(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok_and(|value| value.to_string() == id)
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
    #[cfg(windows)]
    {
        let length = file.metadata()?.len();
        hash.update(length.to_le_bytes());
        ensure!(
            hash_bytes(&mut file, hash)? == length,
            "Source changed while recording its state"
        );
        hash_streams(path, hash)?;
    }
    #[cfg(not(windows))]
    hash_bytes(&mut file, hash)?;
    Ok(())
}

fn hash_bytes(file: &mut File, hash: &mut Sha256) -> Result<u64> {
    let mut bytes = [0; 64 * 1024];
    let mut total = 0;
    loop {
        let count = file.read(&mut bytes)?;
        if count == 0 {
            break;
        }
        hash.update(&bytes[..count]);
        total += count as u64;
    }
    Ok(total)
}

#[cfg(windows)]
fn hash_streams(path: &Path, hash: &mut Sha256) -> Result<()> {
    use std::os::windows::ffi::OsStringExt;
    let streams = crate::project_lock::windows::alternate_streams(path)?;
    hash.update((streams.len() as u64).to_le_bytes());
    for (name, length) in streams {
        hash.update((name.len() as u64).to_le_bytes());
        for character in &name {
            hash.update(character.to_le_bytes());
        }
        hash.update(length.to_le_bytes());
        let mut stream_path = path.as_os_str().to_owned();
        stream_path.push(std::ffi::OsString::from_wide(&name));
        let mut stream = File::open(Path::new(&stream_path))?;
        ensure!(
            hash_bytes(&mut stream, hash)? == length,
            "Source stream changed while recording its state"
        );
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

fn hash_permissions(path: &Path, metadata: &std::fs::Metadata, hash: &mut Sha256) -> Result<()> {
    #[cfg(windows)]
    {
        let security = crate::project_lock::windows::fingerprint(path)?;
        hash.update((security.len() as u64).to_le_bytes());
        hash.update(security);
        hash.update([u8::from(metadata.permissions().readonly())]);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        hash.update(metadata.mode().to_le_bytes());
        hash.update(metadata.uid().to_le_bytes());
        hash.update(metadata.gid().to_le_bytes());
        #[cfg(target_os = "linux")]
        {
            let attributes = crate::project_lock::linux::attributes(&File::open(path)?)?;
            hash.update((attributes.len() as u64).to_le_bytes());
            for (name, bytes) in attributes {
                hash.update((name.as_bytes().len() as u64).to_le_bytes());
                hash.update(name.as_bytes());
                hash.update((bytes.len() as u64).to_le_bytes());
                hash.update(bytes);
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = path;
    }
    Ok(())
}

/// Directory attributes and named streams remain verifiable after children
/// have been removed by an interrupted cleanup.
pub(crate) fn directory_metadata_digest(path: &Path) -> Result<String> {
    let metadata = ordinary(path)?.ok_or_else(|| anyhow::anyhow!("Directory is missing"))?;
    ensure!(metadata.is_dir(), "Expected an ordinary directory");
    let mut hash = Sha256::new();
    hash_permissions(path, &metadata, &mut hash)?;
    #[cfg(windows)]
    hash_streams(path, &mut hash)?;
    Ok(digest(hash))
}

pub(crate) fn state(path: &Path) -> Result<Option<State>> {
    let Some(metadata) = ordinary(path)? else {
        return Ok(None);
    };
    let mut hash = Sha256::new();
    if metadata.is_file() {
        hash_permissions(path, &metadata, &mut hash)?;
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
        hash_permissions(entry.path(), &metadata, &mut hash)?;
        if metadata.is_file() {
            hash.update(metadata.len().to_le_bytes());
            hash_file(entry.path(), &mut hash)?;
        }
        #[cfg(windows)]
        if metadata.is_dir() {
            hash_streams(entry.path(), &mut hash)?;
        }
    }
    Ok(Some(State::Directory {
        digest: digest(hash),
    }))
}
