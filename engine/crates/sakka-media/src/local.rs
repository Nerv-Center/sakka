use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result};
use async_trait::async_trait;
use sha2::{Digest, Sha256};

use super::{
    MediaBackend, MediaEntry, OutputAccess, VariantEvictionReport, is_meta_path, is_scoped_path,
    is_variant_path,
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

pub struct LocalBackend {
    media_dir: PathBuf,
}

impl LocalBackend {
    pub fn new(project_dir: &Path) -> Self {
        Self {
            media_dir: project_dir.join("media"),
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

    /// Synchronous core of variant-cache eviction. See
    /// [`MediaBackend::enforce_variant_budget`] for semantics. Kept as a
    /// blocking inherent method (matching the other `LocalBackend` fs ops,
    /// which call `std::fs` directly) so unit tests can drive it without a
    /// tokio runtime.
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
    async fn get(&self, filename: &str) -> Result<Vec<u8>> {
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
        if !path.exists() || !path.is_file() {
            anyhow::bail!("File not found: {}", filename);
        }

        std::fs::read(&path).with_context(|| format!("Failed to read {}", path.display()))
    }

    async fn output_access(&self, filename: &str, _expiry_secs: u32) -> Result<OutputAccess> {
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
        let safe_name =
            if is_meta_path(filename) || is_scoped_path(filename) || is_variant_path(filename) {
                filename.to_string()
            } else {
                let name = filename.replace(['/', '\\'], "_");
                if name.is_empty() || name.starts_with('.') {
                    anyhow::bail!("Invalid filename: '{}'", filename);
                }
                name
            };

        std::fs::create_dir_all(&self.media_dir).context("Failed to create media directory")?;

        let dest = self.media_dir.join(&safe_name);
        // Create parent directories for meta paths (e.g. _meta/categories/)
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create directory {}", parent.display()))?;
        }
        if dest.exists() {
            anyhow::bail!(
                "File already exists: '{}'. Delete it first or use a different name.",
                safe_name
            );
        }

        // Atomic write: temp file then rename
        let tmp_name = format!(".tmp-{}", rand::random::<u64>());
        let tmp_path = self.media_dir.join(&tmp_name);
        std::fs::write(&tmp_path, data)
            .with_context(|| format!("Failed to write temp file {}", tmp_path.display()))?;
        std::fs::rename(&tmp_path, &dest)
            .with_context(|| format!("Failed to rename temp file to {}", dest.display()))?;

        // Update manifest
        let hash = Self::sha256_hex(data);
        let mut manifest = self.load_manifest();
        manifest.files.insert(safe_name.clone(), hash);
        self.save_manifest(&manifest)?;

        Ok(MediaEntry {
            url: format!("/media/{}", safe_name),
            name: safe_name,
            size: data.len() as u64,
        })
    }

    async fn delete(&self, filename: &str) -> Result<()> {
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

        if !path.exists() || !path.is_file() {
            anyhow::bail!("File not found: {}", filename);
        }

        std::fs::remove_file(&path)
            .with_context(|| format!("Failed to delete {}", path.display()))?;

        // Update manifest
        let mut manifest = self.load_manifest();
        manifest.files.remove(filename);
        self.save_manifest(&manifest)?;

        Ok(())
    }

    async fn list(&self) -> Result<Vec<MediaEntry>> {
        let mut entries = Vec::new();

        if !self.media_dir.exists() {
            return Ok(entries);
        }

        self.collect_entries(&self.media_dir, "", &mut entries)?;

        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    async fn rename(&self, from: &str, to: &str) -> Result<MediaEntry> {
        // Validate source path
        let from_valid = is_meta_path(from)
            || is_scoped_path(from)
            || (!from.is_empty()
                && !from.starts_with('.')
                && !from.contains('/')
                && !from.contains('\\')
                && !from.contains('\0')
                && from != "..");
        if !from_valid {
            anyhow::bail!("Invalid source filename: '{}'", from);
        }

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
        if !src.exists() || !src.is_file() {
            anyhow::bail!("Source file not found: {}", from);
        }

        let dest = self.media_dir.join(to);
        if dest.exists() {
            anyhow::bail!("Destination already exists: '{}'", to);
        }

        // Create parent directory for destination
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create directory {}", parent.display()))?;
        }

        std::fs::rename(&src, &dest)
            .with_context(|| format!("Failed to rename {} to {}", src.display(), dest.display()))?;

        // Update manifest
        let mut manifest = self.load_manifest();
        if let Some(hash) = manifest.files.remove(from) {
            manifest.files.insert(to.to_string(), hash);
        }
        self.save_manifest(&manifest)?;

        let size = dest.metadata().map(|m| m.len()).unwrap_or(0);
        Ok(MediaEntry {
            url: format!("/media/{}", to),
            name: to.to_string(),
            size,
        })
    }

    async fn enforce_variant_budget(&self, max_bytes: u64) -> Result<VariantEvictionReport> {
        // Delegates to the blocking core. Runs from the periodic cleanup task,
        // not a request path; matches the direct-`std::fs` style of the other
        // methods here.
        self.enforce_variant_budget_blocking(max_bytes)
    }
}

#[cfg(test)]
mod tests;
