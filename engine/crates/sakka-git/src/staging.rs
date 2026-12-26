//! Exclude recovery metadata, media locks and unfinished uploads before staging, including stale
//! index entries.
//! Existing history is never rewritten and recovery artifacts stay on disk.

use anyhow::{Context, Result, ensure};
use git2::{Index, Repository};
use std::{fs, io::Write, path::Path};

const PRIVATE_DIRS: [&str; 3] = [".sakka-mutations", ".sakka-media-locks", ".sakka-receiving"];

pub(crate) fn protect(repo: &Repository) -> Result<()> {
    let rules = PRIVATE_DIRS.map(|dir| format!("/{dir}/"));
    for rule in &rules {
        repo.add_ignore_rule(rule)?;
    }
    let project = repo
        .workdir()
        .context("Recovery exclusion needs a working directory")?;
    let path = project.join(".gitignore");
    if let Ok(metadata) = fs::symlink_metadata(&path) {
        ensure!(
            metadata.is_file() && !metadata.file_type().is_symlink(),
            "Git ignore file is not an ordinary file"
        );
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                metadata.file_attributes() & 0x400 == 0,
                "Git ignore file is a reparse point"
            );
        }
    }
    let existing = match fs::read_to_string(&path) {
        Ok(existing) => existing,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.into()),
    };
    let mut missing = rules
        .iter()
        .filter(|rule| !existing.lines().any(|line| line.trim() == *rule))
        .peekable();
    if missing.peek().is_some() {
        let mut file = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)?;
        if !existing.is_empty() && !existing.ends_with('\n') {
            file.write_all(b"\n")?;
        }
        for rule in missing {
            writeln!(file, "{rule}")?;
        }
    }
    Ok(())
}

pub(crate) fn strip_private(index: &mut Index) -> Result<()> {
    let paths = index
        .iter()
        .filter(|entry| {
            entry.path.split(|b| *b == b'/').next().is_some_and(|part| {
                PRIVATE_DIRS
                    .iter()
                    .any(|dir| part.eq_ignore_ascii_case(dir.as_bytes()))
            })
        })
        .map(|entry| String::from_utf8(entry.path).context("Invalid recovery index path"))
        .collect::<Result<Vec<_>>>()?;
    for path in paths {
        index.remove_path(Path::new(&path))?;
    }
    Ok(())
}

pub(crate) fn write_tree(index: &mut Index) -> Result<git2::Oid> {
    strip_private(index)?;
    index.write()?;
    Ok(index.write_tree()?)
}
