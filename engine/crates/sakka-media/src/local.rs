//! Filesystem media storage with serialized async mutation workers.
//! Stores originals, variants and a best-effort checksum manifest; callers authorize access.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result};
use async_trait::async_trait;
use sha2::{Digest, Sha256};

use super::{
    MediaBackend, MediaEntry, OutputAccess, UploadNewError, VariantEvictionReport, is_meta_path,
    is_scoped_path, is_variant_path,
};

#[derive(Debug, serde::Serialize, serde::Deserialize, Default)]
struct Manifest {
    files: HashMap<String, String>,
}

/// A variant file discovered on disk, for the variant-cache eviction pass.
struct VariantFileInfo {
    /// `/`-separated path relative to the media root — the `is_variant_path`
    /// input and the `.manifest.json` key.
    rel: String,
    /// Absolute path on disk.
    full: PathBuf,
    size: u64,
    mtime: SystemTime,
}

/// Recursively collect every VARIANT file under `dir` (a file whose
/// `/`-joined relative path satisfies [`is_variant_path`]). `prefix` is the
/// relative path of `dir` from the media root (`""` at the root).
///
/// Non-variant files — originals, `_meta/…`, `.manifest.json` — fail
/// `is_variant_path` and are never collected, so they can never be selected
/// for eviction. Symlinks are skipped (never followed, never deleted), so the
/// walk cannot escape the media root and cannot delete through a link.
fn collect_variant_files(dir: &Path, prefix: &str, out: &mut Vec<VariantFileInfo>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let rel = if prefix.is_empty() {
            name.to_string()
        } else {
            format!("{prefix}/{name}")
        };
        if ft.is_dir() {
            collect_variant_files(&entry.path(), &rel, out);
        } else if ft.is_file() {
            if !is_variant_path(&rel) {
                continue; // originals / meta / manifest are never eviction candidates
            }
            let Ok(md) = entry.metadata() else { continue };
            let mtime = md.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            out.push(VariantFileInfo {
                rel,
                full: entry.path(),
                size: md.len(),
                mtime,
            });
        }
        // symlinks / other types: intentionally skipped
    }
}

#[derive(Clone)]
pub struct LocalBackend {
    media_dir: PathBuf,
    // Admit before owning source bytes. Serialize all async storage mutations
    // so their manifest read/modify/write operations cannot lose updates.
    write_semaphore: std::sync::Arc<tokio::sync::Semaphore>,
}

impl LocalBackend {
    pub fn new(project_dir: &Path) -> Self {
        Self {
            media_dir: project_dir.join("media"),
            write_semaphore: std::sync::Arc::new(tokio::sync::Semaphore::new(1)),
        }
    }

    fn manifest_path(&self) -> PathBuf {
        self.media_dir.join(".manifest.json")
    }

    fn load_manifest(&self) -> Manifest {
        let path = self.manifest_path();
        if let Ok(content) = std::fs::read_to_string(&path) {
            serde_json::from_str(&content).unwrap_or_default()
        } else {
            Manifest::default()
        }
    }

    fn save_manifest(&self, manifest: &Manifest) -> Result<()> {
        let content = serde_json::to_string_pretty(manifest)?;
        std::fs::write(self.manifest_path(), content).context("Failed to write manifest")?;
        Ok(())
    }

    /// Recursively collect media entries from a directory.
    /// `prefix` is the relative path from the media root (empty for top-level).
    fn collect_entries(
        &self,
        dir: &Path,
        prefix: &str,
        entries: &mut Vec<MediaEntry>,
    ) -> Result<()> {
        for dir_entry in std::fs::read_dir(dir)? {
            let dir_entry = dir_entry?;
            let path = dir_entry.path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();

            // Skip hidden files/dirs (manifest, temp files)
            if name.starts_with('.') {
                continue;
            }

            if path.is_dir() {
                // Recurse into _meta/ subtree (arbitrary depth) and
                // space-scoped directories (one level only).
                let should_recurse = if prefix.is_empty() {
                    // Top-level dir: recurse into _meta/ and valid space slugs
                    name == "_meta"
                        || (!name.starts_with('_')
                            && !name.starts_with('.')
                            && name
                                .chars()
                                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                } else if prefix.starts_with("_meta") {
                    // Inside _meta/: recurse deeper
                    true
                } else {
                    // Inside a space dir: don't recurse further (flat per-space)
                    false
                };

                if should_recurse {
                    let sub_prefix = if prefix.is_empty() {
                        name.clone()
                    } else {
                        format!("{}/{}", prefix, name)
                    };
                    self.collect_entries(&path, &sub_prefix, entries)?;
                }
                continue;
            }

            if !path.is_file() {
                continue;
            }

            let relative = if prefix.is_empty() {
                name
            } else {
                format!("{}/{}", prefix, name)
            };
            let size = path.metadata().map(|m| m.len()).unwrap_or(0);

            entries.push(MediaEntry {
                url: format!("/media/{}", relative),
                name: relative,
                size,
            });
        }
        Ok(())
    }

    fn sha256_hex(data: &[u8]) -> String {
        let hash = Sha256::digest(data);
        hash.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn upload_new_blocking(
        &self,
        filename: &str,
        data: &[u8],
    ) -> std::result::Result<MediaEntry, UploadNewError> {
        let safe_name =
            if is_meta_path(filename) || is_scoped_path(filename) || is_variant_path(filename) {
                filename.to_string()
            } else {
                let name = filename.replace(['/', '\\'], "_");
                if name.is_empty() || name.starts_with('.') {
                    return Err(UploadNewError::Rejected(anyhow::anyhow!(
                        "Invalid filename: '{}'",
                        filename
                    )));
                }
                name
            };

        crate::local_identity::validate_blocking(&self.media_dir, &safe_name)
            .map_err(UploadNewError::Rejected)?;

        std::fs::create_dir_all(&self.media_dir)
            .context("Failed to create media directory")
            .map_err(UploadNewError::Rejected)?;

        let dest = self.media_dir.join(&safe_name);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create directory {}", parent.display()))
                .map_err(UploadNewError::Rejected)?;
        }

        // Publication refuses existing destinations atomically on every OS.
        crate::local_identity::validate_blocking(&self.media_dir, &safe_name)
            .map_err(UploadNewError::Rejected)?;
        let mut temporary = tempfile::Builder::new()
            .prefix(".tmp-")
            .tempfile_in(
                verbatim(&self.media_dir)
                    .map_err(|error| UploadNewError::Rejected(error.into()))?,
            )
            .map_err(|error| UploadNewError::Rejected(error.into()))?;
        temporary
            .write_all(data)
            .map_err(|error| UploadNewError::Rejected(error.into()))?;
        let dest = verbatim(&dest).map_err(|error| UploadNewError::Rejected(error.into()))?;
        let _published = temporary.persist_noclobber(&dest).map_err(|error| {
            if error.error.kind() == std::io::ErrorKind::AlreadyExists {
                UploadNewError::Conflict
            } else {
                UploadNewError::Rejected(error.error.into())
            }
        })?;

        let hash = Self::sha256_hex(data);
        let mut manifest = self.load_manifest();
        manifest.files.insert(safe_name.clone(), hash);
        if let Err(error) = self.save_manifest(&manifest) {
            eprintln!("media manifest update failed for {safe_name}: {error}");
        }

        Ok(MediaEntry {
            url: format!("/media/{}", safe_name),
            name: safe_name,
            size: data.len() as u64,
        })
    }

    fn delete_blocking(&self, filename: &str) -> Result<()> {
        match crate::local_identity::validate_blocking(&self.media_dir, filename) {
            // The versions of a file have longer names than the file.
            Err(error) if crate::local_identity::is_unstorable(&error) => return Ok(()),
            checked => checked?,
        }
        let is_structured =
            is_meta_path(filename) || is_scoped_path(filename) || is_variant_path(filename);
        if !is_structured
            && (filename.is_empty()
                || filename.starts_with('.')
                || filename.contains('/')
                || filename.contains('\\')
                || filename.contains('\0')
                || filename == "..")
        {
            anyhow::bail!("Invalid filename: '{}'", filename);
        }

        let path = self.media_dir.join(filename);

        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => {
                return Err(error).with_context(|| format!("Failed to delete {}", path.display()));
            }
        }

        // Update manifest
        let mut manifest = self.load_manifest();
        manifest.files.remove(filename);
        self.save_manifest(&manifest)?;

        Ok(())
    }

    /// The paths of a rename whose names are valid and whose source exists.
    fn rename_paths(&self, from: &str, to: &str) -> Result<(PathBuf, PathBuf)> {
        // The server stores no file under a name that is too long or invalid,
        // and does not look for one that was put there another way.
        let absent = || crate::missing(format!("Source file not found: {from}"));
        match crate::local_identity::validate_blocking(&self.media_dir, from) {
            Err(error) if crate::local_identity::is_unstorable(&error) => return Err(absent()),
            checked => checked?,
        }
        crate::local_identity::validate_blocking(&self.media_dir, to)?;
        // Validate source path
        let from_valid = is_meta_path(from)
            || is_scoped_path(from)
            || (!from.is_empty()
                && !from.starts_with('.')
                && !from.contains('/')
                && !from.contains('\\')
                && !from.contains('\0')
                && from != "..");

        // Validate destination path
        let to_valid = is_meta_path(to)
            || is_scoped_path(to)
            || (!to.is_empty()
                && !to.starts_with('.')
                && !to.contains('/')
                && !to.contains('\\')
                && !to.contains('\0')
                && to != "..");
        if !to_valid {
            anyhow::bail!("Invalid destination filename: '{}'", to);
        }

        let src = self.media_dir.join(from);
        if !from_valid || !src.is_file() {
            return Err(absent());
        }

        Ok((src, self.media_dir.join(to)))
    }

    fn rename_blocking(&self, from: &str, to: &str) -> Result<MediaEntry> {
        let rejected = |error| UploadNewError::with_text(UploadNewError::Rejected, error);
        let (src, dest) = self.rename_paths(from, to).map_err(rejected)?;
        if dest.exists() {
            return Err(anyhow::Error::from(UploadNewError::Conflict)
                .context(format!("Destination already exists: '{to}'")));
        }

        // Create parent directory for destination
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create directory {}", parent.display()))
                .map_err(rejected)?;
        }

        crate::local_identity::validate_blocking(&self.media_dir, to).map_err(rejected)?;
        if let Err(error) = std::fs::rename(&src, &dest) {
            let error = anyhow::Error::from(error).context(format!(
                "Failed to rename {} to {}",
                src.display(),
                dest.display()
            ));
            let unmoved = src.is_file() && !dest.exists();
            return Err(if unmoved {
                rejected(error)
            } else {
                UploadNewError::with_text(UploadNewError::Unknown, error)
            });
        }

        // Update manifest
        let mut manifest = self.load_manifest();
        if let Some(hash) = manifest.files.remove(from) {
            manifest.files.insert(to.to_string(), hash);
        }
        self.save_manifest(&manifest)
            .map_err(|error| UploadNewError::with_text(UploadNewError::Unknown, error))?;

        let size = dest.metadata().map(|m| m.len()).unwrap_or(0);
        Ok(MediaEntry {
            url: format!("/media/{}", to),
            name: to.to_string(),
            size,
        })
    }

    /// Synchronous core of variant-cache eviction. See
    /// [`MediaBackend::enforce_variant_budget`] for semantics. Kept as a
    /// blocking inherent method so synchronous maintenance and tests can run
    /// without a Tokio runtime. Direct callers must serialize it with other
    /// storage mutations; the async trait method acquires the shared gate.
    pub fn enforce_variant_budget_blocking(&self, max_bytes: u64) -> Result<VariantEvictionReport> {
        // 0 == unlimited: never evict. Keeps existing installs (no ceiling set)
        // behaving exactly as before — they never suddenly start deleting.
        if max_bytes == 0 || !self.media_dir.exists() {
            return Ok(VariantEvictionReport::default());
        }

        let mut variants = Vec::new();
        collect_variant_files(&self.media_dir, "", &mut variants);

        let total_before: u64 = variants.iter().map(|v| v.size).sum();
        // Under the high-water mark → nothing to do (the common case).
        if total_before <= max_bytes {
            return Ok(VariantEvictionReport {
                total_before,
                evicted_files: 0,
                evicted_bytes: 0,
            });
        }

        // Low-water = 90% of the ceiling. Evicting down to it (not merely to the
        // ceiling) frees a batch so subsequent writes don't re-trigger eviction
        // on every single PUT. `/ 10 * 9` avoids overflow for very large limits.
        let low_water = max_bytes / 10 * 9;

        // Oldest first (mtime ascending). The `rel` tiebreak keeps eviction
        // order deterministic when two files share an mtime.
        variants.sort_by(|a, b| a.mtime.cmp(&b.mtime).then_with(|| a.rel.cmp(&b.rel)));

        let mut running = total_before;
        let mut evicted_files = 0u64;
        let mut evicted_bytes = 0u64;
        let mut evicted_keys: Vec<String> = Vec::new();
        for v in &variants {
            if running <= low_water {
                break;
            }
            // SAFETY: only ever delete a verified variant path. Collection
            // already filtered on `is_variant_path`; re-assert here as
            // defense-in-depth, because a wrong deletion would destroy a user's
            // original upload — never acceptable.
            debug_assert!(
                is_variant_path(&v.rel),
                "eviction candidate must be a variant path: {}",
                v.rel
            );
            if !is_variant_path(&v.rel) {
                continue;
            }
            match std::fs::remove_file(&v.full) {
                Ok(()) => {
                    running -= v.size;
                    evicted_files += 1;
                    evicted_bytes += v.size;
                    evicted_keys.push(v.rel.clone());
                }
                // Best-effort: a vanished/locked variant must not abort the
                // sweep. Skip it (don't count it as freed) and continue.
                Err(_) => continue,
            }
        }

        // Prune the manifest once (not per-file) so evicted variants don't
        // linger as orphan entries — mirrors what `delete` does. The manifest
        // is legacy/best-effort, so a save failure doesn't fail the eviction.
        if !evicted_keys.is_empty() {
            let mut manifest = self.load_manifest();
            for k in &evicted_keys {
                manifest.files.remove(k);
            }
            let _ = self.save_manifest(&manifest);
        }

        Ok(VariantEvictionReport {
            total_before,
            evicted_files,
            evicted_bytes,
        })
    }
}

#[async_trait]
impl MediaBackend for LocalBackend {
    fn local_directory(&self) -> Option<&Path> {
        Some(&self.media_dir)
    }

    async fn free_space(&self) -> Option<u64> {
        let dir = self.media_dir.clone();
        let result = tokio::task::spawn_blocking(move || {
            let mut probe = dir.as_path();
            loop {
                match std::fs::metadata(probe) {
                    Ok(metadata) => {
                        if !metadata.is_dir() {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::NotADirectory,
                                "media path is not a directory",
                            ));
                        }
                        return fs2::available_space(probe);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        let Some(parent) = probe.parent() else {
                            return Err(error);
                        };
                        if parent == probe {
                            return Err(error);
                        }
                        probe = parent;
                    }
                    Err(error) => return Err(error),
                }
            }
        })
        .await
        .map_err(std::io::Error::other)
        .and_then(|result| result);
        match result {
            Ok(free_space) => Some(free_space),
            Err(error) => {
                tracing::warn!(
                    directory = %self.media_dir.display(),
                    %error,
                    "could not read free space for the media directory"
                );
                None
            }
        }
    }

    async fn get(&self, filename: &str) -> Result<Vec<u8>> {
        let not_found = || crate::missing(format!("File not found: {filename}"));
        match crate::local_identity::validate(self, filename).await {
            // The versions of a file have longer names than the file.
            Err(error) if crate::local_identity::is_unstorable(&error) => return Err(not_found()),
            checked => checked?,
        }
        let is_structured =
            is_meta_path(filename) || is_scoped_path(filename) || is_variant_path(filename);
        if !is_structured
            && (filename.is_empty()
                || filename.starts_with('.')
                || filename.contains('/')
                || filename.contains('\\')
                || filename.contains('\0')
                || filename == "..")
        {
            anyhow::bail!("Invalid filename: '{}'", filename);
        }

        let path = self.media_dir.join(filename);
        let is_file = match tokio::fs::metadata(&path).await {
            Ok(meta) => meta.is_file(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => {
                return Err(error).with_context(|| format!("Failed to read {}", path.display()));
            }
        };
        if !is_file {
            return Err(not_found());
        }

        tokio::fs::read(&path)
            .await
            .with_context(|| format!("Failed to read {}", path.display()))
    }

    async fn output_access(&self, filename: &str, _expiry_secs: u32) -> Result<OutputAccess> {
        crate::local_identity::validate(self, filename).await?;
        anyhow::ensure!(is_variant_path(filename), "not an encoded variant");
        let root = tokio::fs::canonicalize(&self.media_dir).await?;
        let path = tokio::fs::canonicalize(self.media_dir.join(filename)).await?;
        anyhow::ensure!(path.starts_with(&root), "variant escapes media directory");
        anyhow::ensure!(
            tokio::fs::metadata(&path).await?.is_file(),
            "variant is not a file"
        );
        Ok(OutputAccess::LocalFile(path))
    }

    async fn upload(&self, filename: &str, data: &[u8], _content_type: &str) -> Result<MediaEntry> {
        self.upload_new(filename, data, _content_type)
            .await
            .map_err(Into::into)
    }

    async fn upload_new(
        &self,
        filename: &str,
        data: &[u8],
        _content_type: &str,
    ) -> std::result::Result<MediaEntry, UploadNewError> {
        let permit = self
            .write_semaphore
            .clone()
            .acquire_owned()
            .await
            .map_err(|error| UploadNewError::Rejected(error.into()))?;
        let backend = self.clone();
        let filename = filename.to_owned();
        let data = data.to_vec();
        tokio::task::spawn_blocking(move || {
            // Cancellation cannot release admission while owned bytes or
            // synchronous filesystem work remain in the blocking pool.
            let _permit = permit;
            backend.upload_new_blocking(&filename, &data)
        })
        .await
        .map_err(|error| UploadNewError::Unknown(error.into()))?
    }

    async fn delete(&self, filename: &str) -> Result<()> {
        let permit = self.write_semaphore.clone().acquire_owned().await?;
        let backend = self.clone();
        let filename = filename.to_owned();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            backend.delete_blocking(&filename)
        })
        .await?
    }

    async fn list(&self) -> Result<Vec<MediaEntry>> {
        // A walk of every folder under the media directory, so it takes time
        // in proportion to the files stored: off the async runtime.
        let backend = self.clone();
        tokio::task::spawn_blocking(move || {
            let mut entries = Vec::new();
            if !backend.media_dir.exists() {
                return Ok(entries);
            }
            backend.collect_entries(&backend.media_dir, "", &mut entries)?;
            entries.sort_by(|a, b| a.name.cmp(&b.name));
            Ok(entries)
        })
        .await?
    }

    async fn rename(&self, from: &str, to: &str) -> Result<MediaEntry> {
        let permit = self.write_semaphore.clone().acquire_owned().await?;
        let backend = self.clone();
        let from = from.to_owned();
        let to = to.to_owned();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            backend.rename_blocking(&from, &to)
        })
        .await?
    }

    async fn enforce_variant_budget(&self, max_bytes: u64) -> Result<VariantEvictionReport> {
        let permit = self.write_semaphore.clone().acquire_owned().await?;
        let backend = self.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            backend.enforce_variant_budget_blocking(max_bytes)
        })
        .await?
    }
}

/// `path` for the Windows calls tempfile makes directly. Those calls refuse
/// paths over 260 characters unless written in verbatim (`\\?\`) form; std
/// adds that form itself, tempfile does not.
#[cfg(windows)]
fn verbatim(path: &Path) -> std::io::Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let Some(text) = absolute.to_str() else {
        return Ok(absolute);
    };
    Ok(if text.starts_with(r"\\?\") {
        absolute
    } else if let Some(share) = text.strip_prefix(r"\\") {
        PathBuf::from(format!(r"\\?\UNC\{share}"))
    } else {
        PathBuf::from(format!(r"\\?\{text}"))
    })
}

#[cfg(not(windows))]
fn verbatim(path: &Path) -> std::io::Result<PathBuf> {
    Ok(path.to_path_buf())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod free_space_tests;
#[cfg(test)]
mod identity_tests;
#[cfg(test)]
mod upload_tests;
