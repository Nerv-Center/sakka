use anyhow::{Context, Result};
use async_trait::async_trait;
use s3::bucket::Bucket;
use s3::creds::Credentials;
use s3::Region;

use sakka_content::config::{BackendConfig, MediaConfig};

use super::{is_meta_path, is_scoped_path, MediaBackend, MediaEntry};

pub struct S3Backend {
    bucket: Box<Bucket>,
    public_url: String,
}

impl S3Backend {
    /// Create from a named `BackendConfig` entry.
    pub fn from_backend_config(config: &BackendConfig, name: &str) -> Result<Self> {
        let ctx = |field: &str| format!("{}.{} is required for S3 backend", name, field);
        let endpoint = config.endpoint.as_deref().context(ctx("endpoint"))?;
        let bucket_name = config.bucket.as_deref().context(ctx("bucket"))?;
        let region_name = config.region.as_deref().unwrap_or("us-east-1");
        let access_key = config.access_key.as_deref().context(ctx("access_key"))?;
        let secret_key = config.secret_key.as_deref().context(ctx("secret_key"))?;
        let public_url = config
            .public_url
            .as_deref()
            .context(ctx("public_url"))?
            .trim_end_matches('/')
            .to_string();

        let region = Region::Custom {
            region: region_name.to_string(),
            endpoint: endpoint.to_string(),
        };

        let credentials =
            Credentials::new(Some(access_key), Some(secret_key), None, None, None)
                .context("Failed to create S3 credentials")?;

        let mut bucket = Bucket::new(bucket_name, region, credentials)
            .context("Failed to create S3 bucket handle")?;

        if config.path_style {
            bucket = bucket.with_path_style();
        }

        Ok(Self {
            bucket,
            public_url,
        })
    }

    /// Legacy constructor from flat `MediaConfig` fields.
    pub fn new(config: &MediaConfig) -> Result<Self> {
        let bc = BackendConfig {
            backend_type: "s3".into(),
            endpoint: config.endpoint.clone(),
            bucket: config.bucket.clone(),
            region: config.region.clone(),
            access_key: config.access_key.clone(),
            secret_key: config.secret_key.clone(),
            public_url: config.public_url.clone(),
            path_style: config.path_style,
        };
        Self::from_backend_config(&bc, "media")
    }
}

#[async_trait]
impl MediaBackend for S3Backend {
    async fn get(&self, filename: &str) -> Result<Vec<u8>> {
        let is_structured = is_meta_path(filename) || is_scoped_path(filename);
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

        let response = self.bucket
            .get_object(filename)
            .await
            .with_context(|| format!("Failed to get {} from S3", filename))?;

        Ok(response.to_vec())
    }

    async fn upload(
        &self,
        filename: &str,
        data: &[u8],
        content_type: &str,
    ) -> Result<MediaEntry> {
        let safe_name = if is_meta_path(filename) || is_scoped_path(filename) {
            filename.to_string()
        } else {
            let name = filename.replace(['/', '\\'], "_");
            if name.is_empty() || name.starts_with('.') {
                anyhow::bail!("Invalid filename: '{}'", filename);
            }
            name
        };

        self.bucket
            .put_object_with_content_type(&safe_name, data, content_type)
            .await
            .with_context(|| format!("Failed to upload {} to S3", safe_name))?;

        let url = format!("{}/{}", self.public_url, safe_name);

        Ok(MediaEntry {
            url,
            name: safe_name,
            size: data.len() as u64,
        })
    }

    async fn delete(&self, filename: &str) -> Result<()> {
        let is_structured = is_meta_path(filename) || is_scoped_path(filename);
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

        self.bucket
            .delete_object(filename)
            .await
            .with_context(|| format!("Failed to delete {} from S3", filename))?;

        Ok(())
    }

    async fn list(&self) -> Result<Vec<MediaEntry>> {
        let results = self
            .bucket
            .list("".to_string(), None)
            .await
            .context("Failed to list S3 objects")?;

        let mut entries = Vec::new();

        for result in &results {
            for object in &result.contents {
                let name = &object.key;

                // Skip hidden files. Allow _meta/ and space-scoped keys.
                if name.starts_with('.') {
                    continue;
                }
                if name.contains('/') && !is_meta_path(name) && !is_scoped_path(name) {
                    continue;
                }

                let size = object.size as u64;
                let url = format!("{}/{}", self.public_url, name);

                entries.push(MediaEntry {
                    url,
                    name: name.clone(),
                    size,
                });
            }
        }

        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    async fn rename(&self, from: &str, to: &str) -> Result<MediaEntry> {
        // Read the source file
        let data = self.get(from).await?;

        // Get content type from the source object (use a reasonable default)
        let content_type = match from.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "svg" => "image/svg+xml",
            "pdf" => "application/pdf",
            "mp4" => "video/mp4",
            "webm" => "video/webm",
            "mp3" => "audio/mpeg",
            _ => "application/octet-stream",
        };

        // Upload to new location
        self.bucket
            .put_object_with_content_type(to, &data, content_type)
            .await
            .with_context(|| format!("Failed to copy {} to {} in S3", from, to))?;

        // Delete the original
        self.bucket
            .delete_object(from)
            .await
            .with_context(|| format!("Failed to delete {} from S3 after rename", from))?;

        let url = format!("{}/{}", self.public_url, to);
        Ok(MediaEntry {
            url,
            name: to.to_string(),
            size: data.len() as u64,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sakka_content::config::MediaConfig;

    fn valid_config() -> MediaConfig {
        MediaConfig {
            backend: "s3".into(),
            endpoint: Some("https://s3.example.com".into()),
            bucket: Some("test-bucket".into()),
            region: Some("us-west-2".into()),
            access_key: Some("AKIATEST".into()),
            secret_key: Some("secrettest".into()),
            public_url: Some("https://cdn.example.com".into()),
            path_style: false,
        }
    }

    // --- Config validation tests ---

    #[test]
    fn new_valid_config() {
        let config = valid_config();
        assert!(S3Backend::new(&config).is_ok());
    }

    #[test]
    fn new_missing_endpoint() {
        let mut config = valid_config();
        config.endpoint = None;
        let err = S3Backend::new(&config).unwrap_err();
        assert!(
            err.to_string().contains("endpoint is required"),
            "Expected 'endpoint is required', got: {}",
            err
        );
    }

    #[test]
    fn new_missing_bucket() {
        let mut config = valid_config();
        config.bucket = None;
        let err = S3Backend::new(&config).unwrap_err();
        assert!(
            err.to_string().contains("bucket is required"),
            "Expected 'bucket is required', got: {}",
            err
        );
    }

    #[test]
    fn new_missing_access_key() {
        let mut config = valid_config();
        config.access_key = None;
        let err = S3Backend::new(&config).unwrap_err();
        assert!(
            err.to_string().contains("access_key is required"),
            "Expected 'access_key is required', got: {}",
            err
        );
    }

    #[test]
    fn new_missing_secret_key() {
        let mut config = valid_config();
        config.secret_key = None;
        let err = S3Backend::new(&config).unwrap_err();
        assert!(
            err.to_string().contains("secret_key is required"),
            "Expected 'secret_key is required', got: {}",
            err
        );
    }

    #[test]
    fn new_missing_public_url() {
        let mut config = valid_config();
        config.public_url = None;
        let err = S3Backend::new(&config).unwrap_err();
        assert!(
            err.to_string().contains("public_url is required"),
            "Expected 'public_url is required', got: {}",
            err
        );
    }

    #[test]
    fn new_defaults_region() {
        let mut config = valid_config();
        config.region = None;
        // Should succeed — region defaults to us-east-1
        assert!(S3Backend::new(&config).is_ok());
    }

    #[test]
    fn new_trims_public_url_slash() {
        let mut config = valid_config();
        config.public_url = Some("https://cdn.example.com/".into());
        let backend = S3Backend::new(&config).unwrap();
        assert_eq!(backend.public_url, "https://cdn.example.com");
    }

    #[test]
    fn new_path_style() {
        let mut config = valid_config();
        config.path_style = true;
        assert!(S3Backend::new(&config).is_ok());
    }

    // --- Integration tests (skipped without env vars) ---

    fn s3_test_backend() -> Option<S3Backend> {
        let endpoint = std::env::var("SAKKA_S3_TEST_ENDPOINT").ok()?;
        let bucket = std::env::var("SAKKA_S3_TEST_BUCKET").ok()?;
        let access_key = std::env::var("SAKKA_S3_TEST_ACCESS_KEY").ok()?;
        let secret_key = std::env::var("SAKKA_S3_TEST_SECRET_KEY").ok()?;
        let public_url = std::env::var("SAKKA_S3_TEST_PUBLIC_URL")
            .unwrap_or_else(|_| format!("{}/{}", endpoint, bucket));

        let config = MediaConfig {
            backend: "s3".into(),
            endpoint: Some(endpoint),
            bucket: Some(bucket),
            region: Some("us-east-1".into()),
            access_key: Some(access_key),
            secret_key: Some(secret_key),
            public_url: Some(public_url),
            path_style: true,
        };

        S3Backend::new(&config).ok()
    }

    /// Generate a unique test key to avoid collisions between test runs.
    fn test_key(prefix: &str) -> String {
        format!("sakka-test-{}-{}", prefix, rand::random::<u32>())
    }

    #[tokio::test]
    async fn s3_upload_and_list() {
        let Some(backend) = s3_test_backend() else {
            eprintln!("Skipping s3_upload_and_list: set SAKKA_S3_TEST_* env vars");
            return;
        };

        let key = test_key("upload");
        let entry = backend
            .upload(&key, b"hello s3", "text/plain")
            .await
            .expect("upload should succeed");

        assert_eq!(entry.name, key);
        assert_eq!(entry.size, 8);
        assert!(entry.url.contains(&key));

        let entries = backend.list().await.expect("list should succeed");
        assert!(
            entries.iter().any(|e| e.name == key),
            "Uploaded file should appear in list"
        );

        // Cleanup
        let _ = backend.delete(&key).await;
    }

    #[tokio::test]
    async fn s3_upload_rejects_dot_files() {
        let Some(backend) = s3_test_backend() else {
            eprintln!("Skipping s3_upload_rejects_dot_files: set SAKKA_S3_TEST_* env vars");
            return;
        };

        let result = backend.upload(".hidden", b"data", "text/plain").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn s3_upload_sanitizes_slashes() {
        let Some(backend) = s3_test_backend() else {
            eprintln!("Skipping s3_upload_sanitizes_slashes: set SAKKA_S3_TEST_* env vars");
            return;
        };

        let key = test_key("slash");
        let input = format!("path/to/{}", key);
        let entry = backend
            .upload(&input, b"data", "text/plain")
            .await
            .expect("upload should succeed");

        let expected_name = format!("path_to_{}", key);
        assert_eq!(entry.name, expected_name);

        // Cleanup
        let _ = backend.delete(&expected_name).await;
    }

    #[tokio::test]
    async fn s3_delete_uploaded_file() {
        let Some(backend) = s3_test_backend() else {
            eprintln!("Skipping s3_delete_uploaded_file: set SAKKA_S3_TEST_* env vars");
            return;
        };

        let key = test_key("delete");
        backend
            .upload(&key, b"doomed", "text/plain")
            .await
            .expect("upload should succeed");

        backend.delete(&key).await.expect("delete should succeed");

        let entries = backend.list().await.expect("list should succeed");
        assert!(
            !entries.iter().any(|e| e.name == key),
            "Deleted file should not appear in list"
        );
    }

    #[tokio::test]
    async fn s3_delete_rejects_invalid_names() {
        let Some(backend) = s3_test_backend() else {
            eprintln!("Skipping s3_delete_rejects_invalid_names: set SAKKA_S3_TEST_* env vars");
            return;
        };

        assert!(backend.delete("").await.is_err());
        assert!(backend.delete("..").await.is_err());
        assert!(backend.delete(".hidden").await.is_err());
        // foo/bar is now a valid scoped path — test multi-level nesting instead
        assert!(backend.delete("a/b/c").await.is_err());
        assert!(backend.delete("foo\\bar").await.is_err());
    }

    #[tokio::test]
    async fn s3_list_empty_prefix() {
        let Some(backend) = s3_test_backend() else {
            eprintln!("Skipping s3_list_empty_prefix: set SAKKA_S3_TEST_* env vars");
            return;
        };

        // Just verify list doesn't error — bucket may have other test artifacts
        let entries = backend.list().await;
        assert!(entries.is_ok());
    }
}
