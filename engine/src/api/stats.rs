use std::path::Path;
use std::sync::Arc;

use axum::extract::State;
use axum::response::Json;
use fs2::available_space;
use serde::Serialize;

use axum::Extension;

use crate::api::auth::AuthUser;
use crate::api::{require_admin, ApiError};
use crate::serve::AppState;

#[derive(Serialize)]
pub struct DiskUsage {
    /// Size of the media directory in bytes.
    pub media_bytes: u64,
    /// Size of the content directory in bytes.
    pub content_bytes: u64,
    /// Size of the build output directory in bytes.
    pub output_bytes: u64,
    /// Size of the database file in bytes.
    pub db_bytes: u64,
    /// Total of all tracked directories.
    pub total_bytes: u64,
    /// Free space on the disk volume (0 if unavailable).
    pub disk_free: u64,
    /// Storage quota in bytes. 0 = unlimited (self-hosted).
    pub quota: u64,
}

#[derive(Serialize)]
pub struct MediaTypeBreakdown {
    pub images: u64,
    pub video: u64,
    pub audio: u64,
    pub other: u64,
}

#[derive(Serialize)]
pub struct BackendStats {
    pub name: String,
    pub file_count: u64,
    pub total_bytes: u64,
}

#[derive(Serialize)]
pub struct StatsResponse {
    pub disk: DiskUsage,
    pub media_types: MediaTypeBreakdown,
    pub media_file_count: u64,
    pub backends: Vec<BackendStats>,
}

pub async fn get_stats(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<StatsResponse>, ApiError> {
    require_admin(&auth_user)?;
    let project_dir = &state.project_dir;

    // Directory sizes
    let media_bytes = dir_size(&project_dir.join("media"));
    let content_bytes = dir_size(&project_dir.join("content"));
    let output_bytes = dir_size(&state.output_dir);
    let db_bytes = std::fs::metadata(project_dir.join("sakka.db"))
        .map(|m| m.len()).unwrap_or(0);
    let total_bytes = media_bytes + content_bytes + output_bytes + db_bytes;

    // Free disk space via fs2
    let disk_free = available_space(project_dir).unwrap_or(0);

    // Storage quota from settings (0 = unlimited)
    let quota = sakka_db::settings::get(&state.pool, "storage_quota").await
        .ok().flatten()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);

    // Media type breakdown from database
    let rows = sakka_db::media::list(&state.pool, 10_000, 0).await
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
        disk: DiskUsage {
            media_bytes,
            content_bytes,
            output_bytes,
            db_bytes,
            total_bytes,
            disk_free,
            quota,
        },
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

/// Recursively compute directory size in bytes.
fn dir_size(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    let mut total = 0u64;
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            if meta.is_file() {
                total += meta.len();
            } else if meta.is_dir() {
                total += dir_size(&entry.path());
            }
        }
    }
    total
}
