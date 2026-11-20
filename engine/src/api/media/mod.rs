//! Media management handlers, with scoped listing and upload topics.

#[cfg(all(test, target_os = "linux"))]
mod held_read_tests;
mod listing;
pub mod move_ops;
mod operations;
#[cfg(test)]
mod revocation_tests;
mod upload;
pub mod validation;

use std::io::{Cursor, Write};
use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::api::pagination::clamp_page;
use crate::api::responses::DeletedName;
use crate::serve::AppState;
use sakka_media as media;
use sakka_media::MediaEntry;

use super::{ApiError, require_owner_or_admin, require_space_write};

/// `GET /api/media/backends` — list available named media backends.
///
/// Returns backend names from sakka.toml config (e.g. ["local", "bunny", "wasabi"]).
/// Used by the space editor to populate the CDN backend dropdown.
pub async fn list_backends(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<String>>, ApiError> {
    let config = crate::site_config::load(&state.project_dir).await?;
    let mut names: Vec<String> = config.media.resolved_backends().keys().cloned().collect();
    names.sort();
    Ok(Json(names))
}

/// Load media conversion settings from DB, falling back to defaults.
async fn load_convert_config(pool: &sakka_db::Pool) -> media::convert::ConvertConfig {
    use sakka_db::settings as s;

    let bool_setting =
        |v: Option<String>, default: bool| -> bool { v.map(|s| s == "true").unwrap_or(default) };

    let quality = s::get(pool, s::MEDIA_CONVERT_QUALITY)
        .await
        .ok()
        .flatten()
        .and_then(|v| v.parse::<f32>().ok())
        .unwrap_or(80.0);

    let avif_quality =
        match super::encoding_handler::default_recipe(pool, baitai_types::JobKind::Avif).await {
            Ok(Some(recipe)) => recipe.quality,
            Ok(None) => quality as u8,
            Err(e) => {
                tracing::error!("cannot resolve automatic AVIF preset: {e:#}");
                quality as u8
            }
        };
    media::convert::ConvertConfig {
        webp_enabled: bool_setting(
            s::get(pool, s::MEDIA_CONVERT_WEBP).await.ok().flatten(),
            true,
        ),
        webp_quality: quality,
        avif_enabled: bool_setting(
            s::get(pool, s::MEDIA_CONVERT_AVIF).await.ok().flatten(),
            false,
        ),
        avif_quality,
        jxl_enabled: bool_setting(
            s::get(pool, s::MEDIA_CONVERT_JXL).await.ok().flatten(),
            false,
        ),
        generate_video_thumbnails: bool_setting(
            s::get(pool, s::MEDIA_CONVERT_VIDEO_THUMBNAILS)
                .await
                .ok()
                .flatten(),
            true,
        ),
    }
}

/// Load video transcoding settings from DB, falling back to documented defaults:
/// normalize=true, optimize=true, crf=23, av1=false, max_height=0.
async fn load_video_params(pool: &sakka_db::Pool) -> baitai_types::VideoParams {
    use sakka_db::settings as s;
    match super::encoding_handler::default_recipe(pool, baitai_types::JobKind::Video).await {
        Ok(Some(recipe)) => {
            if let Some(video) = recipe.video {
                return video;
            }
        }
        Ok(None) => {}
        Err(e) => tracing::error!("cannot resolve automatic video preset: {e:#}"),
    }

    let bool_setting =
        |v: Option<String>, default: bool| -> bool { v.map(|s| s == "true").unwrap_or(default) };

    let crf_raw = s::get(pool, s::MEDIA_CONVERT_VIDEO_CRF)
        .await
        .ok()
        .flatten()
        .and_then(|v| v.parse::<u8>().ok())
        .unwrap_or(23);

    let max_height = s::get(pool, s::MEDIA_CONVERT_VIDEO_MAX_HEIGHT)
        .await
        .ok()
        .flatten()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0);

    let av1 = bool_setting(
        s::get(pool, s::MEDIA_CONVERT_VIDEO_AV1)
            .await
            .ok()
            .flatten(),
        false,
    );
    // Codec-aware CRF clamp: libx264 max = 51, SVT-AV1 max = 63.
    // An out-of-range stored value is silently clamped here so encoding never fails.
    let crf = crf_raw.min(if av1 { 63 } else { 51 });

    baitai_types::VideoParams {
        normalize: bool_setting(
            s::get(pool, s::MEDIA_CONVERT_VIDEO_NORMALIZE)
                .await
                .ok()
                .flatten(),
            true,
        ),
        optimize: bool_setting(
            s::get(pool, s::MEDIA_CONVERT_VIDEO_OPTIMIZE)
                .await
                .ok()
                .flatten(),
            true,
        ),
        crf,
        av1,
        max_height,
    }
}

/// Cap on a single user's in-flight (pending + processing) encode jobs. Beyond
/// this, new encode jobs for that user's uploads are skipped (the upload still
/// succeeds; the original always serves). Bounds queue growth / worker
/// starvation from one account flooding uploads.
const MAX_PENDING_JOBS_PER_USER: i64 = 50;

/// Decide which heavy variants to enqueue for an image upload, given the
/// conversion config. WebP is NOT here — it stays inline. Returns `(kind, quality)`
/// pairs where `kind` is the wire enum value (`"avif"` / `"jxl"`).
fn jobs_to_enqueue(config: &media::convert::ConvertConfig) -> Vec<(&'static str, i64)> {
    let mut jobs = Vec::new();
    if config.avif_enabled {
        jobs.push(("avif", i64::from(config.avif_quality)));
    }
    if config.jxl_enabled {
        // ConvertConfig has a single shared quality (avif_quality); JXL ignores quality in v1,
        // so this is a uniform placeholder.
        jobs.push(("jxl", i64::from(config.avif_quality)));
    }
    jobs
}

#[cfg(test)]
mod enqueue_policy_tests {
    use super::*;

    #[tokio::test]
    async fn encoding_defaults_resolve_future_uploads_and_clear_back_to_custom() {
        use sakka_db::encoding_presets as presets;
        let pool = sakka_db::test_support::pool().await;
        let recipes = baitai_types::encoding::EncodingRecipe::builtin_templates();
        let mut video = recipes
            .iter()
            .find(|t| t.id == "video-mobile")
            .unwrap()
            .recipe
            .clone();
        let row = presets::create(&pool, "Mobile", &serde_json::to_string(&video).unwrap())
            .await
            .unwrap();
        presets::set_default(&pool, "video", Some(row.id))
            .await
            .unwrap();
        let snapshot = load_video_params(&pool).await;
        assert_eq!(snapshot.crf, 28);
        assert_eq!(snapshot.max_height, 720);
        video.video.as_mut().unwrap().crf = 31;
        presets::update(
            &pool,
            row.id,
            1,
            "Mobile",
            &serde_json::to_string(&video).unwrap(),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(load_video_params(&pool).await.crf, 31);
        assert_eq!(snapshot.crf, 28, "previous snapshot stays unchanged");
        presets::set_default(&pool, "video", None).await.unwrap();
        assert_eq!(load_video_params(&pool).await.crf, 23);

        let mut avif = recipes
            .iter()
            .find(|t| t.id == "avif")
            .unwrap()
            .recipe
            .clone();
        avif.quality = 63;
        let row = presets::create(&pool, "Small AVIF", &serde_json::to_string(&avif).unwrap())
            .await
            .unwrap();
        presets::set_default(&pool, "avif", Some(row.id))
            .await
            .unwrap();
        let config = load_convert_config(&pool).await;
        assert_eq!(config.avif_quality, 63);
        assert_eq!(
            config.webp_quality, 80.0,
            "AVIF preset does not change WebP"
        );
        presets::set_default(&pool, "avif", None).await.unwrap();
        assert_eq!(load_convert_config(&pool).await.avif_quality, 80);
    }

    #[test]
    fn video_params_snapshot_serializes() {
        let p = baitai_types::VideoParams {
            normalize: true,
            optimize: true,
            crf: 23,
            av1: false,
            max_height: 1080,
        };
        let s = serde_json::to_string(&p).unwrap();
        assert!(
            s.contains("\"crf\":23"),
            "snapshot must contain crf: got {s}"
        );
        assert!(
            s.contains("\"max_height\":1080"),
            "snapshot must contain max_height: got {s}"
        );
    }

    fn cfg(avif: bool, jxl: bool) -> media::convert::ConvertConfig {
        media::convert::ConvertConfig {
            webp_enabled: true,
            webp_quality: 80.0,
            avif_enabled: avif,
            avif_quality: 80,
            jxl_enabled: jxl,
            generate_video_thumbnails: true,
        }
    }

    #[test]
    fn webp_is_never_enqueued() {
        // Even with everything on, the list contains only avif/jxl.
        let jobs = jobs_to_enqueue(&cfg(true, true));
        assert_eq!(jobs, vec![("avif", 80), ("jxl", 80)]);
        assert!(!jobs.iter().any(|(k, _)| *k == "webp"));
    }

    #[test]
    fn nothing_enqueued_when_heavy_formats_disabled() {
        assert!(jobs_to_enqueue(&cfg(false, false)).is_empty());
    }

    #[test]
    fn only_enabled_formats_enqueue() {
        assert_eq!(jobs_to_enqueue(&cfg(true, false)), vec![("avif", 80)]);
        assert_eq!(jobs_to_enqueue(&cfg(false, true)), vec![("jxl", 80)]);
    }

    // --- CRF clamp ---

    /// H.264 (av1=false): an out-of-range CRF stored as 200 must clamp to 51.
    #[tokio::test]
    async fn crf_clamp_h264_out_of_range() {
        let pool = sakka_db::test_support::pool().await;
        sakka_db::settings::set(&pool, sakka_db::settings::MEDIA_CONVERT_VIDEO_CRF, "200")
            .await
            .unwrap();
        sakka_db::settings::set(&pool, sakka_db::settings::MEDIA_CONVERT_VIDEO_AV1, "false")
            .await
            .unwrap();
        let p = load_video_params(&pool).await;
        assert_eq!(p.crf, 51, "H.264 CRF must clamp to 51 max; got {}", p.crf);
    }

    /// AV1 (av1=true): an out-of-range CRF stored as 200 must clamp to 63.
    #[tokio::test]
    async fn crf_clamp_av1_out_of_range() {
        let pool = sakka_db::test_support::pool().await;
        sakka_db::settings::set(&pool, sakka_db::settings::MEDIA_CONVERT_VIDEO_CRF, "200")
            .await
            .unwrap();
        sakka_db::settings::set(&pool, sakka_db::settings::MEDIA_CONVERT_VIDEO_AV1, "true")
            .await
            .unwrap();
        let p = load_video_params(&pool).await;
        assert_eq!(p.crf, 63, "AV1 CRF must clamp to 63 max; got {}", p.crf);
    }

    /// In-range values pass through unchanged.
    #[tokio::test]
    async fn crf_in_range_passes_through() {
        let pool = sakka_db::test_support::pool().await;
        sakka_db::settings::set(&pool, sakka_db::settings::MEDIA_CONVERT_VIDEO_CRF, "28")
            .await
            .unwrap();
        sakka_db::settings::set(&pool, sakka_db::settings::MEDIA_CONVERT_VIDEO_AV1, "false")
            .await
            .unwrap();
        let p = load_video_params(&pool).await;
        assert_eq!(
            p.crf, 28,
            "In-range CRF must not be modified; got {}",
            p.crf
        );
    }
}

/// Derive the default `is_private` flag for a newly-uploaded file from the
/// home space's `visibility`.
///
/// - Scoped path `"{space}/file.png"` → `true` iff the space's visibility is
///   `"private"`. Spaces that don't exist or fail to load default to public
///   (matches the rest of the visibility model — unknown spaces are public).
/// - Unscoped (`"logo.png"`) or `_meta/` paths → always `false` (public).
///
/// Returns the derived flag synchronously; never errors. This is the default
/// applied at upload time; admins can later flip the flag via `set_visibility`.
async fn derive_is_private_from_space(pool: &sakka_db::Pool, filename: &str) -> bool {
    match media::scoped_prefix(filename) {
        Some(space_slug) => sakka_db::spaces::get(pool, space_slug)
            .await
            .ok()
            .flatten()
            .map(|s| !s.visibility.is_readable_without_role())
            .unwrap_or(false),
        None => false,
    }
}

/// Insert fixture metadata after deriving the upload's initial privacy.
#[cfg(test)]
async fn insert_uploaded_media_row(
    pool: &sakka_db::Pool,
    row: &sakka_db::media::MediaRow,
) -> anyhow::Result<()> {
    sakka_db::media::upsert(pool, row).await
}

pub use move_ops::{bulk_move, migrate, move_file};
use validation::has_allowed_extension;
pub(crate) use validation::{MAX_FILE_SIZE, sanitize_filename};

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Path(filename): Path<String>,
) -> Result<Json<DeletedName>, ApiError> {
    // RBAC: system admins can delete anything; everyone else only their own
    // uploads. Files not in the DB (legacy) have uploaded_by = None, which
    // require_owner_or_admin treats as admin-only.
    let db_row = sakka_db::media::find(&state.pool, &filename).await?;
    let uploaded_by = match db_row.as_ref().and_then(|row| row.uploaded_by) {
        Some(owner) => Some(owner),
        None => sakka_db::media::uploads::owner(&state.pool, &filename).await?,
    };
    require_owner_or_admin(&auth_user, uploaded_by)?;
    // Private-space authority is checked again by the shared filename claim.
    if auth_user.role != "admin"
        && let Some(space) = media::scoped_prefix(&filename)
    {
        require_space_write(&state.pool, &auth_user, space).await?;
    }
    let mut claim = operations::claim_current(
        &state,
        &auth_user,
        &headers,
        std::slice::from_ref(&filename),
        true,
        sakka_db::media::uploads::MutationPurpose::Delete,
    )
    .await?;
    // Re-read after claiming: the earlier row was only an authorization hint.
    let db_row = sakka_db::media::find(&state.pool, &filename).await?;

    // Determine which backend holds this file
    let backend_name = db_row
        .as_ref()
        .map(|r| r.backend.as_str())
        .unwrap_or(&state.default_backend);
    let media_backend = state
        .backend(backend_name)
        .ok_or_else(|| ApiError::internal(format!("Backend '{}' not found", backend_name)))?;

    media_backend.delete(&filename).await?;

    operations::delete_variants(media_backend.as_ref(), &filename).await?;

    let mut tx = claim.transaction().await?;
    sakka_db::media::delete(&mut **tx, &filename).await?;
    claim.release(&mut tx, true).await?;
    tx.commit().await?;
    claim.committed();

    let _ = sakka_db::audit::log(
        &state.pool,
        Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::MEDIA_DELETE,
        Some("media"),
        Some(&filename),
        None,
        None,
    )
    .await;

    Ok(Json(DeletedName { deleted: filename }))
}

/// `POST /api/admin/media/bulk-delete`
///
/// Deletes multiple media files at once. Requires admin role.
/// Returns the list of successfully deleted filenames and any failures.
pub async fn bulk_delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<BulkDeleteRequest>,
) -> Result<Json<BulkDeleteResponse>, ApiError> {
    if body.filenames.is_empty() {
        return Err(ApiError::bad_request("No filenames provided".to_string()));
    }
    if body.filenames.len() > 100 {
        return Err(ApiError::bad_request(
            "Cannot delete more than 100 files at once".to_string(),
        ));
    }

    let mut deleted = Vec::new();
    let mut failed = Vec::new();

    // Read each backend only after claiming its filename, so a stale batch
    // snapshot cannot delete another operation's newly published metadata.
    for filename in &body.filenames {
        let mut claim = match operations::claim_current(
            &state,
            &auth_user,
            &headers,
            std::slice::from_ref(filename),
            true,
            sakka_db::media::uploads::MutationPurpose::BulkDelete,
        )
        .await
        {
            Ok(claim) => claim,
            Err(error) => {
                failed.push(BulkDeleteFailure {
                    filename: filename.clone(),
                    error: error.1,
                });
                continue;
            }
        };
        let current = sakka_db::media::find(&state.pool, filename).await?;
        // Look up which backend holds this file
        let backend_name = current
            .as_ref()
            .map(|r| r.backend.clone())
            .unwrap_or_else(|| state.default_backend.clone());
        let Some(media_backend) = state.backend(&backend_name) else {
            failed.push(BulkDeleteFailure {
                filename: filename.clone(),
                error: format!("Backend '{}' not found", backend_name),
            });
            continue;
        };
        match media_backend.delete(filename).await {
            Ok(_) => {
                if let Err(error) =
                    operations::delete_variants(media_backend.as_ref(), filename).await
                {
                    failed.push(BulkDeleteFailure {
                        filename: filename.clone(),
                        error: format!("variant cleanup failed: {error}"),
                    });
                    continue;
                }
                let result: anyhow::Result<()> = async {
                    let mut tx = claim.transaction().await?;
                    sakka_db::media::delete(&mut **tx, filename).await?;
                    claim.release(&mut tx, true).await?;
                    tx.commit().await?;
                    Ok(())
                }
                .await;
                if let Err(error) = result {
                    failed.push(BulkDeleteFailure {
                        filename: filename.clone(),
                        error: error.to_string(),
                    });
                    continue;
                }
                claim.committed();
                let _ = sakka_db::audit::log(
                    &state.pool,
                    Some(auth_user.id).filter(|&id| id != 0),
                    sakka_db::audit::actions::MEDIA_DELETE,
                    Some("media"),
                    Some(filename),
                    None,
                    None,
                )
                .await;
                deleted.push(filename.clone());
            }
            Err(e) => {
                failed.push(BulkDeleteFailure {
                    filename: filename.clone(),
                    error: e.to_string(),
                });
            }
        }
    }

    Ok(Json(BulkDeleteResponse { deleted, failed }))
}

/// `POST /api/admin/media/download-zip`
///
/// Creates a ZIP archive of the requested files and returns it as a download.
/// Requires admin role. Maximum 100 files per request.
pub async fn download_zip(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<BulkDownloadRequest>,
) -> Result<impl IntoResponse, ApiError> {
    if body.filenames.is_empty() {
        return Err(ApiError::bad_request("No filenames provided".to_string()));
    }
    if body.filenames.len() > 100 {
        return Err(ApiError::bad_request(
            "Cannot download more than 100 files at once".to_string(),
        ));
    }

    let buf = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(buf);

    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    // Resolve every file's backend in one query instead of a `find` per file.
    let rows = sakka_db::media::find_many(&state.pool, &body.filenames).await?;

    // A ZIP must not become an alternate read path around /media. Check the
    // whole request before fetching any bytes, including legacy scoped files.
    for filename in &body.filenames {
        crate::api::access::require_media_filename_read(
            &state,
            &auth_user,
            filename,
            rows.get(filename),
        )
        .await?;
    }

    for filename in &body.filenames {
        let backend_name = rows
            .get(filename)
            .map(|r| r.backend.clone())
            .unwrap_or_else(|| state.default_backend.clone());
        let media_backend = state
            .backend(&backend_name)
            .ok_or_else(|| ApiError::internal(format!("Backend '{}' not found", backend_name)))?;
        let data = media_backend
            .get(filename)
            .await
            .map_err(|e| ApiError::bad_request(format!("Failed to read '{}': {}", filename, e)))?;

        // Use just the filename (strip _meta/ path for cleaner archive)
        let archive_name = filename.rsplit('/').next().unwrap_or(filename);
        zip.start_file(archive_name, options)
            .map_err(|e| ApiError::internal(format!("ZIP error: {}", e)))?;
        zip.write_all(&data)
            .map_err(|e| ApiError::internal(format!("ZIP write error: {}", e)))?;
    }

    let cursor = zip
        .finish()
        .map_err(|e| ApiError::internal(format!("ZIP finalize error: {}", e)))?;
    let bytes = cursor.into_inner();

    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "application/zip"),
            (
                axum::http::header::CONTENT_DISPOSITION,
                "attachment; filename=\"media.zip\"",
            ),
        ],
        bytes,
    ))
}

#[derive(Deserialize)]
pub struct BulkDownloadRequest {
    pub filenames: Vec<String>,
}

#[derive(Deserialize)]
pub struct BulkDeleteRequest {
    pub filenames: Vec<String>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct BulkDeleteResponse {
    pub deleted: Vec<String>,
    pub failed: Vec<BulkDeleteFailure>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct BulkDeleteFailure {
    pub filename: String,
    pub error: String,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct MediaUsage {
    pub space: String,
    pub category: String,
    pub slug: String,
    pub title: String,
}

/// `GET /api/media/{filename}/usage`
///
/// Scans all `.typ` content files for references to the given filename.
/// Returns a list of posts that contain the quoted filename string, which
/// catches all Typst helpers (`#media`, `#web-img`, `#carousel`, `#compare`).
pub async fn usage(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(filename): Path<String>,
) -> Result<Json<Vec<MediaUsage>>, ApiError> {
    let content_dir = state.project_dir.join("content");
    if !content_dir.exists() {
        return Ok(Json(vec![]));
    }

    let needle = format!("\"{}\"", filename);

    let results = tokio::task::spawn_blocking(move || {
        let mut results = Vec::new();
        for entry in walkdir::WalkDir::new(&content_dir)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("typ") {
                continue;
            }

            let content = match std::fs::read_to_string(path) {
                Ok(c) => c,
                Err(_) => continue,
            };

            if !content.contains(&needle) {
                continue;
            }

            let rel = match path.strip_prefix(&content_dir) {
                Ok(r) => r,
                Err(_) => continue,
            };
            let components: Vec<_> = rel.components().collect();
            if components.len() != 3 {
                continue;
            }

            let space = components[0].as_os_str().to_string_lossy().to_string();
            let category = components[1].as_os_str().to_string_lossy().to_string();
            let slug = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();

            let title = content
                .lines()
                .find(|l| l.starts_with("// title:"))
                .map(|l| l.trim_start_matches("// title:").trim().to_string())
                .unwrap_or_else(|| slug.clone());

            results.push(MediaUsage {
                space,
                category,
                slug,
                title,
            });
        }
        results
    })
    .await
    .map_err(|e| ApiError::internal_fault(format!("usage scan failed: {}", e)))?;

    // The raw content scan sees private spaces and drafts. Match the post
    // listing's discovery policy before returning filenames or titles.
    let keys: Vec<_> = results
        .iter()
        .map(|item| (item.space.clone(), item.category.clone(), item.slug.clone()))
        .collect();
    let metadata = sakka_db::posts::find_post_metadata_many(&state.pool, &keys).await?;
    let mut space_access = std::collections::HashMap::new();
    let mut candidates: std::collections::HashMap<String, Vec<_>> =
        std::collections::HashMap::new();
    for item in &results {
        let key = (item.space.clone(), item.category.clone(), item.slug.clone());
        let Some(meta) = metadata.get(&key) else {
            continue;
        };
        let allowed = match space_access.get(&item.space) {
            Some(allowed) => *allowed,
            None => {
                let allowed =
                    crate::api::access::can_read_space(&state, Some(&auth_user), &item.space)
                        .await?;
                space_access.insert(item.space.clone(), allowed);
                allowed
            }
        };
        if allowed {
            candidates.entry(item.space.clone()).or_default().push((
                item.category.clone(),
                item.slug.clone(),
                meta.visibility,
                meta.draft || super::posts::is_future_publish_at(meta.publish_at.as_deref()),
            ));
        }
    }
    let mut visible = std::collections::HashSet::new();
    for (space, posts) in candidates {
        for (category, slug) in crate::api::access::discoverable_post_keys_in_space(
            &state,
            Some(&auth_user),
            &space,
            &posts,
        )
        .await?
        {
            visible.insert((space.clone(), category, slug));
        }
    }
    Ok(Json(
        results
            .into_iter()
            .filter(|item| {
                visible.contains(&(item.space.clone(), item.category.clone(), item.slug.clone()))
            })
            .collect(),
    ))
}

#[derive(Debug, Deserialize)]
pub struct SetVisibilityRequest {
    pub is_private: bool,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SetVisibilityResponse {
    pub is_private: bool,
}

/// `PUT /api/media/visibility/{*path}`
///
/// Toggles a media file's `is_private` flag. Authorization:
///   - File in a scoped path (`{space}/foo.png`): caller needs WRITE role
///     in that space (author/editor/space-admin).
///   - File unscoped: caller must be the uploader.
///   - Unauthenticated caller → 401.
///   - File not found → 404.
pub async fn set_visibility(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Path(path): Path<String>,
    Json(payload): Json<SetVisibilityRequest>,
) -> Result<Json<SetVisibilityResponse>, ApiError> {
    if auth_user.id == 0 {
        return Err(ApiError(
            axum::http::StatusCode::UNAUTHORIZED,
            "authentication required".to_string(),
        ));
    }

    let row = sakka_db::media::find(&state.pool, &path)
        .await
        .map_err(|e| ApiError::internal(format!("DB error: {e}")))?
        .ok_or_else(|| ApiError::not_found(format!("media file '{}' not found", path)))?;

    let authorized = match media::scoped_prefix(&path) {
        Some(space_slug) => {
            sakka_db::permissions::has_write_role_in_space(&state.pool, auth_user.id, space_slug)
                .await
                .unwrap_or(false)
        }
        None => row.uploaded_by == Some(auth_user.id),
    };
    if !authorized {
        return Err(ApiError::forbidden(
            "insufficient permission to change visibility of this file",
        ));
    }

    let presenting_hash = super::presented_credential_hash(&headers, state.is_https)
        .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?;
    let mut claim = operations::claim_current(
        &state,
        &auth_user,
        &headers,
        std::slice::from_ref(&path),
        false,
        sakka_db::media::uploads::MutationPurpose::Visibility,
    )
    .await?;
    if !payload.is_private && claim.retained() {
        claim.finish().await?;
        return Err(ApiError::conflict(
            "file has an uncertain storage history; use another filename to make it public",
        ));
    }
    // Visibility only changes database metadata. A failed final check must
    // never turn this filename into an uncertain storage operation.
    claim.storage_confirmed();
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("media-visibility-final", &auth_user.username)
        .await;
    // The public flag is the final security boundary, so recheck the
    // credential under its row lock before verifying and releasing the claim.
    let mut tx = sakka_db::begin_write(&state.pool).await?;
    use sakka_db::media::uploads::VisibilityAuthority;
    let rejection = match sakka_db::media::uploads::authorize_visibility(
        &mut tx,
        sakka_db::grant_authority::GrantActor::Personal {
            user_id: auth_user.id,
            presenting_hash: &presenting_hash,
        },
        &path,
    )
    .await?
    {
        VisibilityAuthority::Allowed => None,
        VisibilityAuthority::CredentialRevoked => Some(ApiError(
            StatusCode::UNAUTHORIZED,
            "Credential revoked".into(),
        )),
        VisibilityAuthority::ScopeDenied => Some(ApiError::forbidden("Media permission revoked")),
        VisibilityAuthority::ScopeHidden => Some(ApiError::not_found("Media file not found")),
    };
    if let Some(error) = rejection {
        drop(tx);
        claim.finish().await?;
        return Err(error);
    }
    claim.verify(&mut tx).await?;
    sakka_db::media::set_visibility(&mut **tx, &path, payload.is_private).await?;
    claim.release(&mut tx, true).await?;
    tx.commit().await?;
    claim.committed();

    Ok(Json(SetVisibilityResponse {
        is_private: payload.is_private,
    }))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) async fn test_session_headers(pool: &sakka_db::Pool, user_id: i64) -> HeaderMap {
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(pool, &token, user_id, 604_800)
        .await
        .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::COOKIE,
        format!("sakka_session={token}").parse().unwrap(),
    );
    headers
}

#[cfg(test)]
use listing::apply_presigned_url;
#[cfg(all(test, feature = "s3"))]
use listing::resolve_media_url;
#[cfg(test)]
pub use listing::{AdminMediaEntry, AdminMediaQuery, SpaceMediaEntry};
pub use listing::{list, list_admin, list_for_space};
pub use upload::upload;
