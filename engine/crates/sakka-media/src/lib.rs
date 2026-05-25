pub mod convert;
pub mod local;
#[cfg(feature = "s3")]
pub mod s3;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use async_trait::async_trait;
use serde::Serialize;

use sakka_content::config::{BackendConfig, MediaConfig};

/// Discriminator for the underlying backend type. The wire format
/// (Serialize) maps to lowercase strings `"local"` / `"s3"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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

    /// Read a file's raw bytes by filename.
    async fn get(&self, filename: &str) -> Result<Vec<u8>>;

    /// Delete a file by filename.
    async fn delete(&self, filename: &str) -> Result<()>;

    /// List all media entries.
    async fn list(&self) -> Result<Vec<MediaEntry>>;

    /// Rename/move a file from one path to another.
    async fn rename(&self, from: &str, to: &str) -> Result<MediaEntry>;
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

/// Check if a filename uses a space-scoped path: `{space-slug}/filename.ext`.
/// Allows exactly one level of nesting where the prefix is a valid slug
/// (lowercase alphanumeric, hyphens, underscores — no dots, no spaces).
pub fn is_scoped_path(name: &str) -> bool {
    let Some((prefix, rest)) = name.split_once('/') else {
        return false;
    };
    // Prefix must be a valid slug: non-empty, alphanumeric + hyphens + underscores.
    // Reject _meta (handled by is_meta_path) and any prefix starting with '_'.
    if prefix.is_empty() || prefix.starts_with('_') || !prefix.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return false;
    }
    // Rest must be a simple filename: non-empty, no slashes, no backslashes,
    // no null bytes, doesn't start with '.'
    if rest.is_empty() || rest.contains('/') || rest.contains('\\') || rest.contains('\0') || rest.starts_with('.') {
        return false;
    }
    true
}

/// Extract the space prefix from a scoped path, if any.
/// Returns `Some("blog")` for `"blog/photo.png"`, `None` for `"photo.png"`.
pub fn scoped_prefix(name: &str) -> Option<&str> {
    if is_scoped_path(name) {
        name.split_once('/').map(|(prefix, _)| prefix)
    } else {
        None
    }
}

/// Map a media path to its canonical (original) filename candidates when the
/// path refers to a variant produced by the convert pipeline.
///
/// Variants (`.avif`, `.webp`, `.jxl`) are derived from `.png` or `.jpg`
/// originals; the source extension isn't recoverable from the variant alone,
/// so this returns both candidates. Callers (e.g. the `serve_media` privacy
/// gate) try each in turn.
///
/// For non-variant paths, returns a single-element vec with the path itself.
pub fn canonical_filename_for_variant(path: &str) -> Vec<String> {
    let lower = path.to_ascii_lowercase();
    for variant_ext in &[".avif", ".webp", ".jxl"] {
        if lower.ends_with(variant_ext) {
            let stem = &path[..path.len() - variant_ext.len()];
            return vec![format!("{}.png", stem), format!("{}.jpg", stem)];
        }
    }
    vec![path.to_string()]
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
        "s3" => anyhow::bail!(
            "S3 support not compiled in. Rebuild with `--features s3` to enable it."
        ),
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

#[cfg(test)]
mod backend_kind_tests {
    use super::*;

    #[test]
    fn backend_kind_serialization() {
        assert_eq!(serde_json::to_string(&BackendKind::Local).unwrap(), "\"local\"");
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
        }
    }
}

#[cfg(test)]
mod canonical_variant_tests {
    use super::canonical_filename_for_variant;

    #[test]
    fn original_returned_as_is_for_png() {
        assert_eq!(
            canonical_filename_for_variant("notes/cover.png"),
            vec!["notes/cover.png".to_string()]
        );
    }

    #[test]
    fn original_returned_as_is_for_jpg() {
        assert_eq!(
            canonical_filename_for_variant("blog/photo.jpg"),
            vec!["blog/photo.jpg".to_string()]
        );
    }

    #[test]
    fn avif_variant_returns_png_and_jpg_candidates() {
        assert_eq!(
            canonical_filename_for_variant("notes/cover.avif"),
            vec!["notes/cover.png".to_string(), "notes/cover.jpg".to_string()]
        );
    }

    #[test]
    fn webp_variant_returns_png_and_jpg_candidates() {
        assert_eq!(
            canonical_filename_for_variant("blog/photo.webp"),
            vec!["blog/photo.png".to_string(), "blog/photo.jpg".to_string()]
        );
    }

    #[test]
    fn jxl_variant_returns_png_and_jpg_candidates() {
        assert_eq!(
            canonical_filename_for_variant("notes/cover.jxl"),
            vec!["notes/cover.png".to_string(), "notes/cover.jpg".to_string()]
        );
    }

    #[test]
    fn unscoped_variant_resolves() {
        assert_eq!(
            canonical_filename_for_variant("photo.avif"),
            vec!["photo.png".to_string(), "photo.jpg".to_string()]
        );
    }

    #[test]
    fn unknown_extension_returned_as_is() {
        assert_eq!(
            canonical_filename_for_variant("notes/doc.pdf"),
            vec!["notes/doc.pdf".to_string()]
        );
    }
}
