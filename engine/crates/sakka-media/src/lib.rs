pub mod local;
#[cfg(feature = "s3")]
pub mod s3;

use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use async_trait::async_trait;
use serde::Serialize;

use sakka_content::config::MediaConfig;

#[derive(Debug, Clone, Serialize)]
pub struct MediaEntry {
    pub name: String,
    pub size: u64,
    pub url: String,
}

#[async_trait]
pub trait MediaBackend: Send + Sync {
    /// Upload a file, returning the created entry.
    async fn upload(
        &self,
        filename: &str,
        data: &[u8],
        content_type: &str,
    ) -> Result<MediaEntry>;

    /// Delete a file by filename.
    async fn delete(&self, filename: &str) -> Result<()>;

    /// List all media entries.
    async fn list(&self) -> Result<Vec<MediaEntry>>;
}

/// Check if a filename uses the `_meta/` system prefix.
/// Meta paths allow forward slashes for subdirectory structure
/// (e.g. `_meta/categories/gameplay.png`) but are strictly validated
/// against path traversal.
pub fn is_meta_path(name: &str) -> bool {
    if !name.starts_with("_meta/") {
        return false;
    }
    let rest = &name["_meta/".len()..];
    if rest.is_empty() || rest.contains('\\') || rest.contains('\0') {
        return false;
    }
    // No segment can be empty, start with '.', or be '..'
    rest.split('/').all(|seg| !seg.is_empty() && !seg.starts_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_path_valid() {
        assert!(is_meta_path("_meta/categories/icon.png"));
        assert!(is_meta_path("_meta/covers/wiki.jpg"));
        assert!(is_meta_path("_meta/file.txt"));
    }

    #[test]
    fn meta_path_rejects_non_meta() {
        assert!(!is_meta_path("regular.png"));
        assert!(!is_meta_path("_metafile.png"));
        assert!(!is_meta_path(""));
    }

    #[test]
    fn meta_path_rejects_traversal() {
        assert!(!is_meta_path("_meta/../etc/passwd"));
        assert!(!is_meta_path("_meta/.hidden"));
        assert!(!is_meta_path("_meta/"));
        assert!(!is_meta_path("_meta//double.png"));
    }

    #[test]
    fn meta_path_rejects_backslash_and_null() {
        assert!(!is_meta_path("_meta/cat\\icon.png"));
        assert!(!is_meta_path("_meta/cat\0icon.png"));
    }
}

pub fn create_backend(
    config: &MediaConfig,
    project_dir: &Path,
) -> Result<Arc<dyn MediaBackend>> {
    match config.backend.as_str() {
        "local" => Ok(Arc::new(local::LocalBackend::new(project_dir))),
        #[cfg(feature = "s3")]
        "s3" => s3::S3Backend::new(config).map(|b| Arc::new(b) as Arc<dyn MediaBackend>),
        #[cfg(not(feature = "s3"))]
        "s3" => anyhow::bail!(
            "S3 support not compiled in. Rebuild with `--features s3` to enable it."
        ),
        other => anyhow::bail!("Unknown media backend: '{}'. Use 'local' or 's3'.", other),
    }
}
