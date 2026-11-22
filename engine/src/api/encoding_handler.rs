//! Instance-admin encoding workflows. Codec rules live in baitai-types;
//! Sakka owns preset identity, defaults, authorization and storage capabilities.
use crate::{
    api::{ApiError, auth::AuthUser, responses::OkResponse},
    serve::AppState,
};
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::HeaderMap,
};
use baitai_types::{
    JobKind,
    encoding::{
        ENCODING_METADATA_KEY, EncodingLimits, EncodingMetadata, EncodingPresetRef, EncodingRecipe,
        EncodingTemplate,
    },
};
use sakka_db::encoding_presets as store;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};

#[derive(Debug, Serialize, JsonSchema)]
pub struct EncodingPreset {
    pub id: i64,
    pub name: String,
    pub revision: i64,
    pub recipe: EncodingRecipe,
    pub created_at: i64,
    pub updated_at: i64,
}

fn view(row: store::Row) -> Result<EncodingPreset, ApiError> {
    let recipe: EncodingRecipe = serde_json::from_str(&row.recipe_json)?;
    recipe.validate().map_err(ApiError::internal)?;
    Ok(EncodingPreset {
        id: row.id,
        name: row.name,
        revision: row.revision,
        recipe,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct EncodingCatalog {
    pub presets: Vec<EncodingPreset>,
    pub templates: Vec<EncodingTemplate>,
    pub defaults: BTreeMap<String, i64>,
    pub limits: EncodingLimits,
    pub input_extensions: BTreeMap<String, Vec<String>>,
}

fn input_extensions() -> BTreeMap<String, Vec<String>> {
    // Derive the advertised extensions from the existing media classifier.
    let candidates = [
        "jpg", "jpeg", "png", "mp4", "webm", "mkv", "mov", "avi", "flv", "wmv", "m4v", "ogv",
        "3gp", "blend",
    ];
    [
        JobKind::Avif,
        JobKind::Jxl,
        JobKind::Video,
        JobKind::Blender,
    ]
    .into_iter()
    .map(|kind| {
        (
            kind.as_str().to_string(),
            candidates
                .iter()
                .filter(|ext| accepts(kind, &format!("file.{ext}")))
                .map(|s| s.to_string())
                .collect(),
        )
    })
    .collect()
}

fn accepts(kind: JobKind, filename: &str) -> bool {
    match kind {
        JobKind::Avif | JobKind::Jxl => sakka_media::convert::is_image_convertible(filename),
        JobKind::Video => sakka_media::convert::is_video_convertible(filename),
        JobKind::Blender => filename.to_ascii_lowercase().ends_with(".blend"),
    }
}

async fn catalog(pool: &sakka_db::Pool) -> Result<EncodingCatalog, ApiError> {
    Ok(EncodingCatalog {
        presets: store::list(pool)
            .await?
            .into_iter()
            .map(view)
            .collect::<Result<_, _>>()?,
        templates: EncodingRecipe::builtin_templates(),
        defaults: store::list_defaults(pool).await?.into_iter().collect(),
        limits: EncodingLimits::default(),
        input_extensions: input_extensions(),
    })
}

pub async fn get_catalog(
    State(state): State<Arc<AppState>>,
) -> Result<Json<EncodingCatalog>, ApiError> {
    Ok(Json(catalog(&state.pool).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavePresetRequest {
    pub name: String,
    pub recipe: EncodingRecipe,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdatePresetRequest {
    pub name: String,
    pub recipe: EncodingRecipe,
    pub revision: i64,
}

fn validate_name(name: &str) -> Result<&str, ApiError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
        return Err(ApiError::bad_request(
            "Preset name must contain 1–100 characters without control characters",
        ));
    }
    Ok(name)
}

fn store_error(error: impl Into<anyhow::Error>) -> ApiError {
    let error = error.into();
    if sakka_db::is_unique_violation(&error) {
        ApiError::conflict("A preset with this name already exists")
    } else {
        ApiError::from(error)
    }
}

pub async fn create_preset(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(req): Json<SavePresetRequest>,
) -> Result<Json<EncodingPreset>, ApiError> {
    let name = validate_name(&req.name)?;
    req.recipe.validate().map_err(ApiError::bad_request)?;
    if store::list(&state.pool).await?.len() >= 200 {
        return Err(ApiError::bad_request(
            "The site already has 200 encoding presets",
        ));
    }
    let mut writer =
        super::settings_scoped::begin_current_admin_write(&state, &auth_user, &headers, false)
            .await?;
    let row = writer
        .create_encoding_preset(name, &serde_json::to_string(&req.recipe)?)
        .await
        .map_err(store_error)?;
    writer.commit().await?;
    Ok(Json(view(row)?))
}

pub async fn update_preset(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<UpdatePresetRequest>,
) -> Result<Json<EncodingPreset>, ApiError> {
    let name = validate_name(&req.name)?;
    req.recipe.validate().map_err(ApiError::bad_request)?;
    let existing = store::get(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such encoding preset"))?;
    if view(existing)?.recipe.kind != req.recipe.kind {
        return Err(ApiError::bad_request(
            "Save a new preset to change its output format",
        ));
    }
    let mut writer =
        super::settings_scoped::begin_current_admin_write(&state, &auth_user, &headers, false)
            .await?;
    let row = writer
        .update_encoding_preset(id, req.revision, name, &serde_json::to_string(&req.recipe)?)
        .await
        .map_err(store_error)?
        .ok_or_else(|| ApiError::conflict("This preset changed. Reload it before saving"))?;
    writer.commit().await?;
    Ok(Json(view(row)?))
}

pub async fn delete_preset(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<OkResponse>, ApiError> {
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("encoding-delete", &auth_user.username).await;
    let mut writer =
        super::settings_scoped::begin_current_admin_write(&state, &auth_user, &headers, false)
            .await?;
    if writer
        .list_encoding_defaults()
        .await?
        .iter()
        .any(|(_, used)| *used == id)
    {
        return Err(ApiError::conflict(
            "Choose another automatic default before deleting this preset",
        ));
    }
    // A racing default selection is still protected by the FK restriction.
    match writer.delete_encoding_preset(id).await {
        Ok(true) => {
            writer.commit().await?;
            Ok(Json(OkResponse { ok: true }))
        }
        Ok(false) => Err(ApiError::not_found("No such encoding preset")),
        Err(error)
            if error
                .as_database_error()
                .is_some_and(|e| e.is_foreign_key_violation()) =>
        {
            Err(ApiError::conflict("This preset is an automatic default"))
        }
        Err(error) => Err(error.into()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefaultRequest {
    pub kind: JobKind,
    pub preset_id: Option<i64>,
}

#[cfg(test)]
pub(crate) async fn assign_default(
    pool: &sakka_db::Pool,
    kind: JobKind,
    preset_id: Option<i64>,
) -> Result<(), ApiError> {
    if store::set_default_if_present(pool, kind.as_str(), preset_id).await? {
        Ok(())
    } else {
        Err(ApiError::conflict(
            "The selected preset was deleted. Reload the preset list",
        ))
    }
}

pub async fn set_default(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(req): Json<DefaultRequest>,
) -> Result<Json<EncodingCatalog>, ApiError> {
    if req.kind == JobKind::Blender {
        return Err(ApiError::bad_request("Blender renders run on request"));
    }
    if let Some(id) = req.preset_id {
        let row = store::get(&state.pool, id)
            .await?
            .ok_or_else(|| ApiError::not_found("No such encoding preset"))?;
        if view(row)?.recipe.kind != req.kind {
            return Err(ApiError::bad_request(
                "Preset format does not match this default",
            ));
        }
    }
    let mut writer =
        super::settings_scoped::begin_current_admin_write(&state, &auth_user, &headers, false)
            .await?;
    let applied = match writer
        .set_encoding_default_if_present(req.kind.as_str(), req.preset_id)
        .await
    {
        Ok(applied) => applied,
        Err(error)
            if error
                .as_database_error()
                .is_some_and(|database| database.is_foreign_key_violation()) =>
        {
            return Err(ApiError::conflict(
                "The selected preset was deleted. Reload the preset list",
            ));
        }
        Err(error) => return Err(error.into()),
    };
    if !applied {
        return Err(ApiError::conflict(
            "The selected preset was deleted. Reload the preset list",
        ));
    }
    writer.commit().await?;
    Ok(Json(catalog(&state.pool).await?))
}

/// Resolve a default at upload time; queued jobs store the full parameters.
pub(crate) async fn default_recipe(
    pool: &sakka_db::Pool,
    kind: JobKind,
) -> anyhow::Result<Option<EncodingRecipe>> {
    let Some((_, id)) = store::list_defaults(pool)
        .await?
        .into_iter()
        .find(|(k, _)| k == kind.as_str())
    else {
        return Ok(None);
    };
    let row = store::get(pool, id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("encoding default refers to missing preset"))?;
    let recipe: EncodingRecipe = serde_json::from_str(&row.recipe_json)?;
    recipe.validate().map_err(anyhow::Error::msg)?;
    anyhow::ensure!(recipe.kind == kind, "encoding default kind mismatch");
    Ok(Some(recipe))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetSelection {
    pub id: i64,
    pub revision: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubmitEncodingRequest {
    pub filenames: Vec<String>,
    pub recipe: EncodingRecipe,
    pub preset: Option<PresetSelection>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct EncodingBatchResult {
    pub filename: String,
    pub job_id: Option<i64>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct EncodingBatchResponse {
    pub results: Vec<EncodingBatchResult>,
}

pub async fn submit(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(req): Json<SubmitEncodingRequest>,
) -> Result<Json<EncodingBatchResponse>, ApiError> {
    req.recipe.validate().map_err(ApiError::bad_request)?;
    if req.filenames.is_empty() || req.filenames.len() > EncodingLimits::default().batch_max_files {
        return Err(ApiError::bad_request("Choose between 1 and 25 media files"));
    }
    let preset = if let Some(selection) = req.preset {
        let row = store::get(&state.pool, selection.id)
            .await?
            .ok_or_else(|| {
                ApiError::conflict("The selected preset was deleted. Reload the preset list")
            })?;
        if row.revision != selection.revision {
            return Err(ApiError::conflict(
                "The selected preset changed. Reload it before encoding",
            ));
        }
        let saved = view(row)?;
        if saved.recipe.kind != req.recipe.kind {
            return Err(ApiError::bad_request(
                "Preset format and recipe do not match",
            ));
        }
        Some(EncodingPresetRef {
            id: saved.id,
            revision: saved.revision,
            name: saved.name,
        })
    } else {
        None
    };
    let mut unique = HashSet::new();
    for name in &req.filenames {
        if super::baitai_handler::is_unsafe_media_filename(name) || !unique.insert(name) {
            return Err(ApiError::bad_request(
                "Choose distinct, valid media filenames",
            ));
        }
        if !accepts(req.recipe.kind, name) {
            return Err(ApiError::bad_request(format!(
                "{} cannot encode {name}",
                req.recipe.kind.as_str()
            )));
        }
    }
    let rows = sakka_db::media::find_many(&state.pool, &req.filenames).await?;
    for name in &req.filenames {
        let row = rows
            .get(name)
            .ok_or_else(|| ApiError::not_found(format!("No such media file: {name}")))?;
        super::access::require_media_source_read(&state, &user, row).await?;
        if state.backend(&row.backend).is_none() {
            return Err(ApiError::bad_request(format!(
                "Storage backend is unavailable for {name}"
            )));
        }
    }
    let (authority, presented) = super::baitai_submit::admin_authority(&state, &user, &headers)?;
    let mut results = Vec::with_capacity(req.filenames.len());
    for name in req.filenames {
        let row = &rows[&name];
        let metadata = EncodingMetadata {
            version: 1,
            variant_id: uuid::Uuid::new_v4().simple().to_string(),
            source_sha256: (!row.sha256.is_empty()).then(|| row.sha256.clone()),
            preset: preset.clone(),
        };
        let mut params = req.recipe.job_params();
        params[ENCODING_METADATA_KEY] = serde_json::to_value(metadata)?;
        let params_json = params.to_string();
        let outcome = match super::baitai_submit::submit(
            &state,
            row,
            super::baitai_submit::JobRequest {
                authority,
                presented: presented.as_deref(),
                kind: req.recipe.kind,
                quality: i64::from(req.recipe.quality),
                params_json: Some(&params_json),
                retry_of: None,
            },
        )
        .await
        {
            Ok(sakka_db::baitai_jobs::Admit::Admitted(id)) => Ok(id),
            Ok(refused) => {
                return Err(super::baitai_submit::admin_refusal(
                    refused,
                    &format!("No such media file: {name}"),
                ));
            }
            Err(error) => Err(error),
        };
        let (job_id, error) = match outcome {
            Ok(id) => {
                super::baitai_admin_handler::emit(&state, id, "pending", 0);
                (Some(id), None)
            }
            Err(e) => {
                tracing::error!("encoding enqueue failed for {name}: {e:#}");
                (
                    None,
                    Some(
                        "Could not queue this file. Check the encoder connection and try again"
                            .into(),
                    ),
                )
            }
        };
        results.push(EncodingBatchResult {
            filename: name,
            job_id,
            error,
        });
    }
    Ok(Json(EncodingBatchResponse { results }))
}

#[cfg(test)]
mod inflight_config_tests;
