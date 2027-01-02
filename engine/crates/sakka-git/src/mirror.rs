//! Reconcile selected content paths in a codename mirror under its repository lock.

use anyhow::{Context, Result, ensure};
use std::ffi::OsStr;
use std::fs::{self, Metadata};
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

struct Replacement {
    target: PathBuf,
    prepared: Option<PathBuf>,
    backup: Option<PathBuf>,
}

pub(crate) fn mirror_files(project_dir: &Path, repo_path: &Path, changed: &[&str]) -> Result<()> {
    if changed.is_empty() {
        return Ok(());
    }
    let repo = repo_path.strip_prefix(project_dir)?;
    ensure!(
        repo.parent() == Some(Path::new(".repos")),
        "Expected a space mirror"
    );
    let root = checked_path(project_dir, repo)?;
    if let Some(info) = metadata(&root)? {
        ensure!(info.is_dir(), "Space mirror is not a directory");
    }
    let paths = changed
        .iter()
        .map(Path::new)
        .collect::<std::collections::BTreeSet<_>>();
    let mut selected: Vec<&Path> = Vec::new();
    for path in paths {
        let relative = path
            .strip_prefix("content")
            .context("Expected a content path")?;
        ensure!(
            relative.components().count() >= 2,
            "Expected a category or file"
        );
        for component in relative.components() {
            let Component::Normal(name) = component else {
                anyhow::bail!("Invalid mirror path {}", path.display());
            };
            check_name(name)?;
        }
        // A coalesced post edit may already be included in a category move.
        if selected
            .last()
            .is_some_and(|parent| path.starts_with(parent))
        {
            continue;
        }
        selected.push(path);
    }

    // An unrelated commit stages the whole mirror. Prepare every replacement
    // outside that tree before moving even the first old path out of it.
    let parent = project_dir.join(".repos");
    fs::create_dir_all(&parent)?;
    let staging = tempfile::tempdir_in(parent)?;
    let mut changes = Vec::new();
    for (index, path) in selected.into_iter().enumerate() {
        let source = checked_path(project_dir, path)?;
        let target = checked_path(&root, path.strip_prefix("content")?)?;
        let backup = if let Some(info) = metadata(&target)? {
            walk(&target, &info, None)?;
            Some(staging.path().join(format!("old-{index}")))
        } else {
            None
        };
        let prepared = if let Some(info) = metadata(&source)? {
            let temp = staging.path().join(format!("new-{index}"));
            walk(&source, &info, Some(&temp))?;
            Some(temp)
        } else {
            None
        };
        changes.push(Replacement {
            target,
            prepared,
            backup,
        });
    }
    install(&changes, staging)
}

fn install(changes: &[Replacement], staging: tempfile::TempDir) -> Result<()> {
    let mut applied = Vec::new();
    for change in changes {
        if let Err(error) = change.apply(&mut applied) {
            let mut failed = false;
            for (from, to) in applied.into_iter().rev() {
                if fs::rename(to, from).is_err() {
                    failed = true;
                }
            }
            if failed {
                let retained = staging.keep();
                return Err(error).with_context(|| {
                    format!(
                        "Could not roll back mirror changes, retained files in {}",
                        retained.display()
                    )
                });
            }
            return Err(error).context("Could not install mirror changes");
        }
    }
    Ok(())
}

#[test]
fn mirror_rolls_back_earlier_swaps_if_the_last_install_fails() {
    let root = tempfile::tempdir().unwrap();
    let staging = tempfile::tempdir_in(root.path()).unwrap();
    let changes = ["first", "last"].map(|name| {
        let target = root.path().join(name);
        fs::write(&target, name).unwrap();
        Replacement {
            target,
            prepared: Some(staging.path().join(name)),
            backup: Some(staging.path().join(format!("old-{name}"))),
        }
    });
    // The second prepared file disappeared after validation.
    fs::write(staging.path().join("first"), "changed").unwrap();
    assert!(install(&changes, staging).is_err());
    for name in ["first", "last"] {
        assert_eq!(fs::read_to_string(root.path().join(name)).unwrap(), name);
    }
}

impl Replacement {
    fn apply<'a>(&'a self, applied: &mut Vec<(&'a Path, &'a Path)>) -> std::io::Result<()> {
        if let Some(backup) = &self.backup {
            fs::rename(&self.target, backup)?;
            applied.push((&self.target, backup));
        }
        if let Some(prepared) = &self.prepared {
            if let Some(parent) = self.target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::rename(prepared, &self.target)?;
            applied.push((prepared, &self.target));
        }
        Ok(())
    }
}

fn checked_path(root: &Path, relative: &Path) -> Result<PathBuf> {
    let mut components = relative.components().peekable();
    ensure!(components.peek().is_some(), "Empty mirror path");
    let mut path = root.to_path_buf();
    while let Some(component) = components.next() {
        let Component::Normal(name) = component else {
            anyhow::bail!("Invalid mirror path {}", relative.display());
        };
        check_name(name)?;
        path.push(name);
        if components.peek().is_some()
            && let Some(metadata) = metadata(&path)?
        {
            ensure!(metadata.is_dir(), "{} is not a directory", path.display());
        }
    }
    Ok(path)
}

fn check_name(name: &OsStr) -> Result<()> {
    ensure!(
        !name.as_encoded_bytes().eq_ignore_ascii_case(b".git"),
        "Repository metadata is outside the mirror contents"
    );
    #[cfg(windows)]
    {
        let name = name.to_string_lossy();
        ensure!(
            sakka_content::identifier::is_file_name(&name),
            "Invalid Windows mirror path component {name}"
        );
    }
    Ok(())
}

fn metadata(path: &Path) -> Result<Option<Metadata>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error).with_context(|| format!("Could not inspect {}", path.display()));
        }
    };
    ensure!(
        !metadata.file_type().is_symlink() && (metadata.is_file() || metadata.is_dir()),
        "{} is neither an ordinary file nor a directory",
        path.display()
    );
    #[cfg(windows)]
    {
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "{} is a reparse point",
            path.display()
        );
        // Windows short names can resolve to repository metadata.
        let resolved = fs::canonicalize(path)
            .with_context(|| format!("Could not resolve {}", path.display()))?;
        if let Some(name) = resolved.file_name() {
            check_name(name)?;
        }
    }
    Ok(Some(metadata))
}

/// Validate ordinary entries. Copy only when preparing the replacement tree.
fn walk(path: &Path, info: &Metadata, copy_to: Option<&Path>) -> Result<()> {
    if info.is_dir() {
        if let Some(dir) = copy_to {
            fs::create_dir(dir)?;
        }
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let name = entry.file_name();
            check_name(&name)?;
            let child = entry.path();
            let info = metadata(&child)?.context("Mirror entry disappeared during capture")?;
            walk(&child, &info, copy_to.map(|dir| dir.join(name)).as_deref())?;
        }
    } else {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            ensure!(info.nlink() == 1, "Cannot mirror a hard-linked file");
        }
        #[cfg(windows)]
        ensure!(
            winapi_util::file::information(&fs::File::open(path)?)?.number_of_links() == 1,
            "Cannot mirror a hard-linked file"
        );
        if let Some(target) = copy_to {
            fs::copy(path, target)?;
        }
    }
    Ok(())
}
