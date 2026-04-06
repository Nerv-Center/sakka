use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use super::{require_admin, ApiError};

// ── Handlers ─────────────────────────────────────────────────────────

/// GET /api/admin/remixes/{id} — get a single remix.
pub async fn get_one(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<sakka_db::media_remixes::Remix>, ApiError> {
    require_admin(&auth_user)?;
    let remix = sakka_db::media_remixes::get(&state.pool, id)
        .await
        .map_err(|e| anyhow::anyhow!(e))?
        .ok_or_else(|| ApiError::not_found(format!("Remix {id} not found")))?;
    Ok(Json(remix))
}

/// GET /api/admin/remixes/by-file/{filename} — list remixes for an image.
pub async fn list_for_file(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(filename): Path<String>,
) -> Result<Json<Vec<sakka_db::media_remixes::Remix>>, ApiError> {
    require_admin(&auth_user)?;
    let remixes = sakka_db::media_remixes::list_for_file(&state.pool, &filename)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    Ok(Json(remixes))
}

#[derive(Deserialize)]
pub struct CreateRemixRequest {
    pub filename: String,
    pub label: String,
    pub transforms: serde_json::Value,
}

/// POST /api/admin/remixes — create a remix.
pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<CreateRemixRequest>,
) -> Result<Json<sakka_db::media_remixes::Remix>, ApiError> {
    require_admin(&auth_user)?;

    if body.filename.is_empty() {
        return Err(ApiError::bad_request("filename is required"));
    }
    if !body.transforms.is_object() {
        return Err(ApiError::bad_request("transforms must be a JSON object"));
    }
    validate_transforms(&body.transforms)?;

    let transforms_str = serde_json::to_string(&body.transforms).unwrap();
    let id = sakka_db::media_remixes::create(
        &state.pool,
        &body.filename,
        &body.label,
        &transforms_str,
    )
    .await
    .map_err(|e| anyhow::anyhow!(e))?;

    let remix = sakka_db::media_remixes::get(&state.pool, id)
        .await
        .map_err(|e| anyhow::anyhow!(e))?
        .ok_or_else(|| ApiError::internal("Failed to read created remix"))?;

    Ok(Json(remix))
}

#[derive(Deserialize)]
pub struct UpdateRemixRequest {
    pub label: String,
    pub transforms: serde_json::Value,
}

/// PUT /api/admin/remixes/{id} — update a remix.
pub async fn update(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(body): Json<UpdateRemixRequest>,
) -> Result<Json<sakka_db::media_remixes::Remix>, ApiError> {
    require_admin(&auth_user)?;

    if !body.transforms.is_object() {
        return Err(ApiError::bad_request("transforms must be a JSON object"));
    }
    validate_transforms(&body.transforms)?;

    let transforms_str = serde_json::to_string(&body.transforms).unwrap();
    let updated = sakka_db::media_remixes::update(
        &state.pool,
        id,
        &body.label,
        &transforms_str,
    )
    .await
    .map_err(|e| anyhow::anyhow!(e))?;

    if !updated {
        return Err(ApiError::not_found(format!("Remix {id} not found")));
    }

    let remix = sakka_db::media_remixes::get(&state.pool, id)
        .await
        .map_err(|e| anyhow::anyhow!(e))?
        .ok_or_else(|| ApiError::not_found(format!("Remix {id} not found")))?;

    Ok(Json(remix))
}

/// DELETE /api/admin/remixes/{id} — delete a remix.
pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;

    let deleted = sakka_db::media_remixes::delete(&state.pool, id)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;

    if !deleted {
        return Err(ApiError::not_found(format!("Remix {id} not found")));
    }

    Ok(Json(serde_json::json!({ "deleted": id })))
}

/// GET /api/admin/remixes/{id}/usage — which spaces use this remix.
#[derive(Serialize)]
pub struct RemixUsage {
    pub spaces: Vec<String>,
}

pub async fn usage(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<RemixUsage>, ApiError> {
    require_admin(&auth_user)?;

    let spaces = sakka_db::media_remixes::spaces_using_remix(&state.pool, id)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;

    Ok(Json(RemixUsage { spaces }))
}

// ── Validation ───────────────────────────────────────────────────────

/// Validate the transforms JSON. v1 only allows `focal`.
fn validate_transforms(transforms: &serde_json::Value) -> Result<(), ApiError> {
    if let Some(focal) = transforms.get("focal") {
        let s = focal.as_str()
            .ok_or_else(|| ApiError::bad_request("focal must be a string like '50% 50%'"))?;
        // Validate format: "N% N%" where N is 0-100
        let parts: Vec<&str> = s.split_whitespace().collect();
        if parts.len() != 2
            || !parts.iter().all(|p| {
                p.ends_with('%')
                    && p[..p.len() - 1].parse::<f32>().map_or(false, |n| (0.0..=100.0).contains(&n))
            })
        {
            return Err(ApiError::bad_request(
                "focal must be 'X% Y%' where X and Y are 0-100",
            ));
        }
    }
    Ok(())
}
