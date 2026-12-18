//! Media management handlers, with scoped listing and upload topics.

#[cfg(test)]
mod account_delete_tests;
mod batch;
#[cfg(test)]
mod batch_status_tests;
#[cfg(test)]
mod dropped_request_tests;
#[cfg(all(test, target_os = "linux"))]
mod held_read_tests;
mod listing;
mod metadata;
pub mod move_ops;
mod operations;
#[cfg(test)]
mod revocation_tests;
mod tags;
mod upload;
mod upload_usage;
mod usage_scan;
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

/// The configured media backends and the one used when nothing chooses another.
#[derive(Serialize, schemars::JsonSchema)]
pub struct MediaBackendsResponse {
    /// The name of the instance default backend.
    pub default_backend: String,
    /// The names of all configured backends, sorted.
    pub backends: Vec<String>,
}

/// `GET /api/media/backends` — list available named media backends.
///
/// Returns the default backend and the sorted backend names from sakka.toml
/// (e.g. `{"default_backend": "local", "backends": ["bunny", "local", "wasabi"]}`).
/// Used by the space editor to populate the CDN backend dropdown.
pub async fn list_backends(
    State(state): State<Arc<AppState>>,
) -> Result<Json<MediaBackendsResponse>, ApiError> {
    let config = crate::site_config::load(&state.project_dir).await?;
    let mut names: Vec<String> = config.media.resolved_backends().keys().cloned().collect();
    names.sort();
    Ok(Json(MediaBackendsResponse {
        default_backend: config.media.default_backend_name().to_string(),
        backends: names,
    }))
}

/// Load media conversion settings from DB, falling back to defaults.
async fn load_convert_config(pool: &sakka_db::Pool) -> baitai_media::ConvertConfig {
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
    baitai_media::ConvertConfig {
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

/// Decide which heavy variants to enqueue for an image upload, given the
/// conversion config. WebP is NOT here — it stays inline. Returns `(kind, quality)`
/// pairs where `kind` is the wire enum value (`"avif"` / `"jxl"`).
fn jobs_to_enqueue(config: &baitai_media::ConvertConfig) -> Vec<(&'static str, i64)> {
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

    fn cfg(avif: bool, jxl: bool) -> baitai_media::ConvertConfig {
        baitai_media::ConvertConfig {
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
use validation::require_allowed_extension;
pub(crate) use validation::{MAX_FILE_SIZE, sanitize_filename};

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Path(filename): Path<String>,
) -> Result<Json<DeletedName>, ApiError> {
    let lease = operations::lease(&state).await?;
    crate::api::mutation::run_owned(delete_owned(state, auth_user, headers, filename, lease)).await
}

/// [`delete`], under `_lease` from its first check to the claim's resolution.
async fn delete_owned(
    state: Arc<AppState>,
    auth_user: AuthUser,
    headers: HeaderMap,
    filename: String,
    _lease: crate::mutation_store::ReadGate,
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

    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("media-delete-metadata", &auth_user.username)
        .await;
    let (mut tx, actor) = claim.transaction_naming(auth_user.account_id()).await?;
    sakka_db::media::delete(&mut **tx, &filename).await?;
    sakka_db::audit::log_in(
        &mut tx,
        actor,
        sakka_db::audit::actions::MEDIA_DELETE,
        Some("media"),
        Some(&filename),
        None,
        None,
    )
    .await?;
    claim.release(&mut tx, true).await?;
    tx.commit().await?;
    claim.committed();
    state.build_queue.build_background();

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
) -> Result<batch::BatchReply<BulkDeleteResponse>, ApiError> {
    crate::api::mutation::run_owned(bulk_delete_owned(state, auth_user, headers, body)).await
}

/// [`bulk_delete`]. Each file is claimed, deleted and committed under a lease
/// of its own, so revocations and file writes can run between files.
async fn bulk_delete_owned(
    state: Arc<AppState>,
    auth_user: AuthUser,
    headers: HeaderMap,
    body: BulkDeleteRequest,
) -> Result<batch::BatchReply<BulkDeleteResponse>, ApiError> {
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
    let mut diverged = 0;
    let mut rebuild = crate::builder::RebuildOnChange::new(&state.build_queue);

    // Read each backend only after claiming its filename, so a stale batch
    // snapshot cannot delete another operation's newly published metadata.
    for filename in &body.filenames {
        let _lease = operations::lease(&state).await?;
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
            // Lost authority stops the batch; files deleted before it stay
            // deleted, and no later file is touched.
            Err(error) if operations::is_refusal(&error) => return Err(error),
            Err(error) => {
                failed.push(BulkDeleteFailure::new(filename.clone(), error.0, error.1));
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
            failed.push(BulkDeleteFailure::new(
                filename.clone(),
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Backend '{}' not found", backend_name),
            ));
            continue;
        };
        match media_backend.delete(filename).await {
            Ok(_) => {
                if let Err(error) =
                    operations::delete_variants(media_backend.as_ref(), filename).await
                {
                    failed.push(BulkDeleteFailure::new(
                        filename.clone(),
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("variant cleanup failed: {error}"),
                    ));
                    diverged += 1;
                    continue;
                }
                // A failed audit insert is a server fault, not a fault of this
                // file: it stops the batch instead of being listed.
                let mut audit_failed = false;
                #[cfg(test)]
                crate::api::auth::credential_race_tests::pause(
                    "media-delete-metadata",
                    &auth_user.username,
                )
                .await;
                let result: anyhow::Result<()> = async {
                    let (mut tx, actor) = claim.transaction_naming(auth_user.account_id()).await?;
                    sakka_db::media::delete(&mut **tx, filename).await?;
                    sakka_db::audit::log_in(
                        &mut tx,
                        actor,
                        sakka_db::audit::actions::MEDIA_DELETE,
                        Some("media"),
                        Some(filename),
                        None,
                        None,
                    )
                    .await
                    .inspect_err(|_| audit_failed = true)?;
                    claim.release(&mut tx, true).await?;
                    rebuild.changed();
                    tx.commit().await?;
                    Ok(())
                }
                .await;
                if let Err(error) = result {
                    if audit_failed {
                        return Err(error.into());
                    }
                    failed.push(BulkDeleteFailure::new(
                        filename.clone(),
                        StatusCode::INTERNAL_SERVER_ERROR,
                        error.to_string(),
                    ));
                    diverged += 1;
                    continue;
                }
                #[cfg(test)]
                crate::api::auth::credential_race_tests::pause(
                    "media-bulk-delete-commit-returned",
                    &auth_user.username,
                )
                .await;
                claim.committed();
                deleted.push(filename.clone());
                #[cfg(test)]
                crate::api::auth::credential_race_tests::pause(
                    "media-bulk-delete-file-committed",
                    &auth_user.username,
                )
                .await;
            }
            Err(e) => {
                failed.push(BulkDeleteFailure::new(
                    filename.clone(),
                    StatusCode::INTERNAL_SERVER_ERROR,
                    e.to_string(),
                ));
            }
        }
    }

    let (status, error) = batch::status(deleted.len(), diverged, "deleted", None, &failed);
    Ok(batch::BatchReply {
        status,
        error,
        body: BulkDeleteResponse { deleted, failed },
    })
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
    /// The status this file alone would have been answered with.
    pub status: u16,
}

impl BulkDeleteFailure {
    pub(super) fn new(
        filename: impl Into<String>,
        status: StatusCode,
        error: impl Into<String>,
    ) -> Self {
        Self {
            filename: filename.into(),
            error: error.into(),
            status: status.as_u16(),
        }
    }
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct MediaUsage {
    pub space: String,
    pub category: String,
    pub slug: String,
    pub title: String,
    pub in_draft: bool,
}

/// `GET /admin/media/usage/{filename}`
///
/// Find visible posts naming the file in their live file, an openable draft
/// or a waiting scheduled revision.
pub async fn usage(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(filename): Path<String>,
) -> Result<Json<Vec<MediaUsage>>, ApiError> {
    let content = state.project_dir.join("content");
    let names = std::collections::HashSet::from([filename.clone()]);
    let files = tokio::task::spawn_blocking(move || usage_scan::scan_files(&content, &names))
        .await
        .map_err(ApiError::internal_fault)?;
    let locations = sakka_db::post_documents::drafts_using(
        &state.pool,
        &sakka_db::post_documents::DocumentReader::new(auth_user.id),
        &filename,
    )
    .await
    .map_err(ApiError::internal_fault)?;
    let drafts = std::collections::HashMap::from([(
        filename.clone(),
        locations
            .into_iter()
            .map(|location| (location.space, location.category, location.slug))
            .collect(),
    )]);
    let mut uses =
        usage_scan::visible_uses(&state, &auth_user, usage_scan::merge(files, drafts)).await?;
    Ok(Json(uses.remove(&filename).unwrap_or_default()))
}

#[derive(Debug, Deserialize)]
pub struct SetVisibilityRequest {
    pub is_private: bool,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SetVisibilityResponse {
    pub is_private: bool,
}

/// Whether `user` may change `row`'s visibility, alt text, caption, focal
/// point and tags: a write role in the file's space, or for a file outside
/// any space, its uploader.
async fn can_edit_media(
    pool: &sakka_db::Pool,
    user: &AuthUser,
    row: &sakka_db::media::MediaRow,
) -> bool {
    match media::scoped_prefix(&row.filename) {
        Some(space_slug) => {
            sakka_db::permissions::has_write_role_in_space(pool, user.id, space_slug)
                .await
                .unwrap_or(false)
        }
        None => row.uploaded_by == Some(user.id),
    }
}

/// `PUT /api/media-visibility/{*path}`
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
    let lease = operations::lease(&state).await?;
    crate::api::mutation::run_owned(set_visibility_owned(
        state, auth_user, headers, path, payload, lease,
    ))
    .await
}

/// [`set_visibility`], under `_lease` from its first check to the claim's
/// resolution.
async fn set_visibility_owned(
    state: Arc<AppState>,
    auth_user: AuthUser,
    headers: HeaderMap,
    path: String,
    payload: SetVisibilityRequest,
    _lease: crate::mutation_store::ReadGate,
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

    let authorized = can_edit_media(&state.pool, &auth_user, &row).await;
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
    let rejection = operations::refusal(
        sakka_db::media::uploads::authorize_visibility(
            &mut tx,
            sakka_db::grant_authority::GrantActor::Personal {
                user_id: auth_user.id,
                presenting_hash: &presenting_hash,
            },
            &path,
        )
        .await?,
    );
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
    state.build_queue.build_background();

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
pub use listing::{AdminMediaEntry, AdminMediaQuery, MediaUseSummary, SpaceMediaEntry};
pub use listing::{list, list_admin, list_for_space};
#[cfg(test)]
pub use metadata::MediaMetadataResponse;
pub use metadata::{get_metadata, set_metadata};
#[cfg(test)]
pub use tags::{MediaTagOptionsResponse, MediaTagsResponse};
pub use tags::{get_media_tags, media_tag_options, set_media_tags};
pub(crate) use upload::limits::{load_floor, load_limits, sees_site_totals, upload_limits_error};
pub use upload::upload;
#[allow(
    unused_imports,
    reason = "the schema exporter consumes this binary-crate re-export in test builds"
)]
pub use upload_usage::UploadUsageResponse;
pub use upload_usage::upload_usage;
