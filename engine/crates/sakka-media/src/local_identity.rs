//! Keep local filesystem spellings identical to database media keys.
//! Existing ancestors must resolve inside the configured root with exact spelling;
//! missing leaves are permitted. Mutation workers recheck after creating parents.

use std::path::Path;

use anyhow::{Context, Result};

/// Check a local key without blocking the async worker; remote keys are unchanged.
pub async fn validate(backend: &dyn crate::MediaBackend, filename: &str) -> Result<()> {
    let Some(root) = backend.local_directory() else {
        return Ok(());
    };
    let root = root.to_owned();
    let filename = filename.to_owned();
    tokio::task::spawn_blocking(move || validate_blocking(&root, &filename)).await?
}

pub(crate) fn validate_blocking(root: &Path, filename: &str) -> Result<()> {
    let parts: Vec<_> = filename.split('/').collect();
    anyhow::ensure!(
        !filename.contains(['\\', ':', '\0'])
            && parts
                .iter()
                .all(|part| !part.is_empty() && *part != "." && *part != ".."),
        "invalid local media filename"
    );
    #[cfg(windows)]
    for part in &parts {
        let stem = part
            .split('.')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        anyhow::ensure!(
            !part.ends_with(['.', ' '])
                && !part.contains(['<', '>', '"', '|', '?', '*'])
                && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                && !(stem.len() == 4
                    && (stem.starts_with("COM") || stem.starts_with("LPT"))
                    && matches!(stem.as_bytes()[3], b'1'..=b'9')),
            "invalid local media filename"
        );
    }
    let canonical_root = match std::fs::canonicalize(root) {
        Ok(root) => root,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).context("cannot resolve media root"),
    };
    // Check the closest existing ancestor, including the leaf if it exists.
    // Comparing its actual spelling catches case aliases and Windows short names.
    for length in (1..=parts.len()).rev() {
        let prefix = parts[..length].join("/");
        match std::fs::canonicalize(root.join(&prefix)) {
            Ok(actual) => {
                let relative = actual
                    .strip_prefix(&canonical_root)
                    .context("local media path escapes its root")?;
                anyhow::ensure!(
                    relative
                        .to_str()
                        .map(|path| path.replace('\\', "/"))
                        .as_deref()
                        == Some(prefix.as_str()),
                    "local media filename is an alias"
                );
                return Ok(());
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).context("cannot resolve local media filename"),
        }
    }
    Ok(())
}

/// Whether `error`, from [`validate`], says that the file system has no file of
/// the name because it cannot store one, such as a name that is too long.
pub(crate) fn is_unstorable(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|error| error.kind() == std::io::ErrorKind::InvalidFilename)
}
