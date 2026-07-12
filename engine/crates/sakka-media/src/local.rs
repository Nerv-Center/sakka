use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result};
use async_trait::async_trait;
use sha2::{Digest, Sha256};

use super::{is_meta_path, is_scoped_path, is_variant_path, MediaBackend, MediaEntry, VariantEvictionReport};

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
            out.push(VariantFileInfo { rel, full: entry.path(), size: md.len(), mtime });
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
                            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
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
            return Ok(VariantEvictionReport { total_before, evicted_files: 0, evicted_bytes: 0 });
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
            debug_assert!(is_variant_path(&v.rel), "eviction candidate must be a variant path: {}", v.rel);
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

        Ok(VariantEvictionReport { total_before, evicted_files, evicted_bytes })
    }
}

#[async_trait]
impl MediaBackend for LocalBackend {
    async fn get(&self, filename: &str) -> Result<Vec<u8>> {
        let is_structured = is_meta_path(filename) || is_scoped_path(filename) || is_variant_path(filename);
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

        std::fs::read(&path)
            .with_context(|| format!("Failed to read {}", path.display()))
    }

    async fn upload(
        &self,
        filename: &str,
        data: &[u8],
        _content_type: &str,
    ) -> Result<MediaEntry> {
        let safe_name = if is_meta_path(filename) || is_scoped_path(filename) || is_variant_path(filename) {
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
        let is_structured = is_meta_path(filename) || is_scoped_path(filename) || is_variant_path(filename);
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
        let from_valid = is_meta_path(from) || is_scoped_path(from)
            || (!from.is_empty() && !from.starts_with('.') && !from.contains('/')
                && !from.contains('\\') && !from.contains('\0') && from != "..");
        if !from_valid {
            anyhow::bail!("Invalid source filename: '{}'", from);
        }

        // Validate destination path
        let to_valid = is_meta_path(to) || is_scoped_path(to)
            || (!to.is_empty() && !to.starts_with('.') && !to.contains('/')
                && !to.contains('\\') && !to.contains('\0') && to != "..");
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
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn setup() -> (TempDir, LocalBackend) {
        let tmp = TempDir::new().unwrap();
        let backend = LocalBackend::new(tmp.path());
        (tmp, backend)
    }

    // --- Upload tests ---

    #[tokio::test]
    async fn upload_creates_file() {
        let (tmp, backend) = setup();

        let entry = backend
            .upload("test.txt", b"hello world", "text/plain")
            .await
            .unwrap();

        assert_eq!(entry.name, "test.txt");
        assert_eq!(entry.size, 11);
        assert_eq!(entry.url, "/media/test.txt");

        let written = std::fs::read_to_string(tmp.path().join("media/test.txt")).unwrap();
        assert_eq!(written, "hello world");
    }

    #[tokio::test]
    async fn upload_atomic_write() {
        let (tmp, backend) = setup();

        backend
            .upload("file.txt", b"data", "text/plain")
            .await
            .unwrap();

        // No .tmp-* files should remain
        let media_dir = tmp.path().join("media");
        for entry in std::fs::read_dir(&media_dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().to_string();
            assert!(
                !name.starts_with(".tmp-"),
                "Temp file left behind: {}",
                name
            );
        }
    }

    #[tokio::test]
    async fn upload_sanitizes_filename() {
        let (_tmp, backend) = setup();

        let entry = backend
            .upload("path/to\\file.txt", b"data", "text/plain")
            .await
            .unwrap();

        assert_eq!(entry.name, "path_to_file.txt");
    }

    #[tokio::test]
    async fn upload_rejects_empty_name() {
        let (_tmp, backend) = setup();

        let result = backend.upload("", b"data", "text/plain").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn upload_rejects_dot_files() {
        let (_tmp, backend) = setup();

        let result = backend.upload(".hidden", b"data", "text/plain").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn upload_rejects_duplicate() {
        let (_tmp, backend) = setup();

        backend
            .upload("file.txt", b"first", "text/plain")
            .await
            .unwrap();

        let result = backend.upload("file.txt", b"second", "text/plain").await;
        assert!(result.is_err());
        assert!(
            result.unwrap_err().to_string().contains("already exists"),
            "Error should mention 'already exists'"
        );
    }

    #[tokio::test]
    async fn upload_creates_media_dir() {
        let (tmp, backend) = setup();

        // media/ dir shouldn't exist yet
        assert!(!tmp.path().join("media").exists());

        backend
            .upload("file.txt", b"data", "text/plain")
            .await
            .unwrap();

        assert!(tmp.path().join("media").exists());
    }

    // --- Manifest tests ---

    #[tokio::test]
    async fn upload_creates_manifest() {
        let (tmp, backend) = setup();

        backend
            .upload("file.txt", b"hello", "text/plain")
            .await
            .unwrap();

        let manifest_path = tmp.path().join("media/.manifest.json");
        assert!(manifest_path.exists());

        let manifest: Manifest =
            serde_json::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
        assert!(manifest.files.contains_key("file.txt"));

        let expected_hash = LocalBackend::sha256_hex(b"hello");
        assert_eq!(manifest.files["file.txt"], expected_hash);
    }

    #[tokio::test]
    async fn upload_updates_manifest() {
        let (tmp, backend) = setup();

        backend
            .upload("a.txt", b"aaa", "text/plain")
            .await
            .unwrap();
        backend
            .upload("b.txt", b"bbb", "text/plain")
            .await
            .unwrap();

        let manifest: Manifest = serde_json::from_str(
            &std::fs::read_to_string(tmp.path().join("media/.manifest.json")).unwrap(),
        )
        .unwrap();

        assert_eq!(manifest.files.len(), 2);
        assert!(manifest.files.contains_key("a.txt"));
        assert!(manifest.files.contains_key("b.txt"));
    }

    #[tokio::test]
    async fn delete_updates_manifest() {
        let (_tmp, backend) = setup();

        backend
            .upload("file.txt", b"data", "text/plain")
            .await
            .unwrap();
        backend.delete("file.txt").await.unwrap();

        let manifest = backend.load_manifest();
        assert!(!manifest.files.contains_key("file.txt"));
        assert!(manifest.files.is_empty());
    }

    #[tokio::test]
    async fn manifest_survives_multiple_ops() {
        let (_tmp, backend) = setup();

        backend
            .upload("a.txt", b"aaa", "text/plain")
            .await
            .unwrap();
        backend
            .upload("b.txt", b"bbb", "text/plain")
            .await
            .unwrap();
        backend
            .upload("c.txt", b"ccc", "text/plain")
            .await
            .unwrap();

        backend.delete("b.txt").await.unwrap();

        let manifest = backend.load_manifest();
        assert_eq!(manifest.files.len(), 2);
        assert!(manifest.files.contains_key("a.txt"));
        assert!(!manifest.files.contains_key("b.txt"));
        assert!(manifest.files.contains_key("c.txt"));
    }

    // --- Delete tests ---

    #[tokio::test]
    async fn delete_removes_file() {
        let (tmp, backend) = setup();

        backend
            .upload("doomed.txt", b"bye", "text/plain")
            .await
            .unwrap();

        backend.delete("doomed.txt").await.unwrap();

        assert!(!tmp.path().join("media/doomed.txt").exists());
    }

    #[tokio::test]
    async fn delete_nonexistent_returns_error() {
        let (_tmp, backend) = setup();

        let result = backend.delete("nope.txt").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn delete_rejects_path_traversal() {
        let (_tmp, backend) = setup();

        assert!(backend.delete("..").await.is_err());
        assert!(backend.delete("../etc/passwd").await.is_err());
    }

    #[tokio::test]
    async fn delete_rejects_multi_level_slashes() {
        let (_tmp, backend) = setup();

        // Multi-level paths are still rejected; single-level scoped paths are allowed
        assert!(backend.delete("a/b/c.txt").await.is_err());
        assert!(backend.delete("foo\\bar.txt").await.is_err());
    }

    #[tokio::test]
    async fn delete_rejects_dot_files() {
        let (_tmp, backend) = setup();

        assert!(backend.delete(".manifest.json").await.is_err());
        assert!(backend.delete(".hidden").await.is_err());
    }

    // --- List tests ---

    #[tokio::test]
    async fn list_returns_uploaded_files() {
        let (_tmp, backend) = setup();

        backend
            .upload("b.png", b"img-b", "image/png")
            .await
            .unwrap();
        backend
            .upload("a.png", b"img-a", "image/png")
            .await
            .unwrap();

        let entries = backend.list().await.unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "a.png");
        assert_eq!(entries[1].name, "b.png");
    }

    #[tokio::test]
    async fn list_skips_hidden_files() {
        let (tmp, backend) = setup();

        backend
            .upload("visible.txt", b"data", "text/plain")
            .await
            .unwrap();

        // Manifest is a hidden file — should be skipped
        assert!(tmp.path().join("media/.manifest.json").exists());

        let entries = backend.list().await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "visible.txt");
    }

    #[tokio::test]
    async fn list_empty_dir() {
        let (tmp, backend) = setup();

        std::fs::create_dir_all(tmp.path().join("media")).unwrap();

        let entries = backend.list().await.unwrap();
        assert!(entries.is_empty());
    }

    #[tokio::test]
    async fn list_no_media_dir() {
        let (_tmp, backend) = setup();

        let entries = backend.list().await.unwrap();
        assert!(entries.is_empty());
    }

    // --- Meta path tests ---

    #[tokio::test]
    async fn upload_meta_path_creates_subdirs() {
        let (tmp, backend) = setup();

        let entry = backend
            .upload("_meta/categories/gameplay.png", b"icon", "image/png")
            .await
            .unwrap();

        assert_eq!(entry.name, "_meta/categories/gameplay.png");
        assert_eq!(entry.url, "/media/_meta/categories/gameplay.png");

        let written = std::fs::read(
            tmp.path().join("media/_meta/categories/gameplay.png"),
        )
        .unwrap();
        assert_eq!(written, b"icon");
    }

    #[tokio::test]
    async fn delete_meta_path_removes_file() {
        let (tmp, backend) = setup();

        backend
            .upload("_meta/categories/icon.png", b"data", "image/png")
            .await
            .unwrap();

        backend.delete("_meta/categories/icon.png").await.unwrap();
        assert!(!tmp.path().join("media/_meta/categories/icon.png").exists());
    }

    #[tokio::test]
    async fn list_includes_meta_files() {
        let (_tmp, backend) = setup();

        backend
            .upload("regular.png", b"img", "image/png")
            .await
            .unwrap();
        backend
            .upload("_meta/categories/icon.png", b"icon", "image/png")
            .await
            .unwrap();

        let entries = backend.list().await.unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"regular.png"));
        assert!(names.contains(&"_meta/categories/icon.png"));
    }

    // --- Get tests ---

    #[tokio::test]
    async fn get_returns_file_bytes() {
        let (_tmp, backend) = setup();

        backend.upload("hello.txt", b"hello world", "text/plain").await.unwrap();
        let data = backend.get("hello.txt").await.unwrap();
        assert_eq!(data, b"hello world");
    }

    #[tokio::test]
    async fn get_meta_path() {
        let (_tmp, backend) = setup();

        backend.upload("_meta/categories/icon.png", b"icon-data", "image/png").await.unwrap();
        let data = backend.get("_meta/categories/icon.png").await.unwrap();
        assert_eq!(data, b"icon-data");
    }

    #[tokio::test]
    async fn get_nonexistent_returns_error() {
        let (_tmp, backend) = setup();
        assert!(backend.get("nope.txt").await.is_err());
    }

    #[tokio::test]
    async fn get_rejects_path_traversal() {
        let (_tmp, backend) = setup();
        assert!(backend.get("..").await.is_err());
        assert!(backend.get("../etc/passwd").await.is_err());
    }

    #[tokio::test]
    async fn get_rejects_dot_files() {
        let (_tmp, backend) = setup();
        assert!(backend.get(".manifest.json").await.is_err());
    }

    #[tokio::test]
    async fn list_does_not_recurse_non_meta_dirs() {
        let (tmp, backend) = setup();

        backend
            .upload("file.txt", b"data", "text/plain")
            .await
            .unwrap();

        // Manually create a rogue nested subdirectory (not a valid slug — contains uppercase)
        let rogue_dir = tmp.path().join("media/.hidden_dir");
        std::fs::create_dir_all(&rogue_dir).unwrap();
        std::fs::write(rogue_dir.join("hidden.txt"), b"nope").unwrap();

        let entries = backend.list().await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "file.txt");
    }

    // --- Scoped path tests ---

    #[tokio::test]
    async fn upload_scoped_creates_subdir() {
        let (tmp, backend) = setup();

        let entry = backend
            .upload("blog/photo.png", b"image data", "image/png")
            .await
            .unwrap();

        assert_eq!(entry.name, "blog/photo.png");
        assert_eq!(entry.url, "/media/blog/photo.png");

        let written = std::fs::read(tmp.path().join("media/blog/photo.png")).unwrap();
        assert_eq!(written, b"image data");
    }

    #[tokio::test]
    async fn get_scoped_path() {
        let (_tmp, backend) = setup();

        backend.upload("blog/photo.png", b"img", "image/png").await.unwrap();
        let data = backend.get("blog/photo.png").await.unwrap();
        assert_eq!(data, b"img");
    }

    #[tokio::test]
    async fn delete_scoped_path() {
        let (tmp, backend) = setup();

        backend.upload("blog/photo.png", b"img", "image/png").await.unwrap();
        backend.delete("blog/photo.png").await.unwrap();
        assert!(!tmp.path().join("media/blog/photo.png").exists());
    }

    #[tokio::test]
    async fn list_includes_scoped_files() {
        let (_tmp, backend) = setup();

        backend.upload("root.png", b"img", "image/png").await.unwrap();
        backend.upload("blog/photo.png", b"img", "image/png").await.unwrap();
        backend.upload("wiki/map.png", b"img", "image/png").await.unwrap();

        let entries = backend.list().await.unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"root.png"));
        assert!(names.contains(&"blog/photo.png"));
        assert!(names.contains(&"wiki/map.png"));
    }

    #[tokio::test]
    async fn list_does_not_recurse_into_space_subdirs() {
        let (tmp, backend) = setup();

        backend.upload("blog/photo.png", b"img", "image/png").await.unwrap();

        // Manually create a nested subdir inside a space dir
        let nested = tmp.path().join("media/blog/nested");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("deep.txt"), b"nope").unwrap();

        let entries = backend.list().await.unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"blog/photo.png"));
        assert!(!names.contains(&"blog/nested/deep.txt"));
    }

    // --- Rename tests ---

    #[tokio::test]
    async fn rename_flat_to_scoped() {
        let (tmp, backend) = setup();

        backend.upload("photo.png", b"img", "image/png").await.unwrap();
        let entry = backend.rename("photo.png", "blog/photo.png").await.unwrap();

        assert_eq!(entry.name, "blog/photo.png");
        assert_eq!(entry.url, "/media/blog/photo.png");
        assert!(!tmp.path().join("media/photo.png").exists());
        assert!(tmp.path().join("media/blog/photo.png").exists());
    }

    #[tokio::test]
    async fn rename_scoped_to_flat() {
        let (tmp, backend) = setup();

        backend.upload("blog/photo.png", b"img", "image/png").await.unwrap();
        let entry = backend.rename("blog/photo.png", "photo.png").await.unwrap();

        assert_eq!(entry.name, "photo.png");
        assert!(!tmp.path().join("media/blog/photo.png").exists());
        assert!(tmp.path().join("media/photo.png").exists());
    }

    #[tokio::test]
    async fn rename_between_spaces() {
        let (tmp, backend) = setup();

        backend.upload("blog/photo.png", b"img", "image/png").await.unwrap();
        let entry = backend.rename("blog/photo.png", "wiki/photo.png").await.unwrap();

        assert_eq!(entry.name, "wiki/photo.png");
        assert!(!tmp.path().join("media/blog/photo.png").exists());
        assert!(tmp.path().join("media/wiki/photo.png").exists());
    }

    #[tokio::test]
    async fn rename_updates_manifest() {
        let (_tmp, backend) = setup();

        backend.upload("photo.png", b"img", "image/png").await.unwrap();
        backend.rename("photo.png", "blog/photo.png").await.unwrap();

        let manifest = backend.load_manifest();
        assert!(!manifest.files.contains_key("photo.png"));
        assert!(manifest.files.contains_key("blog/photo.png"));
    }

    #[tokio::test]
    async fn rename_nonexistent_fails() {
        let (_tmp, backend) = setup();
        assert!(backend.rename("nope.png", "blog/nope.png").await.is_err());
    }

    #[tokio::test]
    async fn rename_to_existing_fails() {
        let (_tmp, backend) = setup();

        backend.upload("a.png", b"a", "image/png").await.unwrap();
        backend.upload("blog/b.png", b"b", "image/png").await.unwrap();

        let result = backend.rename("a.png", "blog/b.png").await;
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("already exists"));
    }

    // --- Variant path round-trip tests ---
    // These are regression tests proving that .variants/ paths are stored at
    // the correct subdirectory path (not flattened/mangled) and are fully
    // retrievable and deletable. Prior to the is_variant_path fix, these paths
    // were either sanitised into mangled names or rejected as invalid.

    #[tokio::test]
    async fn variant_scoped_upload_get_delete_round_trip() {
        let (tmp, backend) = setup();
        let path = "blog/.variants/photo.png.webp";
        let data = b"WEBPDATA_SCOPED";

        // Upload must succeed and return the correct path (not mangled).
        let entry = backend.upload(path, data, "image/webp").await.unwrap();
        assert_eq!(entry.name, path);
        assert_eq!(entry.url, format!("/media/{path}"));
        assert_eq!(entry.size, data.len() as u64);

        // The file must exist on disk at the SUBDIRECTORY path, not flattened.
        let on_disk = tmp.path().join("media").join("blog").join(".variants").join("photo.png.webp");
        assert!(on_disk.exists(), "variant must be stored at subdirectory path, not flattened");
        assert_eq!(std::fs::read(&on_disk).unwrap(), data);

        // get() must return the same bytes.
        let got = backend.get(path).await.unwrap();
        assert_eq!(got, data);

        // delete() must remove the file.
        backend.delete(path).await.unwrap();
        assert!(!on_disk.exists(), "delete must remove the variant file");
    }

    #[tokio::test]
    async fn variant_flat_upload_get_delete_round_trip() {
        let (tmp, backend) = setup();
        let path = ".variants/photo.png.avif";
        let data = b"AVIFDATA_FLAT";

        // Upload must succeed.
        let entry = backend.upload(path, data, "image/avif").await.unwrap();
        assert_eq!(entry.name, path);

        // File must be at <root>/.variants/photo.png.avif, NOT at <root>/_variants_photo.png.avif.
        let on_disk = tmp.path().join("media").join(".variants").join("photo.png.avif");
        assert!(on_disk.exists(), "flat variant must be stored inside .variants/ subdir");
        assert_eq!(std::fs::read(&on_disk).unwrap(), data);

        // Round-trip: get returns the same bytes.
        let got = backend.get(path).await.unwrap();
        assert_eq!(got, data);

        // Delete removes it.
        backend.delete(path).await.unwrap();
        assert!(!on_disk.exists());
    }

    // --- Variant-cache eviction (budget ceiling) tests ---

    /// Absolute path on disk for a stored media relative path (matches how
    /// `upload` lays files out: `media_dir.join(rel)`).
    fn media_abs(tmp: &TempDir, rel: &str) -> PathBuf {
        tmp.path().join("media").join(rel)
    }

    /// Pin a file's mtime to a fixed instant so eviction order is deterministic
    /// (no reliance on wall-clock write order or fs timestamp granularity).
    fn set_mtime(path: &Path, unix_secs: u64) {
        use std::time::Duration;
        let f = std::fs::File::options()
            .write(true)
            .open(path)
            .expect("open variant to set mtime");
        f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(unix_secs))
            .expect("set mtime");
    }

    /// With a ceiling set, writing variants past the high-water mark evicts the
    /// OLDEST variants (by mtime) until total is under the low-water mark (90%),
    /// the NEWEST variants survive, and an ORIGINAL media file in the same store
    /// is NEVER touched.
    #[tokio::test]
    async fn enforce_variant_budget_evicts_oldest_until_under_low_water() {
        let (tmp, backend) = setup();

        // An ORIGINAL upload sharing the store — must never be deleted.
        backend.upload("blog/photo.png", &vec![0u8; 100], "image/png").await.unwrap();

        // Five 100-byte variants, oldest → newest. Mixed flat + scoped forms.
        // Order below is by intended age (oldest first).
        let variants = [
            ("blog/.variants/photo.png.webp", 1000u64), // oldest
            (".variants/a.png.webp",          1001),
            (".variants/b.png.avif",          1002),
            ("blog/.variants/c.png.avif",     1003),
            ("blog/.variants/d.png.jxl",      1004),    // newest
        ];
        for (rel, _) in &variants {
            backend.upload(rel, &vec![0u8; 100], "image/webp").await.unwrap();
        }
        // Pin mtimes AFTER upload (upload's atomic rename would otherwise set them).
        for (rel, secs) in &variants {
            set_mtime(&media_abs(&tmp, rel), *secs);
        }

        // Total variant bytes = 500. High-water 400 → low-water 360.
        // Evict oldest until <= 360: 500 → 400 → 300. So exactly 2 evicted.
        let report = backend.enforce_variant_budget_blocking(400).unwrap();

        assert_eq!(report.total_before, 500, "must sum all variant bytes");
        assert_eq!(report.evicted_files, 2, "must evict the 2 oldest variants");
        assert_eq!(report.evicted_bytes, 200);

        // The 2 OLDEST are gone.
        assert!(!media_abs(&tmp, "blog/.variants/photo.png.webp").exists(), "oldest must be evicted");
        assert!(!media_abs(&tmp, ".variants/a.png.webp").exists(), "2nd-oldest must be evicted");
        // The 3 NEWEST survive.
        assert!(media_abs(&tmp, ".variants/b.png.avif").exists(), "newer variant must survive");
        assert!(media_abs(&tmp, "blog/.variants/c.png.avif").exists(), "newer variant must survive");
        assert!(media_abs(&tmp, "blog/.variants/d.png.jxl").exists(), "newest variant must survive");
        // The ORIGINAL is NEVER touched.
        assert!(media_abs(&tmp, "blog/photo.png").exists(), "original media must never be evicted");
        assert_eq!(backend.get("blog/photo.png").await.unwrap(), vec![0u8; 100]);

        // The manifest no longer references the evicted variants (no orphan growth).
        let manifest = backend.load_manifest();
        assert!(!manifest.files.contains_key("blog/.variants/photo.png.webp"));
        assert!(!manifest.files.contains_key(".variants/a.png.webp"));
        assert!(manifest.files.contains_key("blog/.variants/d.png.jxl"), "surviving variant kept in manifest");
        assert!(manifest.files.contains_key("blog/photo.png"), "original kept in manifest");
    }

    /// With the ceiling unset/0, no eviction ever happens (unlimited) — existing
    /// installs must not suddenly start evicting.
    #[tokio::test]
    async fn enforce_variant_budget_zero_is_unlimited_no_eviction() {
        let (tmp, backend) = setup();

        backend.upload("blog/photo.png", &vec![0u8; 100], "image/png").await.unwrap();
        let variants = [
            ("blog/.variants/photo.png.webp", 1000u64),
            (".variants/a.png.webp",          1001),
            (".variants/b.png.avif",          1002),
        ];
        for (rel, _) in &variants {
            backend.upload(rel, &vec![0u8; 100], "image/webp").await.unwrap();
        }
        for (rel, secs) in &variants {
            set_mtime(&media_abs(&tmp, rel), *secs);
        }

        // 0 == unlimited: nothing is evicted regardless of total size.
        let report = backend.enforce_variant_budget_blocking(0).unwrap();
        assert_eq!(report.evicted_files, 0, "0 ceiling must never evict");
        assert_eq!(report.evicted_bytes, 0);

        // Every file — variants and original — is still present.
        assert!(media_abs(&tmp, "blog/photo.png").exists());
        for (rel, _) in &variants {
            assert!(media_abs(&tmp, rel).exists(), "variant must survive under unlimited ceiling: {rel}");
        }
    }
}
