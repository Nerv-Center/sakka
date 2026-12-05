use std::io;
use std::path::Path;
use std::sync::Arc;

use axum::extract::State;
use axum::response::Json;
use fs2::available_space;
use serde::Serialize;

use crate::api::ApiError;
use crate::serve::AppState;

#[derive(Serialize, schemars::JsonSchema)]
pub struct DiskUsage {
    /// Size of the uploaded files in the media directory in bytes, image variants and the manifest left out; null when it could not be read.
    pub media_bytes: Option<u64>,
    /// Size of the image variants and the `.manifest.json` index in the media directory in bytes; null when it could not be read.
    pub media_derived_bytes: Option<u64>,
    /// Size of the content directory in bytes; null when it could not be read.
    pub content_bytes: Option<u64>,
    /// Size of the build output directory in bytes; null when it could not be read.
    pub output_bytes: Option<u64>,
    /// Size of the database files in bytes; null when it could not be read.
    pub db_bytes: Option<u64>,
    /// Total of the measured sizes; sizes that were not measured are left out.
    pub total_bytes: u64,
    /// Free space on the disk volume in bytes; null when it could not be read.
    pub disk_free: Option<u64>,
    /// Upload cap in bytes; null when no cap is set.
    pub upload_cap_bytes: Option<u64>,
    /// Bytes of original uploads on the site.
    pub upload_bytes: u64,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct MediaTypeBreakdown {
    pub images: u64,
    pub video: u64,
    pub audio: u64,
    pub other: u64,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct BackendStats {
    pub name: String,
    pub file_count: u64,
    pub total_bytes: u64,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct StatsResponse {
    pub disk: DiskUsage,
    pub media_types: MediaTypeBreakdown,
    pub media_file_count: u64,
    pub backends: Vec<BackendStats>,
}

/// The filesystem calls the storage figures come from. `get_stats` uses
/// `LOCAL_DISK`; tests substitute calls that fail.
#[derive(Clone, Copy)]
struct DiskCalls {
    read_dir: fn(&Path) -> io::Result<std::fs::ReadDir>,
    available_space: fn(&Path) -> io::Result<u64>,
}

const LOCAL_DISK: DiskCalls = DiskCalls {
    read_dir: |path| std::fs::read_dir(path),
    available_space: |path| available_space(path),
};

pub async fn get_stats(
    State(state): State<Arc<AppState>>,
) -> Result<Json<StatsResponse>, ApiError> {
    let upload_limits = crate::api::media::load_limits(&state.pool)
        .await
        .map_err(crate::api::media::upload_limits_error)?;
    let upload_bytes = sakka_db::media::upload_limits::site_used(&state.pool).await?;
    let upload_cap_bytes =
        (upload_limits.site_cap_bytes > 0).then_some(upload_limits.site_cap_bytes);

    // Walking the folders and querying free space block the thread, so they
    // run on the blocking pool rather than an async worker.
    let project_dir = state.project_dir.clone();
    let output_dir = state.output_dir.clone();
    let disk = tokio::task::spawn_blocking(move || {
        measure_disk(
            &project_dir,
            &output_dir,
            upload_cap_bytes,
            upload_bytes,
            LOCAL_DISK,
        )
    })
    .await?;

    // Media type breakdown from database
    let rows = sakka_db::media::list(&state.pool, 10_000, 0)
        .await
        .unwrap_or_default();

    let mut images: u64 = 0;
    let mut video: u64 = 0;
    let mut audio: u64 = 0;
    let mut other: u64 = 0;
    let mut file_count: u64 = 0;
    let mut backend_map: std::collections::HashMap<String, (u64, u64)> =
        std::collections::HashMap::new();

    for row in &rows {
        file_count += 1;
        let size = row.size as u64;
        let ct = &row.content_type;
        if ct.starts_with("image/") {
            images += size;
        } else if ct.starts_with("video/") {
            video += size;
        } else if ct.starts_with("audio/") {
            audio += size;
        } else {
            other += size;
        }
        let entry = backend_map.entry(row.backend.clone()).or_default();
        entry.0 += 1;
        entry.1 += size;
    }

    let mut backends: Vec<BackendStats> = backend_map
        .into_iter()
        .map(|(name, (count, bytes))| BackendStats {
            name,
            file_count: count,
            total_bytes: bytes,
        })
        .collect();
    backends.sort_by(|a, b| a.name.cmp(&b.name));

    Ok(Json(StatsResponse {
        disk,
        media_types: MediaTypeBreakdown {
            images,
            video,
            audio,
            other,
        },
        media_file_count: file_count,
        backends,
    }))
}

/// Reads the storage figures from the filesystem. Blocking: it walks the
/// media, content and build folders and queries the volume's free space.
fn measure_disk(
    project_dir: &Path,
    output_dir: &Path,
    upload_cap_bytes: Option<u64>,
    upload_bytes: u64,
    calls: DiskCalls,
) -> DiskUsage {
    let media = split_dir_size(&project_dir.join("media"), "", calls, is_derived_media);
    let media_bytes = media.map(|size| size.other);
    let media_derived_bytes = media.map(|size| size.matched);
    let content_bytes = dir_size(&project_dir.join("content"), calls);
    let output_bytes = dir_size(output_dir, calls);
    let db_bytes = sakka_db::disk_bytes(project_dir);
    let total_bytes = [
        media_bytes,
        media_derived_bytes,
        content_bytes,
        output_bytes,
        db_bytes,
    ]
    .into_iter()
    .flatten()
    .sum();
    let disk_free = (calls.available_space)(project_dir).ok();
    DiskUsage {
        media_bytes,
        media_derived_bytes,
        content_bytes,
        output_bytes,
        db_bytes,
        total_bytes,
        disk_free,
        upload_cap_bytes,
        upload_bytes,
    }
}

/// Bytes of the files under a folder: those whose path a test matched, and the rest.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct SplitSize {
    matched: u64,
    other: u64,
}

/// Bytes of the files under `path`, split by a test on each file's
/// `/`-joined path relative to that folder. A folder that does not exist
/// holds nothing. `None` when an entry could not be read: the files that
/// could be read would understate the folder.
fn split_dir_size(
    path: &Path,
    prefix: &str,
    calls: DiskCalls,
    matches: fn(&str) -> bool,
) -> Option<SplitSize> {
    let entries = match (calls.read_dir)(path) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Some(SplitSize::default()),
        Err(_) => return None,
    };
    let mut size = SplitSize::default();
    for entry in entries {
        let entry = entry.ok()?;
        let meta = match entry.metadata() {
            Ok(meta) => meta,
            // Deleted while the walk ran, e.g. by a build replacing its output.
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return None,
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        if meta.is_file() {
            if matches(&rel) {
                size.matched += meta.len();
            } else {
                size.other += meta.len();
            }
        } else if meta.is_dir() {
            let nested = split_dir_size(&entry.path(), &rel, calls, matches)?;
            size.matched += nested.matched;
            size.other += nested.other;
        }
    }
    Some(size)
}

/// Total size in bytes of the files under `path`, by the rules of [`split_dir_size`].
fn dir_size(path: &Path, calls: DiskCalls) -> Option<u64> {
    split_dir_size(path, "", calls, |_| false).map(|size| size.other)
}

/// Generated files in the media folder: image variants and the LocalBackend index.
fn is_derived_media(rel: &str) -> bool {
    rel == ".manifest.json" || sakka_media::is_variant_path(rel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[cfg(feature = "sqlite")]
    fn file_len(path: &Path) -> u64 {
        std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
    }

    fn write(path: &Path, bytes: usize) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![0u8; bytes]).unwrap();
    }

    /// Regression: free space that could not be read was reported as 0
    /// bytes free.
    #[test]
    fn free_space_that_cannot_be_read_is_not_measured() {
        let tmp = TempDir::new().unwrap();
        let calls = DiskCalls {
            available_space: |_| Err(io::Error::other("volume not readable")),
            ..LOCAL_DISK
        };

        let disk = measure_disk(tmp.path(), &tmp.path().join("public"), None, 0, calls);

        let json = serde_json::to_value(&disk).unwrap();
        assert_eq!(json["disk_free"], serde_json::Value::Null);
    }

    /// Regression: a folder with an unreadable entry was reported as the
    /// total of the entries that could be read.
    #[test]
    fn a_folder_with_an_unreadable_entry_is_not_measured() {
        let tmp = TempDir::new().unwrap();
        write(&tmp.path().join("media/photo.jpg"), 10);
        write(&tmp.path().join("media/locked/clip.mp4"), 5);
        write(&tmp.path().join("content/blog/post.typ"), 7);
        let calls = DiskCalls {
            read_dir: |path| {
                if path.ends_with("locked") {
                    Err(io::ErrorKind::PermissionDenied.into())
                } else {
                    std::fs::read_dir(path)
                }
            },
            ..LOCAL_DISK
        };

        let disk = measure_disk(tmp.path(), &tmp.path().join("public"), None, 0, calls);

        let json = serde_json::to_value(&disk).unwrap();
        assert_eq!(
            json["media_bytes"],
            serde_json::Value::Null,
            "10 of the 15 bytes in media is not the size of media"
        );
        assert_eq!(
            json["media_derived_bytes"],
            serde_json::Value::Null,
            "a media folder that could not be read has no derived size either"
        );
        assert_eq!(json["content_bytes"], 7);
        assert_eq!(
            json["output_bytes"], 0,
            "a build folder that does not exist yet holds nothing"
        );
        assert_eq!(
            json["total_bytes"], 7,
            "the total leaves out what was not measured"
        );
    }

    #[test]
    fn media_leaves_out_image_variants_and_the_manifest() {
        let tmp = TempDir::new().unwrap();
        write(&tmp.path().join("media/photo.jpg"), 10);
        write(&tmp.path().join("media/.variants/photo.jpg.webp"), 4);
        write(&tmp.path().join("media/.manifest.json"), 3);
        write(&tmp.path().join("media/blog/cover.png"), 6);
        write(&tmp.path().join("media/blog/.variants/cover.png.avif"), 2);
        write(&tmp.path().join("media/_meta/covers/wiki.jpg"), 5);

        let disk = measure_disk(tmp.path(), &tmp.path().join("public"), None, 0, LOCAL_DISK);

        assert_eq!(disk.media_bytes, Some(21), "uploads only: 10 + 6 + 5");
        assert_eq!(
            disk.media_derived_bytes,
            Some(9),
            "variants and the manifest: 4 + 3 + 2"
        );
        assert_eq!(
            disk.total_bytes,
            30 + disk.db_bytes.unwrap_or(0),
            "the disk total still counts every file"
        );
    }

    /// Regression: the storage endpoint measured `sakka.db`, a file the
    /// database stopped using, so a populated instance reported 0 B.
    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn stats_measure_the_database_files_the_server_opens() {
        let tmp = TempDir::new().unwrap();
        let pool = sakka_db::init(tmp.path()).await.unwrap();
        let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);

        let wal = file_len(&tmp.path().join("sakka.sqlite-wal"));
        assert!(
            wal > 0,
            "an open WAL-mode database keeps recent writes in -wal"
        );
        let expected = file_len(&tmp.path().join("sakka.sqlite"))
            + wal
            + file_len(&tmp.path().join("sakka.sqlite-shm"));

        let Json(stats) = get_stats(State(state)).await.unwrap();
        assert_eq!(stats.disk.db_bytes, Some(expected));
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn stats_report_an_unreadable_database_as_not_measured() {
        let tmp = TempDir::new().unwrap();
        // An in-memory pool leaves no database file in the project directory.
        let pool = sakka_db::test_support::pool().await;
        let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);

        let Json(stats) = get_stats(State(state)).await.unwrap();
        let json = serde_json::to_value(&stats).unwrap();
        assert_eq!(json["disk"]["db_bytes"], serde_json::Value::Null);
    }

    #[tokio::test]
    async fn stats_report_uploads_against_the_cap() {
        let tmp = TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        sakka_db::settings::set(
            &pool,
            sakka_db::settings::MEDIA_UPLOAD_SITE_CAP_BYTES,
            "1000",
        )
        .await
        .unwrap();
        sakka_db::media::upsert(
            &pool,
            &sakka_db::media::MediaRow {
                filename: "stats-upload.png".to_owned(),
                content_type: "image/png".to_owned(),
                size: 375,
                sha256: "sha-stats-upload".to_owned(),
                uploaded_at: 1,
                uploaded_by: None,
                backend: "local".to_owned(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();
        let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);

        let Json(stats) = get_stats(State(state)).await.unwrap();
        assert_eq!(stats.disk.upload_cap_bytes, Some(1000));
        assert_eq!(stats.disk.upload_bytes, 375);
        let disk = serde_json::to_value(stats.disk).unwrap();
        assert!(!disk.as_object().unwrap().contains_key("quota"));
    }
}
