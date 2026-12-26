use std::time::Duration;

use anyhow::{Context, Result};
use async_trait::async_trait;
use s3::Region;
use s3::bucket::Bucket;
use s3::creds::Credentials;
use s3::error::S3Error;

use sakka_content::config::{BackendConfig, MediaConfig};

use super::{
    MediaBackend, MediaEntry, OutputAccess, UploadNewError, is_meta_path, is_scoped_path,
    is_variant_path,
};

/// How long a request without a file may take, and what one with a file has
/// before [`TIME_PER_MB`].
const REQUEST_TIME: Duration = Duration::from_secs(60);

/// What each started MB of a file adds. A move holds the project while it
/// waits, so a small file must not have as long as a large one. Four files of
/// 5 MB sent at once need 84 of their 85 seconds on a line of 2 Mbit/s.
const TIME_PER_MB: Duration = Duration::from_secs(5);

/// The size of the largest file, the output of a worker.
const LARGEST_FILE_MB: u64 = 55;

/// How long a request with a file of `size` bytes may take. A file of unknown
/// size has as long as the largest one.
fn time_for(size: Option<u64>) -> Duration {
    let megabytes = size.map_or(LARGEST_FILE_MB, |size| {
        size.div_ceil(1024 * 1024).min(LARGEST_FILE_MB)
    });
    REQUEST_TIME + TIME_PER_MB * megabytes as u32
}

/// The result of `request`, which sends or receives a file of `size` bytes.
/// A write that is cut off here may still be stored.
async fn in_time<T>(
    size: Option<u64>,
    request: impl Future<Output = std::result::Result<T, S3Error>>,
) -> Result<T> {
    Ok(tokio::time::timeout(time_for(size), request).await??)
}

#[derive(Debug)]
pub struct S3Backend {
    bucket: Box<Bucket>,
    public_url: String,
}

impl S3Backend {
    /// Create from a named `BackendConfig` entry.
    pub fn from_backend_config(config: &BackendConfig, name: &str) -> Result<Self> {
        // A repeated write finds the object its first attempt stored and is
        // refused as a taken name. The library has one setting for all requests.
        s3::set_retries(0);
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

        let credentials = Credentials::new(Some(access_key), Some(secret_key), None, None, None)
            .context("Failed to create S3 credentials")?;

        let mut bucket = Bucket::new(bucket_name, region, credentials)
            .context("Failed to create S3 bucket handle")?;

        if config.path_style {
            bucket = bucket.with_path_style();
        }

        // Each request has its own limit, see `in_time`. This one, just above
        // the longest of them, replaces a default that the library's async
        // client ignores.
        let bucket = bucket
            .with_request_timeout(time_for(None) + Duration::from_secs(5))
            .context("Failed to create S3 bucket handle")?;

        Ok(Self { bucket, public_url })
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

    async fn read(&self, filename: &str, size: Option<u64>) -> Result<Vec<u8>> {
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

        let response = in_time(size, self.bucket.get_object(filename))
            .await
            .with_context(|| format!("Failed to get {} from S3", filename))?;
        let status = response.status_code();
        let answered = crate::HttpAnswer {
            request: "S3 read returned",
            status,
        };
        if status == 404 {
            return Err(crate::missing(answered));
        }
        if status == 403 {
            return Err(crate::Denied(format!("S3 read returned HTTP {status}")).into());
        }
        if !(200..300).contains(&status) {
            return Err(answered.into());
        }

        Ok(response.to_vec())
    }
}

/// Map a filename to the actual object key stored in the bucket, mirroring
/// the sanitization `upload` applies: structured paths (`_meta/...` or
/// `{space}/...`) are stored under their literal name; anything else has
/// `/` and `\` collapsed to `_`, since S3 has no real directories and an
/// unscoped separator would otherwise create an unintended prefix. Shared by
/// `upload` and `presigned_url` so both agree on the same object key for a
/// given filename — a presigned URL signed under the wrong key would point
/// at an object that doesn't exist.
fn safe_object_key(filename: &str) -> Result<String> {
    if is_meta_path(filename) || is_scoped_path(filename) || is_variant_path(filename) {
        return Ok(filename.to_string());
    }
    let name = filename.replace(['/', '\\'], "_");
    if name.is_empty() || name.starts_with('.') {
        anyhow::bail!("Invalid filename: '{}'", filename);
    }
    Ok(name)
}

#[async_trait]
impl MediaBackend for S3Backend {
    async fn get(&self, filename: &str) -> Result<Vec<u8>> {
        self.read(filename, None).await
    }

    async fn get_sized(&self, filename: &str, size: Option<u64>) -> Result<Vec<u8>> {
        self.read(filename, size).await
    }

    async fn output_access(&self, filename: &str, expiry_secs: u32) -> Result<OutputAccess> {
        anyhow::ensure!(is_variant_path(filename), "not an encoded variant");
        let url = self
            .presigned_url(filename, expiry_secs)
            .await
            .context("could not sign encoded output")?;
        Ok(OutputAccess::SignedUrl(url))
    }

    async fn upload(&self, filename: &str, data: &[u8], content_type: &str) -> Result<MediaEntry> {
        let safe_name = safe_object_key(filename)?;

        let write = self
            .bucket
            .put_object_with_content_type(&safe_name, data, content_type);
        let response = in_time(Some(data.len() as u64), write)
            .await
            .with_context(|| format!("Failed to upload {} to S3", safe_name))?;
        let status = response.status_code();
        if !(200..300).contains(&status) {
            let request = "S3 write returned";
            return Err(crate::HttpAnswer { request, status }.into());
        }

        let url = format!("{}/{}", self.public_url, safe_name);

        Ok(MediaEntry {
            url,
            name: safe_name,
            size: data.len() as u64,
        })
    }

    async fn upload_new(
        &self,
        filename: &str,
        data: &[u8],
        content_type: &str,
    ) -> std::result::Result<MediaEntry, UploadNewError> {
        let safe_name = safe_object_key(filename).map_err(UploadNewError::Rejected)?;
        // Clone the handle so the condition cannot leak into normal variant
        // writes or any concurrently issued operation on this backend.
        let mut bucket = self.bucket.clone();
        bucket.add_header("If-None-Match", "*");
        let write = bucket.put_object_with_content_type(&safe_name, data, content_type);
        let status = match in_time(Some(data.len() as u64), write).await {
            Ok(response) => response.status_code(),
            Err(error) => match error.downcast_ref() {
                Some(S3Error::HttpFailWithBody(status, _)) => *status,
                _ => return Err(UploadNewError::Unknown(error)),
            },
        };
        match status {
            200..=299 => Ok(MediaEntry {
                url: format!("{}/{}", self.public_url, safe_name),
                name: safe_name,
                size: data.len() as u64,
            }),
            409 | 412 => Err(UploadNewError::Conflict),
            400..=499 => Err(UploadNewError::Rejected(
                crate::HttpAnswer {
                    request: "S3 returned",
                    status,
                }
                .into(),
            )),
            _ => Err(UploadNewError::Unknown(
                crate::HttpAnswer {
                    request: "S3 returned",
                    status,
                }
                .into(),
            )),
        }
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

        let response = in_time(Some(0), self.bucket.delete_object(filename))
            .await
            .with_context(|| format!("Failed to delete {} from S3", filename))?;
        let status = response.status_code();
        if !(200..300).contains(&status) && status != 404 {
            let request = "S3 delete returned";
            return Err(crate::HttpAnswer { request, status }.into());
        }

        Ok(())
    }

    async fn list(&self) -> Result<Vec<MediaEntry>> {
        let mut entries = Vec::new();
        let mut next = None;

        loop {
            // Page by page, because a full bucket needs many requests.
            let page = self.bucket.list_page(String::new(), None, next, None, None);
            let (page, _) = in_time(Some(0), page)
                .await
                .context("Failed to list S3 objects")?;
            for object in &page.contents {
                let name = &object.key;

                // Skip hidden files. Allow _meta/ and space-scoped keys.
                if name.starts_with('.') {
                    continue;
                }
                if name.contains('/') && !is_meta_path(name) && !is_scoped_path(name) {
                    continue;
                }

                let size = object.size;
                let url = format!("{}/{}", self.public_url, name);

                entries.push(MediaEntry {
                    url,
                    name: name.clone(),
                    size,
                });
            }
            next = page.next_continuation_token;
            if next.is_none() {
                break;
            }
        }

        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    async fn rename(&self, from: &str, to: &str) -> Result<MediaEntry> {
        self.rename_sized(from, to, None).await
    }

    async fn rename_sized(&self, from: &str, to: &str, size: Option<u64>) -> Result<MediaEntry> {
        // Read the source file
        let data = self
            .read(from, size)
            .await
            .map_err(|error| UploadNewError::with_text(UploadNewError::Rejected, error))?;

        // Get content type from the source object (use a reasonable default)
        let content_type = match from
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_lowercase()
            .as_str()
        {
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

        Ok(self.upload_new(to, &data, content_type).await?)
    }

    fn rename_copies(&self) -> bool {
        true
    }

    /// Sign `filename` under the same object key `upload` would have stored
    /// it at (see `safe_object_key`), so the returned URL actually resolves.
    /// Returns `None` (rather than propagating the error) on an invalid
    /// filename or a signing failure — callers treat `None` as "fall back to
    /// the plain backend URL", which is the safe behavior for a list
    /// endpoint: a signing hiccup should degrade to the existing URL, not
    /// break the response.
    async fn presigned_url(&self, filename: &str, expiry_secs: u32) -> Option<String> {
        let key = match safe_object_key(filename) {
            Ok(k) => k,
            Err(e) => {
                eprintln!("presigned_url: invalid filename '{filename}': {e}");
                return None;
            }
        };

        match self.bucket.presign_get(&key, expiry_secs, None).await {
            Ok(url) => Some(url),
            Err(e) => {
                eprintln!("presigned_url: failed to sign '{key}': {e}");
                None
            }
        }
    }
}

#[cfg(test)]
mod create_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use sakka_content::config::MediaConfig;

    fn valid_config() -> MediaConfig {
        MediaConfig {
            backend: "s3".into(),
            default_upload_backend: None,
            endpoint: Some("https://s3.example.com".into()),
            bucket: Some("test-bucket".into()),
            region: Some("us-west-2".into()),
            access_key: Some("AKIATEST".into()),
            secret_key: Some("secrettest".into()),
            public_url: Some("https://cdn.example.com".into()),
            path_style: false,
            backends: std::collections::HashMap::new(),
            variant_cache_max_bytes: 0,
            sandbox: Default::default(),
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
            default_upload_backend: None,
            endpoint: Some(endpoint),
            bucket: Some(bucket),
            region: Some("us-east-1".into()),
            access_key: Some(access_key),
            secret_key: Some(secret_key),
            public_url: Some(public_url),
            path_style: true,
            backends: std::collections::HashMap::new(),
            variant_cache_max_bytes: 0,
            sandbox: Default::default(),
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

    // --- presigned_url ---------------------------------------------------
    //
    // `presign_get` is a pure local HMAC (SigV4) signing operation — no
    // network call is made, so these run unconditionally (no env-var skip
    // guard) against a backend built from fake-but-well-formed credentials.

    #[tokio::test]
    async fn presigned_url_returns_signed_url_with_query_params() {
        let backend = S3Backend::new(&valid_config()).expect("valid config");

        let url = backend
            .presigned_url("private/secret.png", 3600)
            .await
            .expect("S3Backend must override presigned_url and return Some(..)");

        assert!(
            url.contains("X-Amz-Algorithm=AWS4-HMAC-SHA256"),
            "expected a SigV4 query string, got: {url}"
        );
        assert!(
            url.contains("X-Amz-Credential="),
            "expected a credential query param, got: {url}"
        );
        assert!(
            url.contains("X-Amz-Signature="),
            "expected a signature query param, got: {url}"
        );
    }

    #[tokio::test]
    async fn presigned_url_honors_requested_expiry() {
        let backend = S3Backend::new(&valid_config()).expect("valid config");

        let url = backend
            .presigned_url("private/secret.png", 900)
            .await
            .expect("presigned_url should succeed");

        assert!(
            url.contains("X-Amz-Expires=900"),
            "expected the requested expiry to appear in the signed URL, got: {url}"
        );
    }

    #[tokio::test]
    async fn presigned_url_keeps_scoped_path_as_is() {
        // Scoped paths ("{space}/file.ext") are stored under their literal
        // key by `upload` — the presigned key must match, or the signed URL
        // would point at an object that doesn't exist.
        let backend = S3Backend::new(&valid_config()).expect("valid config");

        let url = backend
            .presigned_url("blog/cover.png", 3600)
            .await
            .expect("presigned_url should succeed");

        assert!(
            url.contains("blog/cover.png"),
            "scoped path must be signed under its literal key, got: {url}"
        );
    }

    #[tokio::test]
    async fn presigned_url_sanitizes_unscoped_slash_like_upload() {
        // An unscoped name containing a slash is stored by `upload` with '/'
        // and '\' collapsed to '_' (see `safe_object_key`). The presigned
        // key must undergo the exact same transform, or the signed URL
        // would target an object key that was never actually written.
        let backend = S3Backend::new(&valid_config()).expect("valid config");

        let uploaded_key = "path_to_file.png"; // what `upload` would have stored
        let url = backend
            .presigned_url("path/to/file.png", 3600)
            .await
            .expect("presigned_url should succeed");

        assert!(
            url.contains(uploaded_key),
            "presigned key must match upload's sanitized key '{uploaded_key}', got: {url}"
        );
        assert!(
            !url.contains("path/to/file.png"),
            "presigned URL must not sign the raw unsanitized path, got: {url}"
        );
    }

    #[tokio::test]
    async fn encoded_variants_keep_the_exact_storage_key_and_reject_other_paths() {
        let backend = S3Backend::new(&valid_config()).expect("valid config");
        for path in [
            ".variants/movie.encode-123.mp4",
            "blog/.variants/movie.encode-123.mp4",
        ] {
            assert_eq!(safe_object_key(path).unwrap(), path);
            let OutputAccess::SignedUrl(url) = backend.output_access(path, 60).await.unwrap()
            else {
                panic!("S3 outputs must use a signed URL");
            };
            assert!(
                url.contains(path),
                "signed URL must target the exact variant: {url}"
            );
            assert!(
                url.contains("X-Amz-Expires=60"),
                "signed URL must be short-lived: {url}"
            );
        }
        for path in [
            "blog/original.mp4",
            "blog/.variants/../secret.mp4",
            ".variants/.hidden",
        ] {
            assert!(backend.output_access(path, 60).await.is_err(), "{path}");
        }
    }

    #[tokio::test]
    async fn presigned_url_rejects_invalid_filename() {
        // Mirrors `upload`'s validation: an empty or dot-leading unscoped
        // name is invalid and must not be signed.
        let backend = S3Backend::new(&valid_config()).expect("valid config");

        assert!(backend.presigned_url("", 3600).await.is_none());
        assert!(backend.presigned_url(".hidden", 3600).await.is_none());
    }
}
