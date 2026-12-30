//! Local media storage and variant retention tests.

use super::*;
use tempfile::TempDir;

mod create_only;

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

    backend.upload("a.txt", b"aaa", "text/plain").await.unwrap();
    backend.upload("b.txt", b"bbb", "text/plain").await.unwrap();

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

    backend.upload("a.txt", b"aaa", "text/plain").await.unwrap();
    backend.upload("b.txt", b"bbb", "text/plain").await.unwrap();
    backend.upload("c.txt", b"ccc", "text/plain").await.unwrap();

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
async fn delete_nonexistent_is_idempotent() {
    let (_tmp, backend) = setup();

    backend.delete("nope.txt").await.unwrap();
}

#[tokio::test]
async fn a_name_too_long_to_store_is_absent_and_not_accepted_for_a_new_file() {
    let (tmp, backend) = setup();
    std::fs::create_dir_all(tmp.path().join("media/.variants")).unwrap();
    let long = "w".repeat(300);
    for name in [format!("{long}.png"), format!(".variants/{long}.png.webp")] {
        backend.delete(&name).await.unwrap();
        let error = backend.get(&name).await.unwrap_err();
        assert!(crate::is_missing(&error), "{error:#}");
        let checked = crate::local_identity::validate(&backend, &name).await;
        assert!(checked.is_err(), "{name}");
    }
}

#[tokio::test]
async fn only_the_missing_source_of_a_rename_is_a_missing_file() {
    let (tmp, backend) = setup();
    std::fs::create_dir_all(tmp.path().join("media")).unwrap();
    let too_long = format!("{}.png", "w".repeat(300));
    for name in ["nope.png", "blog/one/nope.png", &too_long] {
        let error = backend.rename(name, "new.png").await.unwrap_err();
        assert!(crate::is_missing(&error), "{name}: {error:#}");
    }
    #[cfg(unix)]
    {
        let outside = tmp.path().join("outside.png");
        std::fs::write(&outside, b"outside").unwrap();
        std::os::unix::fs::symlink(&outside, tmp.path().join("media/link.png")).unwrap();
        let error = backend.rename("link.png", "new.png").await.unwrap_err();
        assert!(!crate::is_missing(&error), "{error:#}");
    }
    let gone = std::io::Error::from_raw_os_error(2);
    assert_eq!(gone.kind(), std::io::ErrorKind::NotFound);
    let gone = UploadNewError::with_text(UploadNewError::Rejected, gone.into());
    assert!(!crate::is_missing(&gone), "{gone}");
}

#[tokio::test]
async fn delete_directory_is_not_reported_as_confirmed_cleanup() {
    let (tmp, backend) = setup();
    std::fs::create_dir_all(tmp.path().join("media/directory.png")).unwrap();
    assert!(backend.delete("directory.png").await.is_err());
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

    let written = std::fs::read(tmp.path().join("media/_meta/categories/gameplay.png")).unwrap();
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

    backend
        .upload("hello.txt", b"hello world", "text/plain")
        .await
        .unwrap();
    let data = backend.get("hello.txt").await.unwrap();
    assert_eq!(data, b"hello world");
}

#[tokio::test]
async fn get_meta_path() {
    let (_tmp, backend) = setup();

    backend
        .upload("_meta/categories/icon.png", b"icon-data", "image/png")
        .await
        .unwrap();
    let data = backend.get("_meta/categories/icon.png").await.unwrap();
    assert_eq!(data, b"icon-data");
}

#[tokio::test]
async fn get_nonexistent_returns_error() {
    let (tmp, backend) = setup();
    let folder = crate::variants::thumbnail_path("clip.mov");
    std::fs::create_dir_all(tmp.path().join("media").join(&folder)).unwrap();
    for name in ["nope.txt", "news/nope.txt", folder.as_str()] {
        let error = backend.get(name).await.unwrap_err();
        assert!(crate::is_missing(&error), "{name}");
        assert_eq!(error.to_string(), format!("File not found: {name}"));
    }
    let error = backend.get("..").await.unwrap_err();
    assert!(!crate::is_missing(&error));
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

    backend
        .upload("blog/photo.png", b"img", "image/png")
        .await
        .unwrap();
    let data = backend.get("blog/photo.png").await.unwrap();
    assert_eq!(data, b"img");
}

#[tokio::test]
async fn delete_scoped_path() {
    let (tmp, backend) = setup();

    backend
        .upload("blog/photo.png", b"img", "image/png")
        .await
        .unwrap();
    backend.delete("blog/photo.png").await.unwrap();
    assert!(!tmp.path().join("media/blog/photo.png").exists());
}

#[tokio::test]
async fn list_includes_scoped_files() {
    let (_tmp, backend) = setup();

    backend
        .upload("root.png", b"img", "image/png")
        .await
        .unwrap();
    backend
        .upload("blog/photo.png", b"img", "image/png")
        .await
        .unwrap();
    backend
        .upload("wiki/map.png", b"img", "image/png")
        .await
        .unwrap();

    let entries = backend.list().await.unwrap();
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert!(names.contains(&"root.png"));
    assert!(names.contains(&"blog/photo.png"));
    assert!(names.contains(&"wiki/map.png"));
}

#[tokio::test]
async fn list_does_not_recurse_into_space_subdirs() {
    let (tmp, backend) = setup();

    backend
        .upload("blog/photo.png", b"img", "image/png")
        .await
        .unwrap();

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

    backend
        .upload("photo.png", b"img", "image/png")
        .await
        .unwrap();
    let entry = backend.rename("photo.png", "blog/photo.png").await.unwrap();

    assert_eq!(entry.name, "blog/photo.png");
    assert_eq!(entry.url, "/media/blog/photo.png");
    assert!(!tmp.path().join("media/photo.png").exists());
    assert!(tmp.path().join("media/blog/photo.png").exists());
}

#[tokio::test]
async fn rename_scoped_to_flat() {
    let (tmp, backend) = setup();

    backend
        .upload("blog/photo.png", b"img", "image/png")
        .await
        .unwrap();
    let entry = backend.rename("blog/photo.png", "photo.png").await.unwrap();

    assert_eq!(entry.name, "photo.png");
    assert!(!tmp.path().join("media/blog/photo.png").exists());
    assert!(tmp.path().join("media/photo.png").exists());
}

#[tokio::test]
async fn rename_between_spaces() {
    let (tmp, backend) = setup();

    backend
        .upload("blog/photo.png", b"img", "image/png")
        .await
        .unwrap();
    let entry = backend
        .rename("blog/photo.png", "wiki/photo.png")
        .await
        .unwrap();

    assert_eq!(entry.name, "wiki/photo.png");
    assert!(!tmp.path().join("media/blog/photo.png").exists());
    assert!(tmp.path().join("media/wiki/photo.png").exists());
}

#[tokio::test]
async fn rename_updates_manifest() {
    let (_tmp, backend) = setup();

    backend
        .upload("photo.png", b"img", "image/png")
        .await
        .unwrap();
    backend.rename("photo.png", "blog/photo.png").await.unwrap();

    let manifest = backend.load_manifest();
    assert!(!manifest.files.contains_key("photo.png"));
    assert!(manifest.files.contains_key("blog/photo.png"));
}

#[tokio::test]
async fn rename_nonexistent_fails() {
    let (_tmp, backend) = setup();
    let error = backend
        .rename("nope.png", "blog/nope.png")
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "Source file not found: nope.png");
    assert!(matches!(
        error.downcast_ref(),
        Some(UploadNewError::Rejected(_))
    ));
}

#[tokio::test]
async fn rename_that_moved_the_file_and_failed_is_unknown() {
    let (tmp, backend) = setup();
    backend.upload("a.png", b"a", "image/png").await.unwrap();
    // A folder in place of the manifest, which cannot be written then.
    let media = tmp.path().join("media");
    let manifest = media.join(".manifest.json");
    std::fs::remove_file(&manifest).unwrap();
    std::fs::create_dir(&manifest).unwrap();
    let error = backend.rename("a.png", "b.png").await.unwrap_err();
    assert!(matches!(
        error.downcast_ref(),
        Some(UploadNewError::Unknown(_))
    ));
    assert!(media.join("b.png").exists());
}

#[tokio::test]
async fn rename_to_existing_fails() {
    let (_tmp, backend) = setup();

    backend.upload("a.png", b"a", "image/png").await.unwrap();
    backend
        .upload("blog/b.png", b"b", "image/png")
        .await
        .unwrap();

    let error = backend.rename("a.png", "blog/b.png").await.unwrap_err();
    assert!(error.to_string().contains("already exists"));
    assert!(matches!(
        error.downcast_ref(),
        Some(UploadNewError::Conflict)
    ));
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
    let on_disk = tmp
        .path()
        .join("media")
        .join("blog")
        .join(".variants")
        .join("photo.png.webp");
    assert!(
        on_disk.exists(),
        "variant must be stored at subdirectory path, not flattened"
    );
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
    let on_disk = tmp
        .path()
        .join("media")
        .join(".variants")
        .join("photo.png.avif");
    assert!(
        on_disk.exists(),
        "flat variant must be stored inside .variants/ subdir"
    );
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
    backend
        .upload("blog/photo.png", &[0u8; 100], "image/png")
        .await
        .unwrap();

    // Five 100-byte variants, oldest → newest. Mixed flat + scoped forms.
    // Order below is by intended age (oldest first).
    let variants = [
        ("blog/.variants/photo.png.webp", 1000u64), // oldest
        (".variants/a.png.webp", 1001),
        (".variants/b.png.avif", 1002),
        ("blog/.variants/c.png.avif", 1003),
        ("blog/.variants/d.png.jxl", 1004), // newest
    ];
    for (rel, _) in &variants {
        backend
            .upload(rel, &[0u8; 100], "image/webp")
            .await
            .unwrap();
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
    assert!(
        !media_abs(&tmp, "blog/.variants/photo.png.webp").exists(),
        "oldest must be evicted"
    );
    assert!(
        !media_abs(&tmp, ".variants/a.png.webp").exists(),
        "2nd-oldest must be evicted"
    );
    // The 3 NEWEST survive.
    assert!(
        media_abs(&tmp, ".variants/b.png.avif").exists(),
        "newer variant must survive"
    );
    assert!(
        media_abs(&tmp, "blog/.variants/c.png.avif").exists(),
        "newer variant must survive"
    );
    assert!(
        media_abs(&tmp, "blog/.variants/d.png.jxl").exists(),
        "newest variant must survive"
    );
    // The ORIGINAL is NEVER touched.
    assert!(
        media_abs(&tmp, "blog/photo.png").exists(),
        "original media must never be evicted"
    );
    assert_eq!(backend.get("blog/photo.png").await.unwrap(), vec![0u8; 100]);

    // The manifest no longer references the evicted variants (no orphan growth).
    let manifest = backend.load_manifest();
    assert!(!manifest.files.contains_key("blog/.variants/photo.png.webp"));
    assert!(!manifest.files.contains_key(".variants/a.png.webp"));
    assert!(
        manifest.files.contains_key("blog/.variants/d.png.jxl"),
        "surviving variant kept in manifest"
    );
    assert!(
        manifest.files.contains_key("blog/photo.png"),
        "original kept in manifest"
    );
}

/// With the ceiling unset/0, no eviction ever happens (unlimited) — existing
/// installs must not suddenly start evicting.
#[tokio::test]
async fn enforce_variant_budget_zero_is_unlimited_no_eviction() {
    let (tmp, backend) = setup();

    backend
        .upload("blog/photo.png", &[0u8; 100], "image/png")
        .await
        .unwrap();
    let variants = [
        ("blog/.variants/photo.png.webp", 1000u64),
        (".variants/a.png.webp", 1001),
        (".variants/b.png.avif", 1002),
    ];
    for (rel, _) in &variants {
        backend
            .upload(rel, &[0u8; 100], "image/webp")
            .await
            .unwrap();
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
        assert!(
            media_abs(&tmp, rel).exists(),
            "variant must survive under unlimited ceiling: {rel}"
        );
    }
}

#[tokio::test]
async fn output_access_requires_a_contained_variant_file() {
    let (tmp, backend) = setup();
    let variant = "blog/.variants/movie.encode-123.mp4";
    backend
        .upload(variant, b"encoded", "video/mp4")
        .await
        .unwrap();

    let OutputAccess::LocalFile(path) = backend.output_access(variant, 60).await.unwrap() else {
        panic!("local outputs must stream through a file");
    };
    assert_eq!(
        path,
        std::fs::canonicalize(media_abs(&tmp, variant)).unwrap()
    );
    assert!(
        backend
            .output_access("blog/original.mp4", 60)
            .await
            .is_err()
    );
    assert!(
        backend
            .output_access("blog/.variants/../original.mp4", 60)
            .await
            .is_err()
    );
    assert!(
        backend
            .output_access("blog/.variants/missing.mp4", 60)
            .await
            .is_err()
    );
}

#[cfg(unix)]
#[tokio::test]
async fn output_access_rejects_variant_symlink_outside_media_root() {
    let (tmp, backend) = setup();
    let outside = tmp.path().join("outside.mp4");
    std::fs::write(&outside, b"private").unwrap();
    let variant = "blog/.variants/escape.mp4";
    let link = media_abs(&tmp, variant);
    std::fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(outside, link).unwrap();
    assert!(backend.output_access(variant, 60).await.is_err());
}

#[cfg(windows)]
#[tokio::test]
async fn output_access_rejects_variant_symlink_outside_media_root() {
    let (tmp, backend) = setup();
    let outside = tmp.path().join("outside.mp4");
    std::fs::write(&outside, b"private").unwrap();
    let variant = "blog/.variants/escape.mp4";
    let link = media_abs(&tmp, variant);
    std::fs::create_dir_all(link.parent().unwrap()).unwrap();
    match std::os::windows::fs::symlink_file(outside, link) {
        Ok(()) => assert!(backend.output_access(variant, 60).await.is_err()),
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            eprintln!("symlink test unavailable without Windows Developer Mode");
        }
        Err(error) => panic!("could not create test symlink: {error}"),
    }
}
