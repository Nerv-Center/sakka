pub mod move_ops;
pub mod validation;

use std::io::{Cursor, Write};
use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Multipart, Path, Query, State};
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::api::auth::AuthUser;
use crate::api::pagination::clamp_page;
use crate::api::responses::DeletedName;
use crate::serve::AppState;
use sakka_content::config::SiteConfig;
use sakka_media as media;
use sakka_media::MediaEntry;

use super::{ApiError, require_content_creator, require_owner_or_admin, require_space_write};

/// `GET /api/media/backends` — list available named media backends.
///
/// Returns backend names from sakka.toml config (e.g. ["local", "bunny", "wasabi"]).
/// Used by the space editor to populate the CDN backend dropdown.
pub async fn list_backends(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<String>>, ApiError> {
    let config = SiteConfig::load(&state.project_dir)?;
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
        jobs.push(("avif", config.avif_quality as i64));
    }
    if config.jxl_enabled {
        // ConvertConfig has a single shared quality (avif_quality); JXL ignores quality in v1,
        // so this is a uniform placeholder.
        jobs.push(("jxl", config.avif_quality as i64));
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
            .map(|s| s.visibility == "private")
            .unwrap_or(false),
        None => false,
    }
}

/// Persist a freshly-uploaded media row to the DB.
///
/// Wraps `sakka_db::media::upsert` so production and tests share the same
/// row-insertion path. Tests can construct a `MediaRow` (with `is_private`
/// already derived) and feed it through here; the upload handler does the
/// same after sanitization + backend upload.
async fn insert_uploaded_media_row(
    pool: &sakka_db::Pool,
    row: &sakka_db::media::MediaRow,
) -> anyhow::Result<()> {
    sakka_db::media::upsert(pool, row).await
}

pub use move_ops::{bulk_move, migrate, move_file};
use validation::{
    MAX_FILE_SIZE, has_allowed_extension, sanitize_filename, validate_magic_bytes,
    validate_svg_safe,
};

/// `GET /api/media` — list media visible to the caller.
///
/// Auth-gated (any logged-in user). Filters out items marked `is_private`
/// in the DB that the caller is not authorised to view (via the same
/// space/uploader check used by the `/media/{path}` serving endpoint).
///
/// Items present on the filesystem but absent from the DB (e.g. theme
/// scaffolding assets, files restored out-of-band) are treated as public
/// and included — matching the historical behaviour and how the serving
/// endpoint resolves the same files.
///
/// Prior bug: this endpoint was on the public sub-router and returned
/// every filesystem entry to anonymous callers, leaking private filenames.
pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<Vec<MediaEntry>>, ApiError> {
    let entries = state.default_media_backend().list().await?;

    // Bulk-load every private row so the filter is one DB query, not N.
    let private_rows = sakka_db::media::list_private(&state.pool).await?;
    let private_by_name: std::collections::HashMap<String, sakka_db::media::MediaRow> =
        private_rows
            .into_iter()
            .map(|r| (r.filename.clone(), r))
            .collect();

    // Pre-resolve the visibility decision for each distinct space referenced
    // by a private entry. The serving endpoint's `can_view_private_media`
    // does two DB lookups per call (space + permission); memoizing per
    // space turns O(private-entries) DB queries into O(distinct-private-spaces).
    let mut space_visible: std::collections::HashMap<String, bool> =
        std::collections::HashMap::new();
    for entry in &entries {
        if !private_by_name.contains_key(&entry.name) {
            continue;
        }
        let Some(slug) = media::scoped_prefix(&entry.name) else {
            continue;
        };
        if space_visible.contains_key(slug) {
            continue;
        }
        let allowed = match sakka_db::spaces::get(&state.pool, slug)
            .await
            .ok()
            .flatten()
        {
            Some(s) if s.visibility == "private" => {
                sakka_db::permissions::has_any_role_in_space(&state.pool, auth_user.id, slug)
                    .await
                    .unwrap_or(false)
            }
            Some(_) => {
                sakka_db::permissions::has_write_role_in_space(&state.pool, auth_user.id, slug)
                    .await
                    .unwrap_or(false)
            }
            None => false,
        };
        space_visible.insert(slug.to_string(), allowed);
    }

    let mut visible = Vec::with_capacity(entries.len());
    for mut entry in entries {
        match private_by_name.get(&entry.name) {
            Some(row) => {
                let allowed = match media::scoped_prefix(&entry.name) {
                    Some(slug) => space_visible.get(slug).copied().unwrap_or(false),
                    None => row.uploaded_by == Some(auth_user.id),
                };
                if allowed {
                    apply_presigned_url(&mut entry, state.default_media_backend()).await;
                    visible.push(entry);
                }
            }
            None => visible.push(entry),
        }
    }
    Ok(Json(visible))
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct AdminMediaEntry {
    pub filename: String,
    pub content_type: String,
    pub size: i64,
    pub sha256: String,
    pub uploaded_at: i64,
    pub uploaded_by: Option<i64>,
    pub uploaded_by_name: Option<String>,
    pub url: String,
    pub backend: String,
    pub backend_kind: sakka_media::BackendKind,
    pub is_private: bool,
}

/// Default page size for paginated list endpoints.
const DEFAULT_PAGE_SIZE: i64 = 100;

/// How long a pre-signed GET URL for private media on an object-store
/// backend stays valid. One hour balances usability (a page held open a
/// while still has working image URLs) against the exposure window if a
/// signed URL leaks (e.g. via a shared screenshot, proxy log, or Referer
/// header).
const PRESIGNED_URL_EXPIRY_SECS: u32 = 3600;

/// Override `entry.url` with a short-lived pre-signed URL if `backend` mints
/// one for this filename. Used by `list()`, whose entries come from the
/// backend's own `list()` call (already carrying a URL — the raw public
/// bucket URL, for S3) rather than from `backend_base_url`. Callers must
/// only invoke this after confirming the entry is authorized for the caller
/// (private-visibility filter already passed), matching `resolve_media_url`'s
/// contract. A no-op for the local backend and on any signing failure, both
/// of which surface as `presigned_url` returning `None`.
async fn apply_presigned_url(entry: &mut MediaEntry, backend: &Arc<dyn sakka_media::MediaBackend>) {
    // Sign the private object's URL. If signing fails — or this is the local
    // backend, whose `presigned_url` returns `None` — fail CLOSED to the gated
    // /media path rather than leaving the raw public bucket URL that S3's list()
    // put on the entry (that URL would expose the private object). For the local
    // backend `list()` already produced exactly `/media/{name}`, so this is a
    // value-preserving no-op there.
    entry.url = backend
        .presigned_url(&entry.name, PRESIGNED_URL_EXPIRY_SECS)
        .await
        .unwrap_or_else(|| format!("/media/{}", entry.name));
}

/// Resolve the URL to return for one media row in a list response.
///
/// The local backend serves every file through the app's own gated
/// `/media/{path}` route, which re-checks visibility on every request — so
/// its rows always keep the plain backend URL, private or not. An
/// object-store backend (S3) instead serves the raw bucket object directly;
/// for a PUBLIC row that's fine (the plain public URL), but for a PRIVATE
/// row it would let anyone with the URL bypass the app's visibility check
/// entirely. So a private row on a non-local backend gets a short-lived
/// pre-signed GET URL instead — minted here, which is safe specifically
/// because every caller of this helper has already applied the private-
/// visibility filter before reaching it.
///
/// If signing fails, or the named backend isn't registered at runtime, a
/// private row fails CLOSED to the app's gated `/media` path (which 404s for a
/// non-local object and re-checks visibility) rather than degrading to the raw
/// public bucket URL, which would expose the private object.
async fn resolve_media_url(
    state: &AppState,
    media_config: &sakka_content::config::MediaConfig,
    backend: &str,
    filename: &str,
    is_private: bool,
) -> String {
    let plain_url = format!("{}/{}", media_config.backend_base_url(backend), filename);

    if !is_private
        || media::backend_kind_for_name(media_config, backend) == media::BackendKind::Local
    {
        return plain_url;
    }

    // Private object-store row: sign the URL. If signing fails, or the backend is
    // not registered at runtime, fail CLOSED to the app's gated /media path — do
    // NOT fall back to `plain_url` (the raw public bucket URL), which would expose
    // the private object. The gated path 404s for a non-local object and
    // re-checks visibility. (Signing is pure local HMAC and does not fail in
    // practice with our fixed expiry; this guards the principle and any future
    // change such as a configurable expiry.)
    let gated = || format!("/media/{}", filename);
    match state.backend(backend) {
        Some(b) => b
            .presigned_url(filename, PRESIGNED_URL_EXPIRY_SECS)
            .await
            .unwrap_or_else(gated),
        None => gated(),
    }
}

#[derive(Deserialize)]
pub struct AdminMediaQuery {
    pub uploader: Option<i64>,
    pub space: Option<String>,
    pub backend: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

/// `GET /api/admin/media[?uploader=<user_id>&limit=100&offset=0]`
///
/// Returns media metadata from the DB index, optionally filtered by uploader.
/// Unlike the public `GET /api/media` endpoint (which reads from the filesystem),
/// this returns richer metadata including uploader, sha256, url, and uploader name.
pub async fn list_admin(
    State(state): State<Arc<AppState>>,
    Query(query): Query<AdminMediaQuery>,
) -> Result<Json<Vec<AdminMediaEntry>>, ApiError> {
    let (limit, offset) = clamp_page(query.limit, query.offset, DEFAULT_PAGE_SIZE, 500);

    let config = SiteConfig::load(&state.project_dir)?;

    let entries: Vec<AdminMediaEntry> = match query.uploader {
        Some(uid) => {
            // Filtered by uploader — use the simple query, no username join needed.
            let rows = sakka_db::media::list_by_uploader(&state.pool, uid, limit, offset).await?;
            let mut out = Vec::with_capacity(rows.len());
            for r in rows {
                let url =
                    resolve_media_url(&state, &config.media, &r.backend, &r.filename, r.is_private)
                        .await;
                out.push(AdminMediaEntry {
                    url,
                    backend_kind: sakka_media::backend_kind_for_name(&config.media, &r.backend),
                    backend: r.backend,
                    filename: r.filename,
                    content_type: r.content_type,
                    size: r.size,
                    sha256: r.sha256,
                    uploaded_at: r.uploaded_at,
                    uploaded_by: r.uploaded_by,
                    uploaded_by_name: None,
                    is_private: r.is_private,
                });
            }
            out
        }
        None => {
            let rows = sakka_db::media::list_with_usernames(&state.pool, limit, offset).await?;
            let mut out = Vec::with_capacity(rows.len());
            for r in rows {
                let url = resolve_media_url(
                    &state,
                    &config.media,
                    &r.row.backend,
                    &r.row.filename,
                    r.row.is_private,
                )
                .await;
                out.push(AdminMediaEntry {
                    url,
                    backend_kind: sakka_media::backend_kind_for_name(&config.media, &r.row.backend),
                    backend: r.row.backend,
                    filename: r.row.filename,
                    content_type: r.row.content_type,
                    size: r.row.size,
                    sha256: r.row.sha256,
                    uploaded_at: r.row.uploaded_at,
                    uploaded_by: r.row.uploaded_by,
                    uploaded_by_name: r.uploaded_by_name,
                    is_private: r.row.is_private,
                });
            }
            out
        }
    };

    // Apply space filter if requested
    let entries = if let Some(ref space) = query.space {
        let prefix = format!("{}/", space);
        if space == "shared" {
            entries
                .into_iter()
                .filter(|e| !e.filename.contains('/'))
                .collect()
        } else {
            entries
                .into_iter()
                .filter(|e| e.filename.starts_with(&prefix))
                .collect()
        }
    } else {
        entries
    };

    // Apply backend filter if requested
    let entries = if let Some(ref backend) = query.backend {
        entries
            .into_iter()
            .filter(|e| e.backend == *backend)
            .collect()
    } else {
        entries
    };

    Ok(Json(entries))
}

/// A single media file scoped to one space, as returned to contributors.
///
/// Deliberately slimmer than [`AdminMediaEntry`]: it omits uploader identity,
/// sha256, timestamps, and backend internals. Those are admin-console details;
/// a space contributor only needs to reference the file (filename + URL) and
/// see its size, type, and privacy flag.
#[derive(Serialize, schemars::JsonSchema)]
pub struct SpaceMediaEntry {
    pub filename: String,
    pub url: String,
    pub size: i64,
    pub content_type: String,
    pub is_private: bool,
}

/// `GET /api/spaces/{space}/media` — per-space media, readable-scoped.
///
/// The contributor-facing counterpart to the admin-only
/// `GET /api/admin/media?space=`. Returns the media files belonging to one
/// space to any caller who can READ that space: a public/unlisted space is
/// open to any authenticated caller; a private space requires a per-space role.
///
/// `require_space_read` returns 404 (not 403) for an unreadable private space,
/// so a non-member cannot even confirm the space exists. Scoped media is stored
/// under the `"{space}/..."` filename prefix, mirroring how `list_admin`'s
/// `space=` filter narrows the index.
///
/// `is_private` rows are filtered with the same per-space decision as the
/// sibling `list` (GET /media) and the byte-serving gate
/// (`can_view_private_media`): a private space's rows go to any member; a
/// public/unlisted space's private rows go to write-role holders only. Without
/// this, the metadata (filename/url/size/type) of files whose bytes the
/// serving gate refuses would leak to any authenticated caller.
pub async fn list_for_space(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
) -> Result<Json<Vec<SpaceMediaEntry>>, ApiError> {
    let config = SiteConfig::load(&state.project_dir)?;
    let prefix = format!("{}/", space);

    // One decision covers every row: all listed rows share this space.
    let can_see_private = match sakka_db::spaces::get(&state.pool, &space)
        .await
        .ok()
        .flatten()
    {
        Some(s) if s.visibility == "private" => {
            sakka_db::permissions::has_any_role_in_space(&state.pool, auth_user.id, &space)
                .await
                .unwrap_or(false)
        }
        Some(_) => {
            sakka_db::permissions::has_write_role_in_space(&state.pool, auth_user.id, &space)
                .await
                .unwrap_or(false)
        }
        None => false,
    };

    let rows = sakka_db::media::list_with_usernames(&state.pool, 500, 0).await?;
    let filtered: Vec<_> = rows
        .into_iter()
        .filter(|r| r.row.filename.starts_with(&prefix))
        .filter(|r| can_see_private || !r.row.is_private)
        .collect();

    let mut entries = Vec::with_capacity(filtered.len());
    for r in filtered {
        let url = resolve_media_url(
            &state,
            &config.media,
            &r.row.backend,
            &r.row.filename,
            r.row.is_private,
        )
        .await;
        entries.push(SpaceMediaEntry {
            url,
            filename: r.row.filename,
            size: r.row.size,
            content_type: r.row.content_type,
            is_private: r.row.is_private,
        });
    }

    Ok(Json(entries))
}

pub async fn upload(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    mut multipart: Multipart,
) -> Result<Json<Vec<MediaEntry>>, ApiError> {
    require_content_creator(&auth_user)?;
    let mut uploaded = Vec::new();
    let mut space_prefix: Option<String> = None;
    let mut backend_name: Option<String> = None;

    while let Some(field) = multipart.next_field().await? {
        // Check for the optional "space" text field
        if field.name() == Some("space") {
            let value = field.text().await.unwrap_or_default();
            if !value.is_empty() {
                // Validate the space slug
                if !value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                    || value.starts_with('_')
                    || value.contains("..")
                {
                    return Err(ApiError::bad_request(format!(
                        "Invalid space slug: '{}'",
                        value
                    )));
                }
                space_prefix = Some(value);
            }
            continue;
        }

        // Check for the optional "backend" text field
        if field.name() == Some("backend") {
            let value = field.text().await.unwrap_or_default();
            if !value.is_empty() {
                if state.backend(&value).is_none() {
                    return Err(ApiError::bad_request(format!(
                        "Unknown backend: '{}'. Available: {:?}",
                        value,
                        state.media_backends.keys().collect::<Vec<_>>()
                    )));
                }
                backend_name = Some(value);
            }
            continue;
        }

        let raw_name = match field.file_name() {
            Some(name) => name.to_string(),
            None => continue,
        };

        let file_name = sanitize_filename(&raw_name)?;

        if !has_allowed_extension(&file_name) {
            return Err(ApiError::bad_request(format!(
                "File type not allowed: '{}'. Allowed: images, PDF, audio, video, fonts, archives.",
                file_name
            )));
        }

        // Derive the Content-Type from the (extension-allow-listed, magic-checked
        // below) filename rather than the client-supplied multipart field. The
        // local serve path already ignores the stored value and uses the
        // extension, but the S3 backend re-emits whatever is stored — so a
        // client-chosen type (e.g. text/html on a %PDF-prefixed file) would be
        // served back verbatim on an S3 origin. Trust the extension, not the client.
        let content_type = mime_guess::from_path(&file_name)
            .first_or_octet_stream()
            .to_string();

        let data = field.bytes().await?;

        if data.len() > MAX_FILE_SIZE {
            return Err(ApiError::bad_request(format!(
                "File '{}' exceeds maximum size of {} MB",
                file_name,
                MAX_FILE_SIZE / 1024 / 1024
            )));
        }

        // Per-space write gate: a scoped upload requires an actual write role in
        // that space. The require_content_creator check above is only the
        // system-tier minimum; without this, any authenticated user could inject
        // media into a space they cannot write to by setting the `space` field
        // (every other content-write path — posts::create etc. — checks this).
        // Unscoped (root) uploads stay at the system-tier gate: they touch no
        // space and the local backend refuses overwrites.
        if let Some(space) = &space_prefix {
            require_space_write(&state.pool, &auth_user, space).await?;
        }

        validate_magic_bytes(&data, &file_name)?;

        // SVG files need XSS sanitization — reject if they contain dangerous content
        if file_name.to_lowercase().ends_with(".svg") {
            validate_svg_safe(&data, &file_name)?;
        }

        // Strip EXIF/XMP/IPTC metadata and re-encode images to prevent
        // polyglot file attacks. Decodes to raw pixels (discards all
        // non-pixel data) then re-encodes in the original format.
        let data = match media::convert::sanitize_image(&data, &file_name) {
            Ok(Some(clean)) => {
                tracing::debug!(
                    "sanitized image: {} ({} → {} bytes)",
                    file_name,
                    data.len(),
                    clean.len()
                );
                clean.into()
            }
            Ok(None) => data, // not an image format we sanitize (GIF, SVG, video)
            Err(e) => {
                return Err(ApiError::bad_request(format!(
                    "image sanitization failed for '{}': {e}",
                    file_name
                )));
            }
        };

        // Apply space prefix if provided
        let scoped_name = match &space_prefix {
            Some(space) => format!("{}/{}", space, file_name),
            None => file_name.clone(),
        };

        let sha256 = Sha256::digest(&data)
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect::<String>();
        let size = data.len() as i64;

        let target_backend = backend_name.as_deref().unwrap_or(&state.default_backend);
        let media_backend = state
            .backend(target_backend)
            .ok_or_else(|| ApiError::internal(format!("Backend '{}' not found", target_backend)))?;

        let entry = media_backend
            .upload(&scoped_name, &data, &content_type)
            .await?;

        // Record in the media DB so ownership and metadata are queryable.
        // Default the file's privacy from the home space's visibility:
        // scoped uploads to a private space → private; otherwise → public.
        let is_private = derive_is_private_from_space(&state.pool, &scoped_name).await;
        let now = chrono::Utc::now().timestamp();
        // Keep the row around: it is the mint authority's source of truth for the
        // job's backend, so the encode-job enqueues below pass it to `submit`.
        let media_row = sakka_db::media::MediaRow {
            filename: scoped_name.clone(),
            content_type: content_type.clone(),
            size,
            sha256,
            uploaded_at: now,
            uploaded_by: if auth_user.id != 0 {
                Some(auth_user.id)
            } else {
                None
            },
            backend: target_backend.to_string(),
            is_private,
            probe_json: None,
        };
        if let Err(e) = insert_uploaded_media_row(&state.pool, &media_row).await {
            // The bytes were already written to the backend above. A file with no
            // media row is treated as PUBLIC by the serve gate, so a swallowed
            // row-insert failure on a private-space upload would leave a private
            // file served to anyone. Fail closed: roll back the orphaned bytes and
            // reject the upload rather than continue as success.
            eprintln!(
                "DB media upsert failed for {scoped_name}: {e} — rolling back uploaded bytes"
            );
            let _ = media_backend.delete(&scoped_name).await;
            return Err(ApiError::internal(
                "Failed to record uploaded media; the upload was rolled back",
            ));
        }

        let _ = sakka_db::audit::log(
            &state.pool,
            Some(auth_user.id).filter(|&id| id != 0),
            sakka_db::audit::actions::MEDIA_UPLOAD,
            Some("media"),
            Some(&scoped_name),
            None,
            None,
        )
        .await;

        // Attribute enqueued jobs to the uploader (id 0 = no real user → NULL,
        // never quota-limited) and check the per-user in-flight cap once for this
        // upload. When over quota we skip enqueueing encode jobs below; the
        // upload already succeeded and the original always serves.
        let creator = Some(auth_user.id).filter(|&id| id != 0);
        let over_quota = match creator {
            Some(uid) => sakka_db::baitai_jobs::count_pending_for_user(&state.pool, uid)
                .await
                .map(|n| n >= MAX_PENDING_JOBS_PER_USER)
                .unwrap_or(false),
            None => false,
        };

        // WebP stays inline (fast, libwebp, no external CLI) so every image gets
        // an immediate optimized variant. AVIF/JXL are offloaded to the
        // standalone baitai worker via the job queue — the main process
        // never spends CPU on them. No worker connected → those jobs simply wait.
        if media::convert::is_image_convertible(&scoped_name) {
            let full_config = load_convert_config(&state.pool).await;

            if full_config.webp_enabled {
                let backend = media_backend.clone();
                let name = scoped_name.clone();
                let source = data.to_vec();
                let webp_only = media::convert::ConvertConfig {
                    avif_enabled: false,
                    jxl_enabled: false,
                    ..full_config.clone()
                };
                let sem = state.conversion_semaphore.clone();
                tokio::spawn(async move {
                    let Ok(_permit) = sem.acquire().await else {
                        return;
                    };
                    let name2 = name.clone();
                    let result = tokio::task::spawn_blocking(move || {
                        media::convert::generate_image_variants(&source, &webp_only)
                    })
                    .await;
                    if let Ok(variants) = result
                        && let Some(webp) = variants.webp
                    {
                        let path = media::convert::image_variant_paths(&name2).webp;
                        if let Err(e) = backend.upload(&path, &webp, "image/webp").await {
                            eprintln!("webp variant for '{name2}' failed: {e}");
                        }
                    }
                });
            }

            let space = media::scoped_prefix(&scoped_name).map(|s| s.to_string());
            let image_jobs = jobs_to_enqueue(&full_config);
            if over_quota {
                if !image_jobs.is_empty() {
                    eprintln!(
                        "baitai: skipping {} image encode job(s) for '{scoped_name}': \
                         user {} at pending-job quota ({MAX_PENDING_JOBS_PER_USER})",
                        image_jobs.len(),
                        auth_user.id
                    );
                }
            } else {
                for (kind, quality) in image_jobs {
                    let Some(jk) = baitai_types::JobKind::parse(kind) else {
                        continue;
                    };
                    match crate::api::baitai_submit::submit(
                        &state,
                        &media_row,
                        space.as_deref(),
                        jk,
                        quality,
                        None,
                        creator,
                        None, // created_by_key: uploads are user-attributed, not key-attributed
                    )
                    .await
                    {
                        Ok(job_id) => {
                            crate::api::baitai_admin_handler::emit(&state, job_id, "pending", 0)
                        }
                        Err(e) => eprintln!("enqueue {kind} job for '{scoped_name}' failed: {e}"),
                    }
                }
            }
        }

        // Generate video thumbnail in the background (same semaphore).
        if media::convert::is_video_convertible(&scoped_name) {
            let config = load_convert_config(&state.pool).await;
            if config.generate_video_thumbnails {
                let backend = media_backend.clone();
                let name = scoped_name.clone();
                let source = data.to_vec();
                let sem = state.conversion_semaphore.clone();
                tokio::spawn(async move {
                    let Ok(_permit) = sem.acquire().await else {
                        return;
                    };
                    let name2 = name.clone();
                    let result = tokio::task::spawn_blocking(move || {
                        media::convert::video::extract_thumbnail(&source, 1.0)
                    })
                    .await;
                    if let Ok(Ok(Some(thumb))) = result {
                        let thumb_path = media::convert::video::thumbnail_path(&name2);
                        if let Err(e) = backend.upload(&thumb_path, &thumb, "image/jpeg").await {
                            eprintln!("Video thumbnail for '{name2}' failed: {e}");
                        }
                    }
                });
            }

            // Enqueue a video transcode job when any transcoding flag is on.
            // The sanitized `scoped_name` (same as the image enqueue uses) is
            // the canonical filename; params are snapshotted at enqueue time so
            // the worker has a stable spec even if settings change mid-flight.
            let v = load_video_params(&state.pool).await;
            if v.normalize || v.optimize || v.av1 {
                if over_quota {
                    eprintln!(
                        "baitai: skipping video encode job for '{scoped_name}': \
                         user {} at pending-job quota ({MAX_PENDING_JOBS_PER_USER})",
                        auth_user.id
                    );
                } else {
                    let space = media::scoped_prefix(&scoped_name).map(|s| s.to_string());
                    let params = serde_json::to_string(&v).ok();
                    match crate::api::baitai_submit::submit(
                        &state,
                        &media_row,
                        space.as_deref(),
                        baitai_types::JobKind::Video,
                        0,
                        params.as_deref(),
                        creator,
                        None, // created_by_key: uploads are user-attributed, not key-attributed
                    )
                    .await
                    {
                        Ok(job_id) => {
                            crate::api::baitai_admin_handler::emit(&state, job_id, "pending", 0)
                        }
                        Err(e) => eprintln!("enqueue video job for '{scoped_name}' failed: {e}"),
                    }
                }
            }

            // Probe video source specs and store on the media row (best-effort).
            {
                let pool2 = state.pool.clone();
                let name2 = scoped_name.clone();
                let source2 = data.to_vec();
                let sem = state.conversion_semaphore.clone();
                tokio::spawn(async move {
                    let Ok(_permit) = sem.acquire().await else {
                        return;
                    };
                    let name3 = name2.clone();
                    let result = tokio::task::spawn_blocking(move || {
                        sakka_media::convert::video::probe(&source2, &name3)
                    })
                    .await;
                    if let Ok(Some(p)) = result {
                        if let Ok(json) = serde_json::to_string(&p) {
                            if let Err(e) =
                                sakka_db::media::set_probe_json(&pool2, &name2, &json).await
                            {
                                eprintln!("probe_json set for '{name2}' failed: {e}");
                            }
                        }
                    }
                });
            }
        }

        uploaded.push(entry);
    }

    Ok(Json(uploaded))
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(filename): Path<String>,
) -> Result<Json<DeletedName>, ApiError> {
    // RBAC: system admins can delete anything; everyone else only their own
    // uploads. Files not in the DB (legacy) have uploaded_by = None, which
    // require_owner_or_admin treats as admin-only.
    let db_row = sakka_db::media::find(&state.pool, &filename).await?;
    let uploaded_by = db_row.as_ref().and_then(|row| row.uploaded_by);
    require_owner_or_admin(&auth_user, uploaded_by)?;

    // Determine which backend holds this file
    let backend_name = db_row
        .as_ref()
        .map(|r| r.backend.as_str())
        .unwrap_or(&state.default_backend);
    let media_backend = state
        .backend(backend_name)
        .ok_or_else(|| ApiError::internal(format!("Backend '{}' not found", backend_name)))?;

    media_backend.delete(&filename).await?;

    // Clean up optimized variants if they exist
    for path in media::convert::image_variant_paths(&filename).all() {
        let _ = media_backend.delete(path).await;
    }
    // Clean up video thumbnail if it exists
    let _ = media_backend
        .delete(&media::convert::video::thumbnail_path(&filename))
        .await;

    if let Err(e) = sakka_db::media::delete(&state.pool, &filename).await {
        eprintln!("DB media delete failed: {}", e);
    }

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

    // Resolve every file's backend in one query instead of a `find` per file.
    // Lenient on read error (empty map → default backend), matching the prior
    // per-file `.ok().flatten()` best-effort behaviour.
    let rows = sakka_db::media::find_many(&state.pool, &body.filenames)
        .await
        .unwrap_or_default();

    for filename in &body.filenames {
        // Look up which backend holds this file
        let backend_name = rows
            .get(filename)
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
                // Clean up optimized variants
                for path in media::convert::image_variant_paths(filename).all() {
                    let _ = media_backend.delete(path).await;
                }
                if let Err(e) = sakka_db::media::delete(&state.pool, filename).await {
                    eprintln!("DB media delete failed for {}: {}", filename, e);
                }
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
    let rows = sakka_db::media::find_many(&state.pool, &body.filenames)
        .await
        .unwrap_or_default();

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
    .map_err(|e| ApiError::internal(format!("usage scan failed: {}", e)))?;

    Ok(Json(results))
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

    sakka_db::media::set_visibility(&state.pool, &path, payload.is_private)
        .await
        .map_err(|e| ApiError::internal(format!("DB error: {e}")))?;

    Ok(Json(SetVisibilityResponse {
        is_private: payload.is_private,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- Path traversal (validate_slug from parent mod) ---

    #[test]
    fn path_traversal_rejected() {
        use super::super::validate_slug;

        assert!(validate_slug("..").is_err(), ".. should be rejected");
        assert!(validate_slug(".").is_err(), ". should be rejected");
        assert!(validate_slug("../etc/passwd").is_err());
        assert!(validate_slug("..\\windows\\system32").is_err());
        assert!(
            validate_slug("foo/bar").is_err(),
            "slash should be rejected"
        );
        assert!(
            validate_slug("foo\\bar").is_err(),
            "backslash should be rejected"
        );
        assert!(validate_slug("").is_err(), "empty slug should be rejected");
        assert!(
            validate_slug("foo\0bar").is_err(),
            "null byte should be rejected"
        );
    }

    #[test]
    fn valid_slugs_accepted() {
        use super::super::validate_slug;

        assert!(validate_slug("hello-world").is_ok());
        assert!(validate_slug("post-123").is_ok());
        assert!(validate_slug("a").is_ok());
        assert!(validate_slug("my_post").is_ok());
    }

    // --- Usage scanning (filesystem-based) ---

    /// Helper: create a .typ file inside content/<space>/<category>/<slug>.typ
    fn write_typ(content_dir: &std::path::Path, space: &str, cat: &str, slug: &str, body: &str) {
        let dir = content_dir.join(space).join(cat);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{slug}.typ")), body).unwrap();
    }

    /// Scan a temp content dir for references to `needle`.
    fn scan_usage(content_dir: &std::path::Path, filename: &str) -> Vec<MediaUsage> {
        let needle = format!("\"{}\"", filename);
        let mut results = Vec::new();

        for entry in walkdir::WalkDir::new(content_dir)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("typ") {
                continue;
            }
            let content = std::fs::read_to_string(path).unwrap();
            if !content.contains(&needle) {
                continue;
            }

            let rel = path.strip_prefix(content_dir).unwrap();
            let components: Vec<_> = rel.components().collect();
            if components.len() != 3 {
                continue;
            }

            let space = components[0].as_os_str().to_string_lossy().to_string();
            let category = components[1].as_os_str().to_string_lossy().to_string();
            let slug = path.file_stem().unwrap().to_string_lossy().to_string();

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
    }

    #[test]
    fn usage_finds_matching_posts() {
        let tmp = tempfile::TempDir::new().unwrap();
        let content = tmp.path();

        write_typ(
            content,
            "blog",
            "tutorials",
            "getting-started",
            "// title: Getting Started Guide\n#media(\"photo.jpg\")",
        );
        write_typ(
            content,
            "blog",
            "general",
            "about",
            "// title: About Us\nSome text with #web-img(\"photo.jpg\") embedded.",
        );
        write_typ(
            content,
            "wiki",
            "guides",
            "overview",
            "// title: Overview\nNo reference to the file here.",
        );

        let results = scan_usage(content, "photo.jpg");
        assert_eq!(results.len(), 2);
        assert!(
            results
                .iter()
                .any(|r| r.slug == "getting-started" && r.title == "Getting Started Guide")
        );
        assert!(
            results
                .iter()
                .any(|r| r.slug == "about" && r.title == "About Us")
        );
    }

    #[test]
    fn usage_returns_empty_when_no_matches() {
        let tmp = tempfile::TempDir::new().unwrap();
        let content = tmp.path();

        write_typ(
            content,
            "blog",
            "posts",
            "hello",
            "// title: Hello World\nNo media here.",
        );

        let results = scan_usage(content, "nonexistent.png");
        assert!(results.is_empty());
    }

    #[test]
    fn usage_title_falls_back_to_slug() {
        let tmp = tempfile::TempDir::new().unwrap();
        let content = tmp.path();

        write_typ(
            content,
            "blog",
            "posts",
            "untitled",
            "No title frontmatter.\n#carousel(\"banner.png\")",
        );

        let results = scan_usage(content, "banner.png");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "untitled");
    }

    // --- Upload `is_private` default-from-space-visibility ---

    /// Build a minimal `SpaceRow` with the given slug and visibility.
    fn space_row(slug: &str, visibility: &str) -> sakka_db::spaces::SpaceRow {
        sakka_db::spaces::SpaceRow {
            slug: slug.into(),
            name: slug.into(),
            description: None,
            theme: None,
            space_type: "wiki".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: None,
            visibility: visibility.into(),
            default_visibility: None,
            default_license: None,
            sort_order: 0,
            backend_name: None,
            git_remote: None,
            cover_video: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
        }
    }

    /// Mimic the upload handler's row-write path for a single file: derive
    /// `is_private` from the home space and insert via the shared helper.
    /// Bypasses multipart parsing and backend upload so the test can focus
    /// on the visibility-derivation contract.
    async fn upload_for_test(
        pool: &sakka_db::Pool,
        auth_user: &AuthUser,
        filename: &str,
        bytes: &[u8],
    ) -> anyhow::Result<()> {
        use sha2::{Digest, Sha256};
        let sha = Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect::<String>();
        let is_private = derive_is_private_from_space(pool, filename).await;
        insert_uploaded_media_row(
            pool,
            &sakka_db::media::MediaRow {
                filename: filename.to_string(),
                content_type: "image/png".into(),
                size: bytes.len() as i64,
                sha256: sha,
                uploaded_at: chrono::Utc::now().timestamp(),
                uploaded_by: if auth_user.id != 0 {
                    Some(auth_user.id)
                } else {
                    None
                },
                backend: "local".into(),
                is_private,
                probe_json: None,
            },
        )
        .await
    }

    #[tokio::test]
    async fn upload_to_private_space_defaults_is_private_true() {
        use crate::api::posts::tests::make_state;

        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        sakka_db::spaces::insert(&state.pool, &space_row("private-notes", "private"))
            .await
            .unwrap();

        let user_id = sakka_db::users::create(
            &state.pool,
            "alice_priv",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&state.pool, user_id, "private-notes", "author")
            .await
            .unwrap();

        let auth_user = AuthUser {
            id: user_id,
            username: "alice_priv".into(),
            role: "admin".into(),
        };

        upload_for_test(
            &state.pool,
            &auth_user,
            "private-notes/cover.png",
            b"png-bytes",
        )
        .await
        .unwrap();

        let row = sakka_db::media::find(&state.pool, "private-notes/cover.png")
            .await
            .unwrap()
            .unwrap();
        assert!(
            row.is_private,
            "file uploaded to private space should default to is_private=true"
        );
    }

    #[tokio::test]
    async fn upload_to_public_space_defaults_is_private_false() {
        use crate::api::posts::tests::make_state;

        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        sakka_db::spaces::insert(&state.pool, &space_row("public-blog", "public"))
            .await
            .unwrap();

        let user_id = sakka_db::users::create(
            &state.pool,
            "alice_pub",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&state.pool, user_id, "public-blog", "author")
            .await
            .unwrap();

        let auth_user = AuthUser {
            id: user_id,
            username: "alice_pub".into(),
            role: "admin".into(),
        };

        upload_for_test(
            &state.pool,
            &auth_user,
            "public-blog/cover.png",
            b"png-bytes",
        )
        .await
        .unwrap();

        let row = sakka_db::media::find(&state.pool, "public-blog/cover.png")
            .await
            .unwrap()
            .unwrap();
        assert!(
            !row.is_private,
            "file uploaded to public space should default to is_private=false"
        );
    }

    #[tokio::test]
    async fn upload_unscoped_defaults_is_private_false() {
        use crate::api::posts::tests::make_state;

        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = sakka_db::users::create(
            &state.pool,
            "carol_un",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        let auth_user = AuthUser {
            id: user_id,
            username: "carol_un".into(),
            role: "admin".into(),
        };

        upload_for_test(&state.pool, &auth_user, "global-logo.png", b"png-bytes")
            .await
            .unwrap();

        let row = sakka_db::media::find(&state.pool, "global-logo.png")
            .await
            .unwrap()
            .unwrap();
        assert!(
            !row.is_private,
            "unscoped file should default to is_private=false (public)"
        );
    }

    // ── set_visibility endpoint ────────────────────────────────────────

    #[tokio::test]
    async fn set_visibility_endpoint_toggles_to_private() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;
        let space_row = sakka_db::spaces::SpaceRow {
            slug: "blog".into(),
            name: "Blog".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            cover: None,
            cover_remix_id: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            sort_order: 0,
            backend_name: None,
            git_remote: None,
            sections_json: None,
            cover_video: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
        };
        sakka_db::spaces::insert(&state.pool, &space_row)
            .await
            .unwrap();
        let user_id = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&state.pool, user_id, "blog", "author")
            .await
            .unwrap();

        sakka_db::media::upsert(
            &state.pool,
            &sakka_db::media::MediaRow {
                filename: "blog/photo.png".into(),
                content_type: "image/png".into(),
                size: 100,
                sha256: "deadbeef".into(),
                uploaded_at: 1000,
                uploaded_by: Some(user_id),
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();

        let auth = crate::api::auth::AuthUser {
            id: user_id,
            username: "alice".into(),
            role: "admin".into(),
        };
        let res = set_visibility(
            axum::extract::State(state.clone()),
            axum::Extension(auth),
            axum::extract::Path("blog/photo.png".into()),
            axum::Json(SetVisibilityRequest { is_private: true }),
        )
        .await
        .expect("set_visibility should succeed");
        assert!(res.0.is_private);

        let row = sakka_db::media::find(&state.pool, "blog/photo.png")
            .await
            .unwrap()
            .unwrap();
        assert!(row.is_private);
    }

    #[tokio::test]
    async fn set_visibility_endpoint_rejects_unauthenticated() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;
        sakka_db::media::upsert(
            &state.pool,
            &sakka_db::media::MediaRow {
                filename: "test.png".into(),
                content_type: "image/png".into(),
                size: 100,
                sha256: "deadbeef".into(),
                uploaded_at: 1000,
                uploaded_by: None,
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();

        let anon = crate::api::auth::AuthUser {
            id: 0,
            username: "".into(),
            role: "".into(),
        };
        let err = set_visibility(
            axum::extract::State(state.clone()),
            axum::Extension(anon),
            axum::extract::Path("test.png".into()),
            axum::Json(SetVisibilityRequest { is_private: true }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn set_visibility_endpoint_rejects_non_space_writer() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;
        let space_row = sakka_db::spaces::SpaceRow {
            slug: "blog".into(),
            name: "Blog".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            cover: None,
            cover_remix_id: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            sort_order: 0,
            backend_name: None,
            git_remote: None,
            sections_json: None,
            cover_video: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
        };
        sakka_db::spaces::insert(&state.pool, &space_row)
            .await
            .unwrap();
        let alice_id = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&state.pool, alice_id, "blog", "author")
            .await
            .unwrap();

        let bob_id = sakka_db::users::create(
            &state.pool,
            "bob",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        // Bob has NO role in "blog".

        sakka_db::media::upsert(
            &state.pool,
            &sakka_db::media::MediaRow {
                filename: "blog/photo.png".into(),
                content_type: "image/png".into(),
                size: 100,
                sha256: "deadbeef".into(),
                uploaded_at: 1000,
                uploaded_by: Some(alice_id),
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();

        let bob_auth = crate::api::auth::AuthUser {
            id: bob_id,
            username: "bob".into(),
            role: "admin".into(),
        };
        let err = set_visibility(
            axum::extract::State(state.clone()),
            axum::Extension(bob_auth),
            axum::extract::Path("blog/photo.png".into()),
            axum::Json(SetVisibilityRequest { is_private: true }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn set_visibility_endpoint_returns_404_for_missing_file() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;
        let user_id = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        let auth = crate::api::auth::AuthUser {
            id: user_id,
            username: "alice".into(),
            role: "admin".into(),
        };

        let err = set_visibility(
            axum::extract::State(state.clone()),
            axum::Extension(auth),
            axum::extract::Path("nonexistent.png".into()),
            axum::Json(SetVisibilityRequest { is_private: true }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
    }

    // ── /api/media list privacy: regression tests for the public leak ────
    //
    // Background: `/api/media` (GET) used to be on the *public* sub-router
    // and returned every filesystem entry — including files marked
    // `is_private = true` in the DB — to anonymous callers. Two issues:
    //   (1) anonymous callers received any listing at all;
    //   (2) authenticated callers received private filenames they could
    //       not access via the serving endpoint.
    //
    // Fix: route moved to the protected sub-router, and the handler now
    // filters entries through `can_view_private_media` (the same gate
    // used by the file-serving endpoint).
    //
    // The handler reads from the filesystem backend, so these tests write
    // real files into the project's `media/` directory in addition to
    // inserting DB rows, mirroring what an actual upload would produce.

    /// Write `bytes` to `<project>/media/<filename>` and insert a matching
    /// DB row, so both halves of the listing pipeline (filesystem + DB)
    /// observe the file.
    async fn place_media_file(
        state: &AppState,
        filename: &str,
        bytes: &[u8],
        is_private: bool,
        uploaded_by: Option<i64>,
    ) {
        use sha2::{Digest, Sha256};
        let media_dir = state.project_dir.join("media");
        if let Some(parent) = std::path::Path::new(filename).parent() {
            std::fs::create_dir_all(media_dir.join(parent)).unwrap();
        }
        std::fs::write(media_dir.join(filename), bytes).unwrap();

        let sha = Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect::<String>();
        sakka_db::media::upsert(
            &state.pool,
            &sakka_db::media::MediaRow {
                filename: filename.to_string(),
                content_type: "image/png".into(),
                size: bytes.len() as i64,
                sha256: sha,
                uploaded_at: chrono::Utc::now().timestamp(),
                uploaded_by,
                backend: "local".into(),
                is_private,
                probe_json: None,
            },
        )
        .await
        .unwrap();
        // Persist the visibility flag — upsert preserves it on conflict,
        // but on the first insert this is the source of truth.
        sakka_db::media::set_visibility(&state.pool, filename, is_private)
            .await
            .unwrap();
    }

    /// Create a user and (optionally) grant them a role in a space.
    async fn make_user(
        state: &AppState,
        username: &str,
        space: Option<(&str, &str)>, // (space_slug, role)
    ) -> AuthUser {
        let uid = sakka_db::users::create(
            &state.pool,
            username,
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        if let Some((slug, role)) = space {
            sakka_db::permissions::set(&state.pool, uid, slug, role)
                .await
                .unwrap();
        }
        AuthUser {
            id: uid,
            username: username.into(),
            role: "user".into(),
        }
    }

    #[tokio::test]
    async fn list_filters_private_space_files_for_non_member() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;
        sakka_db::spaces::insert(&state.pool, &space_row("public-blog", "public"))
            .await
            .unwrap();
        sakka_db::spaces::insert(&state.pool, &space_row("private-notes", "private"))
            .await
            .unwrap();

        // Uploader of the private file is some other user.
        let owner = make_user(&state, "owner", Some(("private-notes", "author"))).await;
        place_media_file(
            &state,
            "public-blog/cover.png",
            b"public-bytes",
            false,
            Some(owner.id),
        )
        .await;
        place_media_file(
            &state,
            "private-notes/secret.pdf",
            b"secret-bytes",
            true,
            Some(owner.id),
        )
        .await;

        // A logged-in viewer with no membership in private-notes.
        let viewer = make_user(&state, "viewer", None).await;

        let resp = list(axum::extract::State(state), axum::Extension(viewer))
            .await
            .unwrap();
        let names: Vec<String> = resp.0.iter().map(|e| e.name.clone()).collect();
        assert!(
            names.contains(&"public-blog/cover.png".to_string()),
            "public file must be listed"
        );
        assert!(
            !names.contains(&"private-notes/secret.pdf".to_string()),
            "private filename must NOT leak to a non-member: got {names:?}"
        );
    }

    #[tokio::test]
    async fn list_includes_private_space_files_for_member() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;
        sakka_db::spaces::insert(&state.pool, &space_row("private-notes", "private"))
            .await
            .unwrap();

        let owner = make_user(&state, "owner", Some(("private-notes", "author"))).await;
        place_media_file(
            &state,
            "private-notes/secret.pdf",
            b"x",
            true,
            Some(owner.id),
        )
        .await;

        // A second member of the space — `reader` role is enough for a private
        // space (matches the serving endpoint's policy).
        let reader = make_user(&state, "reader", Some(("private-notes", "reader"))).await;

        let resp = list(axum::extract::State(state), axum::Extension(reader))
            .await
            .unwrap();
        let names: Vec<String> = resp.0.iter().map(|e| e.name.clone()).collect();
        assert!(
            names.contains(&"private-notes/secret.pdf".to_string()),
            "space members must still see private files in their spaces: got {names:?}"
        );
    }

    #[tokio::test]
    async fn list_includes_filesystem_entries_without_db_rows() {
        // Files that exist on disk but have no `media` row (e.g. legacy
        // assets, theme scaffolding placed out-of-band) are treated as
        // public — same as how the file-serving endpoint resolves them.
        let tmp = tempfile::TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;

        std::fs::create_dir_all(state.project_dir.join("media")).unwrap();
        std::fs::write(state.project_dir.join("media").join("legacy.png"), b"x").unwrap();

        let user = make_user(&state, "viewer", None).await;
        let resp = list(axum::extract::State(state), axum::Extension(user))
            .await
            .unwrap();
        let names: Vec<String> = resp.0.iter().map(|e| e.name.clone()).collect();
        assert!(
            names.contains(&"legacy.png".to_string()),
            "filesystem entries without DB rows must be returned (treated as public)"
        );
    }

    // ── apply_presigned_url: the GET /api/media (`list`) URL rewrite ─────
    //
    // `list()` gets its entries (URL included) from the backend's own
    // `list()` call rather than from `backend_base_url`, so it needs its own
    // small helper rather than `resolve_media_url`. These test the helper in
    // isolation — no DB, no AppState, no network.

    #[tokio::test]
    async fn apply_presigned_url_is_a_noop_for_local_backend() {
        let tmp = tempfile::TempDir::new().unwrap();
        let backend: Arc<dyn sakka_media::MediaBackend> =
            Arc::new(sakka_media::local::LocalBackend::new(tmp.path()));
        let mut entry = MediaEntry {
            name: "secret.png".into(),
            size: 4,
            url: "/media/secret.png".into(),
        };

        apply_presigned_url(&mut entry, &backend).await;

        assert_eq!(
            entry.url, "/media/secret.png",
            "local backend keeps the app-gated /media path — its fail-closed fallback \
             equals the URL list() produced, so a value-preserving no-op"
        );
    }

    #[cfg(feature = "s3")]
    #[tokio::test]
    async fn apply_presigned_url_signs_for_s3_backend() {
        let config = sakka_content::config::BackendConfig {
            backend_type: "s3".into(),
            endpoint: Some("https://s3.example.com".into()),
            bucket: Some("test-bucket".into()),
            region: Some("us-west-2".into()),
            access_key: Some("AKIATEST".into()),
            secret_key: Some("secrettest".into()),
            public_url: Some("https://cdn.example.com".into()),
            path_style: false,
        };
        let backend: Arc<dyn sakka_media::MediaBackend> = Arc::new(
            sakka_media::s3::S3Backend::from_backend_config(&config, "remote")
                .expect("valid s3 backend config"),
        );
        let mut entry = MediaEntry {
            name: "space/secret.png".into(),
            size: 4,
            url: "https://cdn.example.com/space/secret.png".into(),
        };

        apply_presigned_url(&mut entry, &backend).await;

        assert!(
            entry.url.contains("X-Amz-Signature="),
            "S3 backend must rewrite the URL to a signed one, got: {}",
            entry.url
        );
    }

    // ── list_admin pagination clamp ───────────────────────────────────────
    //
    // `?limit=-1` must clamp to the floor (1), not fall through to SQLite's
    // negative-LIMIT-means-unbounded behavior.

    #[tokio::test]
    async fn list_admin_clamps_negative_limit() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;
        // list_admin resolves each entry's URL through SiteConfig, so it needs
        // a minimal sakka.toml — the bare TempDir from make_state has none.
        std::fs::write(
            tmp.path().join("sakka.toml"),
            "title = \"Test Site\"\nbase_url = \"http://localhost\"\n",
        )
        .unwrap();

        for i in 0..5u8 {
            sakka_db::media::upsert(
                &state.pool,
                &sakka_db::media::MediaRow {
                    filename: format!("photo-{i}.png"),
                    content_type: "image/png".into(),
                    size: 100,
                    sha256: format!("sha{i}"),
                    uploaded_at: 1000 + i as i64,
                    uploaded_by: None,
                    backend: "local".into(),
                    is_private: false,
                    probe_json: None,
                },
            )
            .await
            .unwrap();
        }

        let Json(entries) = list_admin(
            State(state),
            Query(AdminMediaQuery {
                uploader: None,
                space: None,
                backend: None,
                limit: Some(-1),
                offset: Some(-1),
            }),
        )
        .await
        .unwrap();

        assert_eq!(
            entries.len(),
            1,
            "negative limit must clamp to the floor (1), not disable the cap"
        );
    }

    // ── resolve_media_url: is_private × backend-kind routing ─────────────
    //
    // `--features s3` only. `S3Backend::presigned_url` (proven to actually
    // sign in sakka-media's own test suite) is exercised here through the
    // routing logic the list handlers depend on: a private row on a
    // non-local backend must be signed; a public row, or any row on the
    // local backend (which always serves through the app's own gated
    // `/media/{path}` route), must keep the plain backend URL unchanged.
    #[cfg(feature = "s3")]
    mod resolve_media_url_tests {
        use super::*;
        use sakka_content::config::BackendConfig;

        fn s3_backend_config() -> BackendConfig {
            BackendConfig {
                backend_type: "s3".into(),
                endpoint: Some("https://s3.example.com".into()),
                bucket: Some("test-bucket".into()),
                region: Some("us-west-2".into()),
                access_key: Some("AKIATEST".into()),
                secret_key: Some("secrettest".into()),
                public_url: Some("https://cdn.example.com".into()),
                path_style: false,
            }
        }

        fn local_backend_config() -> BackendConfig {
            BackendConfig {
                backend_type: "local".into(),
                endpoint: None,
                bucket: None,
                region: None,
                access_key: None,
                secret_key: None,
                public_url: None,
                path_style: false,
            }
        }

        /// Build an `AppState` with a "remote" S3 backend registered
        /// alongside the default "local" one, plus a matching `MediaConfig`
        /// so `resolve_media_url`'s `backend_base_url` /
        /// `backend_kind_for_name` calls resolve both names. `presign_get` is
        /// a pure local HMAC (SigV4) op, so building a real `S3Backend` here
        /// makes no network call.
        async fn state_with_s3_backend(
            tmp: &std::path::Path,
        ) -> (Arc<AppState>, sakka_content::config::MediaConfig) {
            let pool = sakka_db::test_support::pool().await;
            let mut state = crate::serve::test_app_state(tmp, pool).await;

            let s3_backend =
                sakka_media::s3::S3Backend::from_backend_config(&s3_backend_config(), "remote")
                    .expect("valid s3 backend config");
            state.media_backends.insert(
                "remote".to_string(),
                Arc::new(s3_backend) as Arc<dyn sakka_media::MediaBackend>,
            );

            let mut media_config = sakka_content::config::MediaConfig::default();
            media_config
                .backends
                .insert("local".to_string(), local_backend_config());
            media_config
                .backends
                .insert("remote".to_string(), s3_backend_config());

            (Arc::new(state), media_config)
        }

        #[tokio::test]
        async fn private_row_on_s3_backend_gets_presigned_url() {
            let tmp = tempfile::TempDir::new().unwrap();
            let (state, media_config) = state_with_s3_backend(tmp.path()).await;

            let url =
                resolve_media_url(&state, &media_config, "remote", "space/secret.png", true).await;

            assert!(
                url.contains("X-Amz-Signature="),
                "private row on a non-local backend must get a signed URL, got: {url}"
            );
        }

        #[tokio::test]
        async fn public_row_on_s3_backend_keeps_plain_url() {
            let tmp = tempfile::TempDir::new().unwrap();
            let (state, media_config) = state_with_s3_backend(tmp.path()).await;

            let url =
                resolve_media_url(&state, &media_config, "remote", "space/public.png", false).await;

            assert_eq!(
                url, "https://cdn.example.com/space/public.png",
                "public row must keep the plain public URL unchanged, got: {url}"
            );
        }

        #[tokio::test]
        async fn private_row_on_local_backend_keeps_media_path() {
            let tmp = tempfile::TempDir::new().unwrap();
            let (state, media_config) = state_with_s3_backend(tmp.path()).await;

            let url =
                resolve_media_url(&state, &media_config, "local", "space/secret.png", true).await;

            assert_eq!(
                url, "/media/space/secret.png",
                "private row on the local backend must keep the app-gated /media path, got: {url}"
            );
        }

        #[tokio::test]
        async fn public_row_on_local_backend_keeps_media_path() {
            let tmp = tempfile::TempDir::new().unwrap();
            let (state, media_config) = state_with_s3_backend(tmp.path()).await;

            let url =
                resolve_media_url(&state, &media_config, "local", "space/public.png", false).await;

            assert_eq!(url, "/media/space/public.png");
        }

        #[tokio::test]
        async fn private_row_on_unregistered_s3_backend_fails_closed_to_gated_path() {
            let tmp = tempfile::TempDir::new().unwrap();
            let (state, mut media_config) = state_with_s3_backend(tmp.path()).await;

            // Declared as an s3-typed backend in config, but never inserted into
            // state.media_backends (e.g. it failed to construct at startup).
            // resolve_media_url must fail CLOSED — route through the gated /media
            // path, NOT the raw public bucket URL, which would expose the private
            // object — instead of panicking or breaking the whole list response.
            media_config.backends.insert(
                "ghost-s3".to_string(),
                BackendConfig {
                    public_url: Some("https://ghost-cdn.example.com".into()),
                    ..s3_backend_config()
                },
            );

            let url =
                resolve_media_url(&state, &media_config, "ghost-s3", "space/secret.png", true)
                    .await;

            assert_eq!(
                url, "/media/space/secret.png",
                "a private row whose backend isn't registered must fail closed to the gated /media \
                 path, not the raw public URL, got: {url}"
            );
        }
    }
}
