pub mod local;
pub mod local_identity;
#[cfg(feature = "s3")]
pub mod s3;
pub mod variants;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use async_trait::async_trait;
use serde::Serialize;

use sakka_content::config::{BackendConfig, MediaConfig};

/// Discriminator for the underlying backend type. The wire format
/// (Serialize) maps to lowercase strings `"local"` / `"s3"`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum BackendKind {
    Local,
    S3,
}

impl BackendKind {
    /// Parse from the string used in `BackendConfig::backend_type`.
    /// Unknown values default to Local (matches existing dispatch
    /// behavior in `create_single_backend` which errors loudly on
    /// unknown types — by that point this conversion is unreachable).
    pub fn from_config_type(s: &str) -> Self {
        match s {
            "s3" => Self::S3,
            _ => Self::Local,
        }
    }
}

/// Look up the BackendKind for a configured backend by name.
/// Returns `BackendKind::Local` if the name isn't found (defensive default
/// for legacy media rows whose backend config was removed).
pub fn backend_kind_for_name(config: &MediaConfig, name: &str) -> BackendKind {
    config
        .resolved_backends()
        .iter()
        .find(|(n, _)| n.as_str() == name)
        .map(|(_, bc)| BackendKind::from_config_type(&bc.backend_type))
        .unwrap_or(BackendKind::Local)
}

/// Names of the configured backends whose files live in the project's
/// `media/` folder: every backend of kind `Local`. Only these rows'
/// bytes may be served or drawn from that folder.
pub fn local_backend_names(config: &MediaConfig) -> HashSet<String> {
    config
        .resolved_backends()
        .into_iter()
        .filter(|(_, backend)| {
            // Exhaustive on purpose: a new backend kind must decide here
            // whether it keeps files in `media/`.
            match BackendKind::from_config_type(&backend.backend_type) {
                BackendKind::Local => true,
                BackendKind::S3 => false,
            }
        })
        .map(|(name, _)| name)
        .collect()
}

#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct MediaEntry {
    pub name: String,
    pub size: u64,
    pub url: String,
}

/// Failure of a create-only upload, including whether bytes may have committed.
#[derive(Debug)]
pub enum UploadNewError {
    /// An object already occupied the destination; this request wrote nothing.
    Conflict,
    /// The backend rejected the request before publishing bytes.
    Rejected(anyhow::Error),
    /// Storage may have committed bytes before communication failed.
    Unknown(anyhow::Error),
}

impl std::fmt::Display for UploadNewError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Conflict => formatter.write_str("file already exists"),
            Self::Rejected(error) => write!(formatter, "upload rejected: {error}"),
            Self::Unknown(error) => write!(formatter, "upload outcome is unknown: {error}"),
        }
    }
}

impl std::error::Error for UploadNewError {}

impl UploadNewError {
    /// `error` as `kind`, which a caller finds with `downcast_ref`, still
    /// shown with its own text.
    pub(crate) fn with_text(
        kind: fn(anyhow::Error) -> Self,
        error: anyhow::Error,
    ) -> anyhow::Error {
        let text = error.to_string();
        anyhow::Error::from(kind(error)).context(text)
    }
}

/// A request that a remote storage answered with an HTTP status that is not a
/// success.
#[derive(Debug)]
pub struct HttpAnswer {
    pub(crate) request: &'static str,
    pub(crate) status: u16,
}

impl std::fmt::Display for HttpAnswer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} HTTP {}", self.request, self.status)
    }
}

impl std::error::Error for HttpAnswer {}

/// The HTTP status a storage answered with, when `error`, from a
/// [`MediaBackend`], holds one.
pub fn http_status(error: &anyhow::Error) -> Option<u16> {
    match error.downcast_ref() {
        Some(UploadNewError::Rejected(error) | UploadNewError::Unknown(error)) => {
            http_status(error)
        }
        _ if error.is::<Denied>() => Some(403),
        _ => error
            .downcast_ref::<HttpAnswer>()
            .or_else(|| {
                let missing = error.downcast_ref::<std::io::Error>()?;
                missing.get_ref()?.downcast_ref()
            })
            .map(|answer| answer.status),
    }
}

/// The error of a read of a file that the storage does not have, shown as `cause`.
fn missing(cause: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> anyhow::Error {
    std::io::Error::new(std::io::ErrorKind::NotFound, cause).into()
}

/// Whether `error`, from [`MediaBackend::get`] or [`MediaBackend::rename`], says
/// that the storage does not have the file. After any other error it may have
/// it.
pub fn is_missing(error: &anyhow::Error) -> bool {
    let not_found = |error: &anyhow::Error| {
        error
            .downcast_ref::<std::io::Error>()
            .filter(|error| error.kind() == std::io::ErrorKind::NotFound)
            .map(|error| error.get_ref().is_some())
    };
    match error.downcast_ref() {
        // A rename also touches the folder of the new name. The system's own
        // error can be about that one; only [`missing`] adds a cause.
        Some(UploadNewError::Rejected(cause)) => not_found(cause) == Some(true),
        _ => not_found(error).is_some(),
    }
}

/// The error of a read that a remote storage does not permit, with its text.
#[derive(Debug)]
pub struct Denied(pub(crate) String);

impl std::fmt::Display for Denied {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Denied {}

/// Whether `error`, from [`MediaBackend::get`], is the answer 403. A remote
/// storage also gives it for a file that does not exist, when its key may not
/// list files, so the file may or may not be there.
pub fn is_denied(error: &anyhow::Error) -> bool {
    error.is::<Denied>()
}

/// Whether `error`, from a [`MediaBackend`], says that a request was cut off
/// because the storage took too long. The next one can take as long.
pub fn is_unanswered(error: &anyhow::Error) -> bool {
    match error.downcast_ref() {
        Some(UploadNewError::Rejected(error) | UploadNewError::Unknown(error)) => {
            is_unanswered(error)
        }
        _ => error.is::<tokio::time::error::Elapsed>(),
    }
}

/// Outcome of a variant-cache eviction pass (see
/// [`MediaBackend::enforce_variant_budget`]). All fields are zero when nothing
/// was scanned or evicted, which is also the value returned by the default
/// (no-op) trait implementation used by remote backends.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct VariantEvictionReport {
    /// Total bytes of all variant files found before any eviction.
    pub total_before: u64,
    /// Number of variant files deleted to get back under the low-water mark.
    pub evicted_files: u64,
    /// Total bytes reclaimed by the eviction.
    pub evicted_bytes: u64,
}

/// A bounded path to an encoded output after the API authorizes the caller.
pub enum OutputAccess {
    /// The local file service streams this canonical path and handles byte ranges.
    LocalFile(std::path::PathBuf),
    /// A short-lived S3 URL; the browser reads ranges directly from the object store.
    SignedUrl(String),
}

#[async_trait]
pub trait MediaBackend: Send + Sync {
    /// Filesystem directory owned by this backend, if it serves local files.
    /// Remote backends return None so a local replica cannot inherit their
    /// current metadata or visibility merely by sharing the same filename.
    fn local_directory(&self) -> Option<&Path> {
        None
    }

    /// Free bytes on the volume that holds this backend's stored originals,
    /// or `None` when the backend cannot measure it (remote storage) or the
    /// reading failed.
    async fn free_space(&self) -> Option<u64> {
        None
    }

    /// Upload a file, returning the created entry.
    async fn upload(&self, filename: &str, data: &[u8], content_type: &str) -> Result<MediaEntry>;

    /// Publish an original only if its destination does not already exist.
    /// Backends without atomic conditional writes reject this operation.
    async fn upload_new(
        &self,
        _filename: &str,
        _data: &[u8],
        _content_type: &str,
    ) -> std::result::Result<MediaEntry, UploadNewError> {
        Err(UploadNewError::Rejected(anyhow::anyhow!(
            "create-only uploads are unsupported by this backend"
        )))
    }

    /// Read a file's raw bytes by filename. For a file that is not there the
    /// error is one that [`is_missing`] recognises.
    async fn get(&self, filename: &str) -> Result<Vec<u8>>;

    /// [`Self::get`] for a caller that knows the file's size, if any is
    /// recorded. A remote storage gives a smaller file less time.
    async fn get_sized(&self, filename: &str, size: Option<u64>) -> Result<Vec<u8>> {
        let _ = size;
        self.get(filename).await
    }

    /// Resolve an encoded variant for streaming without loading its bytes.
    ///
    /// Call only after authorizing the job and deriving its exact variant path.
    async fn output_access(&self, _filename: &str, _expiry_secs: u32) -> Result<OutputAccess> {
        anyhow::bail!("streaming output is unsupported by this backend")
    }

    /// Delete a file by filename. An absent object is a successful no-op so
    /// retries and optional derivative cleanup are safe. Other failures must
    /// propagate; callers retain filename authority until cleanup is confirmed.
    async fn delete(&self, filename: &str) -> Result<()>;

    /// List all media entries.
    async fn list(&self) -> Result<Vec<MediaEntry>>;

    /// Rename/move a file from one path to another. Where
    /// [`Self::rename_copies`], the file under `from` stays, and the caller
    /// deletes it once nothing refers to it. An error that carries
    /// [`UploadNewError::Conflict`] or [`UploadNewError::Rejected`] moved
    /// nothing; after any other one the file can be in either place.
    async fn rename(&self, from: &str, to: &str) -> Result<MediaEntry>;

    /// [`Self::rename`] with the size of the file, see [`Self::get_sized`].
    async fn rename_sized(&self, from: &str, to: &str, size: Option<u64>) -> Result<MediaEntry> {
        let _ = size;
        self.rename(from, to).await
    }

    /// Whether [`Self::rename`] writes a copy and leaves the original, as an
    /// object storage without a rename does.
    fn rename_copies(&self) -> bool {
        false
    }

    /// Enforce a global ceiling on total variant-cache bytes.
    ///
    /// `max_bytes` is a high-water mark: when the total size of this backend's
    /// variant files (the regenerable `.variants/` outputs — avif/webp/jxl/
    /// mp4/av1/thumbnails/blender frames) exceeds it, the OLDEST variants (by
    /// file mtime) are evicted until the total is back under a low-water mark
    /// (90% of `max_bytes`), so it does not thrash on every subsequent write.
    /// `max_bytes == 0` disables the ceiling entirely (unlimited).
    ///
    /// Only ORIGINAL-derived variant files are ever deleted; original uploads
    /// are never touched. Variants are regenerable from the original media, so
    /// eviction is safe.
    ///
    /// The default implementation is a no-op returning an empty report: remote
    /// backends (S3) do not support local age-based eviction yet, because
    /// listing + mtime + delete semantics differ across providers. Only
    /// [`local::LocalBackend`] performs real eviction.
    async fn enforce_variant_budget(&self, _max_bytes: u64) -> Result<VariantEvictionReport> {
        Ok(VariantEvictionReport::default())
    }

    /// Mint a short-lived pre-signed GET URL for `filename`, or `None` if this
    /// backend serves through the app's own gated path (the local backend). Used
    /// for private media on object-store backends: the browser fetches the object
    /// directly with a time-limited signed URL, after the app has already
    /// authorized the access at mint time.
    async fn presigned_url(&self, filename: &str, expiry_secs: u32) -> Option<String> {
        let _ = (filename, expiry_secs);
        None
    }
}

pub use sakka_content::media_scope::{
    canonical_filename_for_variant, is_meta_path, is_scoped_path, scoped_prefix,
};

/// Check if a filename is a variant path produced by the convert pipeline.
///
/// Two forms are accepted:
/// - `.variants/{name}.{ext}` — flat (no space scope)
/// - `{space}/.variants/{name}.{ext}` — space-scoped
///
/// In both cases the final filename component must be non-empty, must not
/// contain slashes or backslashes, and must not itself start with `.` (so
/// `.variants/.hidden` is rejected). The space prefix, when present, must
/// be a valid slug (same rules as `is_scoped_path`). No path traversal is
/// possible because `..` or absolute components would require a segment
/// starting with `.` followed by something, and `.variants` is the only
/// `.`-prefixed segment we accept.
pub fn is_variant_path(name: &str) -> bool {
    use crate::variants::VARIANTS_DIR; // ".variants"

    // Flat: ".variants/{filename}"
    if let Some(rest) = name.strip_prefix(&format!("{}/", VARIANTS_DIR)) {
        // rest must be a simple non-empty filename
        return !rest.is_empty()
            && !rest.contains('/')
            && !rest.contains('\\')
            && !rest.contains('\0')
            && !rest.starts_with('.');
    }

    // Scoped: "{space}/.variants/{filename}"
    // Split on first '/' to get the space prefix.
    let Some((prefix, after_prefix)) = name.split_once('/') else {
        return false;
    };
    // Prefix must be a valid slug (same as is_scoped_path).
    if prefix.is_empty()
        || prefix.starts_with('_')
        || !prefix
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return false;
    }
    // after_prefix must be ".variants/{filename}"
    let Some(rest) = after_prefix.strip_prefix(&format!("{}/", VARIANTS_DIR)) else {
        return false;
    };
    !rest.is_empty()
        && !rest.contains('/')
        && !rest.contains('\\')
        && !rest.contains('\0')
        && !rest.starts_with('.')
}

/// Create a single backend from a named `BackendConfig`.
fn create_single_backend(
    name: &str,
    config: &BackendConfig,
    project_dir: &Path,
) -> Result<Arc<dyn MediaBackend>> {
    match config.backend_type.as_str() {
        "local" => Ok(Arc::new(local::LocalBackend::new(project_dir))),
        #[cfg(feature = "s3")]
        "s3" => s3::S3Backend::from_backend_config(config, name)
            .map(|b| Arc::new(b) as Arc<dyn MediaBackend>),
        #[cfg(not(feature = "s3"))]
        "s3" => {
            anyhow::bail!("S3 support not compiled in. Rebuild with `--features s3` to enable it.")
        }
        other => anyhow::bail!(
            "Unknown media backend type '{}' for backend '{}'. Use 'local' or 's3'.",
            other,
            name
        ),
    }
}

/// Create all named backends from the resolved config.
pub fn create_backends(
    config: &MediaConfig,
    project_dir: &Path,
) -> Result<HashMap<String, Arc<dyn MediaBackend>>> {
    let resolved = config.resolved_backends();
    let mut backends = HashMap::new();
    for (name, bc) in &resolved {
        let backend = create_single_backend(name, bc, project_dir)?;
        backends.insert(name.clone(), backend);
    }
    if backends.is_empty() {
        anyhow::bail!("No media backends configured");
    }
    Ok(backends)
}

/// Legacy: create a single backend from flat `MediaConfig` fields.
pub fn create_backend(config: &MediaConfig, project_dir: &Path) -> Result<Arc<dyn MediaBackend>> {
    match config.backend.as_str() {
        "local" => Ok(Arc::new(local::LocalBackend::new(project_dir))),
        #[cfg(feature = "s3")]
        "s3" => s3::S3Backend::new(config).map(|b| Arc::new(b) as Arc<dyn MediaBackend>),
        #[cfg(not(feature = "s3"))]
        "s3" => {
            anyhow::bail!("S3 support not compiled in. Rebuild with `--features s3` to enable it.")
        }
        other => anyhow::bail!("Unknown media backend: '{}'. Use 'local' or 's3'.", other),
    }
}

#[cfg(test)]
mod backend_kind_tests {
    use super::*;

    #[test]
    fn backend_kind_serialization() {
        assert_eq!(
            serde_json::to_string(&BackendKind::Local).unwrap(),
            "\"local\""
        );
        assert_eq!(serde_json::to_string(&BackendKind::S3).unwrap(), "\"s3\"");
    }

    #[test]
    fn backend_kind_from_config_type_known_values() {
        assert_eq!(BackendKind::from_config_type("local"), BackendKind::Local);
        assert_eq!(BackendKind::from_config_type("s3"), BackendKind::S3);
    }

    #[test]
    fn backend_kind_from_config_type_unknown_defaults_to_local() {
        assert_eq!(BackendKind::from_config_type("nope"), BackendKind::Local);
        assert_eq!(BackendKind::from_config_type(""), BackendKind::Local);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sakka_content::config::{BackendConfig, MediaConfig};
    use std::collections::{HashMap, HashSet};

    /// Longest wait for a call that a test only expects to finish: a call that
    /// never returns fails the test after this long. It does not measure speed,
    /// which depends on the machine and its load; a test that checks speed uses
    /// its own bound. Same value as `sakka_db::test_support::HANG_LIMIT`.
    pub(crate) const HANG_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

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

    // --- Scoped path tests ---

    #[test]
    fn scoped_path_valid() {
        assert!(is_scoped_path("blog/photo.png"));
        assert!(is_scoped_path("wiki-karryns/map.jpg"));
        assert!(is_scoped_path("my_space/file.txt"));
        assert!(is_scoped_path("space123/image.webp"));
    }

    #[test]
    fn scoped_path_rejects_flat_files() {
        assert!(!is_scoped_path("photo.png"));
        assert!(!is_scoped_path("file.txt"));
        assert!(!is_scoped_path(""));
    }

    #[test]
    fn scoped_path_rejects_nested() {
        assert!(!is_scoped_path("blog/sub/photo.png"));
        assert!(!is_scoped_path("a/b/c.txt"));
    }

    #[test]
    fn scoped_path_rejects_meta_and_underscore_prefix() {
        // _meta/ paths are handled separately; all _-prefixed dirs reserved
        assert!(!is_scoped_path("_meta/categories/icon.png"));
        assert!(!is_scoped_path("_meta/icon.png"));
        assert!(!is_scoped_path("_system/file.txt"));
        assert!(!is_scoped_path("_private/file.txt"));
    }

    #[test]
    fn scoped_path_rejects_invalid_prefix() {
        assert!(!is_scoped_path("/photo.png"));
        assert!(!is_scoped_path("../photo.png"));
        assert!(!is_scoped_path("spa ce/photo.png"));
        assert!(!is_scoped_path("sp.ace/photo.png"));
    }

    #[test]
    fn scoped_path_rejects_invalid_filename() {
        assert!(!is_scoped_path("blog/"));
        assert!(!is_scoped_path("blog/.hidden"));
        assert!(!is_scoped_path("blog/file\0.png"));
    }

    #[test]
    fn scoped_prefix_extracts_space() {
        assert_eq!(scoped_prefix("blog/photo.png"), Some("blog"));
        assert_eq!(scoped_prefix("wiki-karryns/map.jpg"), Some("wiki-karryns"));
        assert_eq!(scoped_prefix("photo.png"), None);
        assert_eq!(scoped_prefix("_meta/categories/icon.png"), None);
    }

    #[test]
    fn local_backend_names_lists_local_backends_only() {
        let config = MediaConfig {
            backends: HashMap::from([
                (
                    "a".into(),
                    BackendConfig {
                        backend_type: "local".into(),
                        endpoint: None,
                        bucket: None,
                        region: None,
                        access_key: None,
                        secret_key: None,
                        public_url: None,
                        path_style: false,
                    },
                ),
                (
                    "b".into(),
                    BackendConfig {
                        backend_type: "s3".into(),
                        endpoint: None,
                        bucket: None,
                        region: None,
                        access_key: None,
                        secret_key: None,
                        public_url: None,
                        path_style: false,
                    },
                ),
            ]),
            ..MediaConfig::default()
        };

        assert_eq!(
            local_backend_names(&config),
            HashSet::from(["a".to_string()])
        );
        assert_eq!(
            local_backend_names(&MediaConfig::default()),
            HashSet::from(["local".to_string()])
        );
    }

    #[test]
    fn local_backend_names_are_the_backends_storing_in_the_media_folder() {
        let project = tempfile::tempdir().unwrap();
        let config = MediaConfig {
            backends: HashMap::from([
                (
                    "a".into(),
                    BackendConfig {
                        backend_type: "local".into(),
                        endpoint: None,
                        bucket: None,
                        region: None,
                        access_key: None,
                        secret_key: None,
                        public_url: None,
                        path_style: false,
                    },
                ),
                (
                    "c".into(),
                    BackendConfig {
                        backend_type: "local".into(),
                        endpoint: None,
                        bucket: None,
                        region: None,
                        access_key: None,
                        secret_key: None,
                        public_url: None,
                        path_style: false,
                    },
                ),
            ]),
            ..MediaConfig::default()
        };
        #[cfg(feature = "s3")]
        let mut config = config;
        #[cfg(feature = "s3")]
        config.backends.insert(
            "b".into(),
            BackendConfig {
                backend_type: "s3".into(),
                endpoint: Some("http://127.0.0.1:9".into()),
                bucket: Some("test-bucket".into()),
                region: Some("us-east-1".into()),
                access_key: Some("test-access".into()),
                secret_key: Some("test-secret".into()),
                public_url: Some("http://127.0.0.1:9/media".into()),
                path_style: true,
            },
        );

        let backends = create_backends(&config, project.path()).unwrap();
        let local_names = local_backend_names(&config);
        for (name, backend) in backends {
            assert_eq!(
                local_names.contains(&name),
                backend.local_directory() == Some(project.path().join("media").as_path()),
                "backend {name}"
            );
        }
    }

    // --- Variant path tests ---

    #[test]
    fn variant_path_valid_flat() {
        assert!(is_variant_path(".variants/photo.png.avif"));
        assert!(is_variant_path(".variants/image.jpg.webp"));
        assert!(is_variant_path(".variants/doc.png.jxl"));
    }

    #[test]
    fn variant_path_valid_scoped() {
        assert!(is_variant_path("blog/.variants/photo.png.webp"));
        assert!(is_variant_path("wiki-karryns/.variants/map.jpg.webp"));
        assert!(is_variant_path("my_space/.variants/cover.png.avif"));
    }

    #[test]
    fn variant_path_rejects_traversal() {
        assert!(!is_variant_path(".variants/../../etc/passwd"));
        assert!(!is_variant_path("a/.variants/../../x"));
    }

    #[test]
    fn variant_path_rejects_empty_filename() {
        assert!(!is_variant_path(".variants/"));
        assert!(!is_variant_path("blog/.variants/"));
    }

    #[test]
    fn variant_path_rejects_hidden_filename() {
        assert!(!is_variant_path(".variants/.hidden"));
        assert!(!is_variant_path("blog/.variants/.hidden"));
    }

    #[test]
    fn variant_path_rejects_bare_prefix_only() {
        // ".variants" without a trailing slash and filename
        assert!(!is_variant_path(".variants"));
    }

    #[test]
    fn variant_path_rejects_underscore_prefix_scope() {
        // A space slug starting with '_' is reserved — must be rejected.
        assert!(!is_variant_path("_meta/.variants/x.webp"));
        assert!(!is_variant_path("_system/.variants/x.avif"));
    }

    #[test]
    fn variant_path_rejects_extra_nesting() {
        // Only one level of nesting after .variants/ is allowed (no slashes in the filename).
        assert!(!is_variant_path("blog/.variants/sub/deep.webp"));
        assert!(!is_variant_path(".variants/sub/deep.webp"));
    }

    #[test]
    fn variant_path_rejects_backslash() {
        assert!(!is_variant_path("blog/.variants/file\\x.webp"));
        assert!(!is_variant_path(".variants/file\\x.avif"));
    }

    #[test]
    fn variant_path_rejects_nul_byte() {
        assert!(!is_variant_path(".variants/a\0b"));
        assert!(!is_variant_path("blog/.variants/a\0b.webp"));
    }

    #[test]
    fn variant_path_rejects_dot_segments() {
        assert!(!is_variant_path(".variants/."));
        assert!(!is_variant_path(".variants/.."));
        assert!(!is_variant_path("blog/.variants/."));
        assert!(!is_variant_path("blog/.variants/.."));
    }

    #[test]
    fn variant_path_rejects_plain_paths() {
        // Ordinary media paths are not variant paths.
        assert!(!is_variant_path("photo.png"));
        assert!(!is_variant_path("blog/photo.png"));
    }

    mod proptests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn is_meta_path_never_panics(s in "\\PC*") {
                let _ = is_meta_path(&s);
            }

            #[test]
            fn is_scoped_path_never_panics(s in "\\PC*") {
                let _ = is_scoped_path(&s);
            }

            #[test]
            fn is_variant_path_never_panics(s in "\\PC*") {
                let _ = is_variant_path(&s);
            }

            #[test]
            fn meta_and_scoped_mutually_exclusive(s in "\\PC*") {
                // A path cannot be both _meta and scoped
                prop_assert!(!(is_meta_path(&s) && is_scoped_path(&s)));
            }

            #[test]
            fn meta_path_always_starts_with_prefix(s in "\\PC*") {
                if is_meta_path(&s) {
                    prop_assert!(s.starts_with("_meta/"));
                }
            }

            #[test]
            fn scoped_path_has_exactly_one_slash(s in "\\PC*") {
                if is_scoped_path(&s) {
                    prop_assert_eq!(s.matches('/').count(), 1);
                }
            }

            #[test]
            fn scoped_path_rejects_underscore_prefix(prefix in "_[a-z]{1,10}", file in "[a-z]{1,10}\\.[a-z]{2,4}") {
                let path = format!("{}/{}", prefix, file);
                prop_assert!(!is_scoped_path(&path));
            }

            #[test]
            fn variant_path_true_implies_contains_variants_dir(s in "\\PC*") {
                if is_variant_path(&s) {
                    prop_assert!(s.contains(".variants/"),
                        "is_variant_path returned true but '.variants/' not in: {:?}", s);
                }
            }

            #[test]
            fn variant_path_true_implies_no_dotdot_segment(s in "\\PC*") {
                if is_variant_path(&s) {
                    // No path segment may be ".." — traversal is impossible.
                    for seg in s.split('/') {
                        prop_assert_ne!(seg, "..",
                            "is_variant_path returned true but '..' segment found in: {:?}", s);
                    }
                }
            }
        }
    }
}
