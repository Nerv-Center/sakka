use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use async_trait::async_trait;
use sha2::{Digest, Sha256};

use super::{MediaBackend, MediaEntry};

#[derive(Debug, serde::Serialize, serde::Deserialize, Default)]
struct Manifest {
    files: HashMap<String, String>,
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

    fn sha256_hex(data: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(data);
        format!("{:x}", hasher.finalize())
    }
}

#[async_trait]
impl MediaBackend for LocalBackend {
    async fn upload(
        &self,
        filename: &str,
        data: &[u8],
        _content_type: &str,
    ) -> Result<MediaEntry> {
        let safe_name = filename.replace(['/', '\\'], "_");
        if safe_name.is_empty() || safe_name.starts_with('.') {
            anyhow::bail!("Invalid filename: '{}'", filename);
        }

        std::fs::create_dir_all(&self.media_dir).context("Failed to create media directory")?;

        let dest = self.media_dir.join(&safe_name);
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
        if filename.is_empty()
            || filename.starts_with('.')
            || filename.contains('/')
            || filename.contains('\\')
            || filename.contains('\0')
            || filename == ".."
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

        for dir_entry in std::fs::read_dir(&self.media_dir)? {
            let dir_entry = dir_entry?;
            let path = dir_entry.path();
            if !path.is_file() {
                continue;
            }

            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();

            // Skip hidden files (manifest, temp files)
            if name.starts_with('.') {
                continue;
            }

            let size = path.metadata().map(|m| m.len()).unwrap_or(0);

            entries.push(MediaEntry {
                url: format!("/media/{}", name),
                name,
                size,
            });
        }

        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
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
    async fn delete_rejects_slashes() {
        let (_tmp, backend) = setup();

        assert!(backend.delete("foo/bar.txt").await.is_err());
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
}
