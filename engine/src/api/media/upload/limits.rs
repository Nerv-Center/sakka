//! Upload limit settings, refusal messages, and the free-space floor check.

use anyhow::Result;
use sakka_db::{
    Pool,
    media::upload_limits::{LimitKind, LimitRefusal, UploadLimits},
};
use sakka_media::MediaBackend;

use crate::api::{ApiError, auth::AuthUser};

pub const DEFAULT_FREE_SPACE_FLOOR_BYTES: u64 = 2_147_483_648;

async fn read_u64(pool: &Pool, key: &str, default: u64) -> Result<u64> {
    let Some(value) = sakka_db::settings::get(pool, key).await? else {
        return Ok(default);
    };
    match value.parse::<u64>() {
        Ok(value) => Ok(value),
        Err(_) => {
            tracing::warn!(key, value, "invalid upload limit setting");
            Ok(default)
        }
    }
}

pub(crate) async fn load_limits(pool: &Pool) -> Result<UploadLimits> {
    Ok(UploadLimits {
        site_cap_bytes: read_u64(pool, sakka_db::settings::MEDIA_UPLOAD_SITE_CAP_BYTES, 0).await?,
        default_allowance_bytes: read_u64(
            pool,
            sakka_db::settings::MEDIA_UPLOAD_DEFAULT_ALLOWANCE_BYTES,
            0,
        )
        .await?,
    })
}

pub(crate) async fn load_floor(pool: &Pool) -> Result<u64> {
    read_u64(
        pool,
        sakka_db::settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES,
        DEFAULT_FREE_SPACE_FLOOR_BYTES,
    )
    .await
}

pub(crate) fn sees_site_totals(user: &AuthUser) -> bool {
    user.id == 0 || user.role == sakka_db::users::Role::Admin.as_str()
}

fn size_unit(bytes: u64) -> Option<(u64, &'static str)> {
    if bytes < 1024 {
        None
    } else if bytes < 1024 * 1024 {
        Some((1024, "KB"))
    } else if bytes < 1024 * 1024 * 1024 {
        Some((1024 * 1024, "MB"))
    } else {
        Some((1024 * 1024 * 1024, "GB"))
    }
}

pub(crate) fn format_size(bytes: u64) -> String {
    let Some((unit_bytes, unit)) = size_unit(bytes) else {
        return format!("{bytes} B");
    };
    let value = bytes as f64 / unit_bytes as f64;
    let rounded = (value * 10.0).round() / 10.0;
    format!("{rounded:.1} {unit}")
}

pub(crate) fn format_size_down(bytes: u64) -> String {
    let Some((unit_bytes, unit)) = size_unit(bytes) else {
        return format!("{bytes} B");
    };
    let tenths = u128::from(bytes) * 10 / u128::from(unit_bytes);
    format!("{}.{} {unit}", tenths / 10, tenths % 10)
}

pub(crate) fn display_name(filename: &str) -> &str {
    filename.rsplit('/').next().unwrap_or(filename)
}

pub(crate) fn limit_error(file: &str, refusal: &LimitRefusal, site_totals: bool) -> ApiError {
    if matches!(refusal.kind, LimitKind::Site) && !site_totals {
        return ApiError::insufficient_storage(format!(
            "Could not upload {file}: the site's upload limit is reached."
        ));
    }
    let owner = match refusal.kind {
        LimitKind::Site => "the site's",
        LimitKind::Account => "your",
    };
    ApiError::insufficient_storage(format!(
        "Could not upload {file}: {owner} upload limit is reached, {} of {} used. This file is {}.",
        format_size_down(refusal.used_bytes),
        format_size(refusal.limit_bytes),
        format_size(refusal.file_bytes),
    ))
}

pub(crate) fn upload_limits_error(error: anyhow::Error) -> ApiError {
    tracing::error!(%error, "could not read upload limits");
    ApiError::internal("could not read upload limits")
}

pub(crate) async fn check_floor(
    backend: &dyn MediaBackend,
    file: &str,
    file_bytes: u64,
    floor: u64,
    operation: &str,
) -> Result<(), ApiError> {
    if floor == 0 {
        return Ok(());
    }
    let Some(free) = backend.free_space().await else {
        return Ok(());
    };
    if free.saturating_sub(file_bytes) >= floor {
        return Ok(());
    }

    tracing::warn!(
        free,
        floor,
        file_bytes,
        "{operation} refused by the free-space floor"
    );
    Err(disk_too_full(file))
}

pub(crate) fn disk_too_full(file: &str) -> ApiError {
    ApiError::insufficient_storage(format!(
        "Could not upload {file}: the server's disk is too full."
    ))
}
