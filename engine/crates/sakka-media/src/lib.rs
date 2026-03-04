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
