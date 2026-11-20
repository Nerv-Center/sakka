//! Restartable garbage removal. Only listed, unchanged files are deleted;
//! missing entries are already removed and unknown contents are retained.

use crate::mutation_store::manifest::Manifest;
use crate::mutation_store::paths::{
    State, checked, directory_metadata_digest, ordinary, relative, state,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::path::Path;

pub(crate) const NAME: &str = "cleanup.jsonl";
const LIMIT: u64 = 16 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    version: u8,
    operation_id: String,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Kind {
    File { digest: String },
    Directory { digest: String },
}

fn file_digest(path: &Path) -> Result<String> {
    match state(path)? {
        Some(State::File { digest }) => Ok(digest),
        _ => anyhow::bail!("Cleanup file disappeared or changed type"),
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    path: String,
    state: Kind,
}

fn header(id: &str) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec(&Header {
        version: 1,
        operation_id: id.into(),
    })?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn read(path: &Path) -> Result<Vec<u8>> {
    ensure!(
        ordinary(path)?.is_some_and(|m| m.is_file() && m.len() <= LIMIT),
        "Invalid or oversized cleanup inventory"
    );
    let mut bytes = Vec::new();
    File::open(path)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= LIMIT,
        "Cleanup inventory exceeds limit"
    );
    Ok(bytes)
}

fn valid_entry(entry: &Entry, manifest: Option<&Manifest>) -> Result<()> {
    ensure!(
        relative(Path::new(&entry.path))? == entry.path,
        "Invalid cleanup path"
    );
    let root = entry
        .path
        .split('/')
        .next()
        .expect("split yields at least one piece");
    ensure!(
        crate::mutation_store::manifest::artifact_name(root)
            && manifest.is_none_or(|m| m.owns(root)),
        "Unowned cleanup artifact"
    );
    let (Kind::File { digest } | Kind::Directory { digest }) = &entry.state;
    ensure!(
        State::File {
            digest: digest.clone()
        }
        .valid(),
        "Invalid cleanup file digest"
    );
    Ok(())
}

fn parse(
    bytes: &[u8],
    id: &str,
    manifest: Option<&Manifest>,
    complete: bool,
) -> Result<Vec<Entry>> {
    let expected = header(id)?;
    if !bytes.starts_with(&expected) {
        ensure!(
            !complete && expected.starts_with(bytes),
            "Unrecognized cleanup inventory header"
        );
        return Ok(Vec::new());
    }
    let rest = &bytes[expected.len()..];
    let mut entries = Vec::new();
    for record in rest.split_inclusive(|byte| *byte == b'\n') {
        let ended = record.ends_with(b"\n");
        let record = if ended {
            &record[..record.len() - 1]
        } else {
            record
        };
        if !ended {
            ensure!(!complete, "Incomplete committed cleanup inventory");
            match serde_json::from_slice::<Entry>(record) {
                Ok(entry) => valid_entry(&entry, manifest)?,
                Err(error) => ensure!(
                    error.is_eof()
                        && (b"{\"path\":".starts_with(record) || record.starts_with(b"{\"path\":")),
                    "Malformed partial cleanup entry"
                ),
            }
            break;
        }
        let entry = serde_json::from_slice(record)?;
        valid_entry(&entry, manifest)?;
        entries.push(entry);
    }
    Ok(entries)
}

pub(crate) fn validate_empty_remnant(directory: &Path, id: &str) -> Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        ensure!(
            entry.file_name() == NAME,
            "Missing journal header with existing artifacts"
        );
        parse(&read(&entry.path())?, id, None, true)?;
    }
    let inventory = directory.join(NAME);
    if ordinary(&inventory)?.is_some() {
        fs::remove_file(inventory)?;
    }
    Ok(())
}

pub(crate) fn prepare(directory: &Path, id: &str, manifest: &Manifest) -> Result<String> {
    let path = directory.join(NAME);
    if ordinary(&path)?.is_some() {
        parse(&read(&path)?, id, Some(manifest), false)?;
    }
    let mut output = BufWriter::new(
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)?,
    );
    let bytes = header(id)?;
    output.write_all(&bytes)?;
    let mut written = bytes.len() as u64;
    for name in &manifest.artifacts {
        let root = directory.join(name);
        if ordinary(&root)?.is_none() {
            continue;
        }
        for entry in walkdir::WalkDir::new(&root)
            .follow_links(false)
            .contents_first(true)
            .sort_by_file_name()
        {
            let entry = entry?;
            let metadata = ordinary(entry.path())?
                .ok_or_else(|| anyhow::anyhow!("Artifact changed during cleanup preparation"))?;
            let kind = if metadata.is_dir() {
                Kind::Directory {
                    digest: directory_metadata_digest(entry.path())?,
                }
            } else {
                let digest = file_digest(entry.path())?;
                Kind::File { digest }
            };
            let entry = Entry {
                path: relative(entry.path().strip_prefix(directory)?)?,
                state: kind,
            };
            let mut bytes = serde_json::to_vec(&entry)?;
            bytes.push(b'\n');
            written += bytes.len() as u64;
            ensure!(written <= LIMIT, "Cleanup inventory metadata limit reached");
            output.write_all(&bytes)?;
        }
    }
    output.flush()?;
    output.get_ref().sync_all()?;
    drop(output);
    file_digest(&path)
}

pub(crate) fn finish(directory: &Path, id: &str, digest: &str, manifest: &Manifest) -> Result<()> {
    let inventory = directory.join(NAME);
    ensure!(
        state(&inventory)?
            == Some(State::File {
                digest: digest.into()
            }),
        "Cleanup inventory changed"
    );
    let entries = parse(&read(&inventory)?, id, Some(manifest), true)?;
    let by_path: HashMap<_, _> = entries
        .iter()
        .map(|entry| (entry.path.as_str(), &entry.state))
        .collect();
    ensure!(by_path.len() == entries.len(), "Repeated cleanup path");
    for name in &manifest.artifacts {
        let root = directory.join(name);
        if ordinary(&root)?.is_none() {
            continue;
        }
        for entry in walkdir::WalkDir::new(root).follow_links(false) {
            let entry = entry?;
            let path = relative(entry.path().strip_prefix(directory)?)?;
            ensure!(
                by_path.contains_key(path.as_str()),
                "Unrecorded artifact appeared during cleanup"
            );
        }
    }
    for entry in entries {
        let path = checked(directory, &entry.path)?;
        if ordinary(&path)?.is_none() {
            continue;
        }
        match entry.state {
            Kind::File { digest } => {
                ensure!(
                    state(&path)? == Some(State::File { digest }),
                    "Cleanup file changed unexpectedly"
                );
                fs::remove_file(path)?;
            }
            Kind::Directory { digest } => {
                ensure!(
                    ordinary(&path)?.is_some_and(|m| m.is_dir()),
                    "Cleanup directory changed type"
                );
                ensure!(
                    directory_metadata_digest(&path)? == digest,
                    "Cleanup directory changed unexpectedly"
                );
                fs::remove_dir(path)?;
            }
        }
    }
    // A remaining inventory without the main log is a terminal empty remnant,
    // validated by Manifest::load before it recreates an empty header.
    fs::remove_file(directory.join(crate::mutation_store::manifest::NAME))?;
    fs::remove_file(inventory)?;
    fs::remove_dir(directory)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cleanup_file_removed_during_inventory_returns_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("backup");
        fs::write(&file, b"original").unwrap();
        assert!(ordinary(&file).unwrap().unwrap().is_file());
        fs::remove_file(&file).unwrap();
        assert!(file_digest(&file).is_err());
    }
}
