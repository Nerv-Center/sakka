//! Reads and edits one media file's alt text, caption and focal point; reading needs the right
//! to see the file in the media list, editing needs the right to change its visibility.

use std::collections::HashMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use sakka_db::media::metadata::{FocalPoint, MediaMetadata, MetadataPatch};

use super::{ApiError, can_edit_media, listing};

/// Longest alt text, in characters after trimming.
const ALT_TEXT_MAX_CHARS: usize = 1_000;
/// Longest caption, in characters after trimming.
const CAPTION_MAX_CHARS: usize = 2_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FocalJson {
    pub x: u16,
    pub y: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FocalInput {
    pub x: serde_json::Number,
    pub y: serde_json::Number,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct MediaMetadataResponse {
    pub alt_text: Option<String>,
    pub caption: Option<String>,
    pub focal: Option<FocalJson>,
    pub can_edit: bool,
}

/// A field left out stays as it is; `null` clears it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaMetadataPatch {
    #[serde(default, deserialize_with = "present")]
    pub alt_text: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub caption: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub focal: Option<Option<FocalInput>>,
}

/// Deserializes a field that is present in the JSON body, `null` included,
/// as `Some`; `#[serde(default)]` makes an absent field `None`.
fn present<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

fn to_patch(body: MediaMetadataPatch) -> Result<MetadataPatch, ApiError> {
    let alt_text = match body.alt_text {
        Some(Some(value)) => {
            if value.trim().chars().count() > ALT_TEXT_MAX_CHARS {
                return Err(ApiError::bad_request(format!(
                    "alt text is longer than {ALT_TEXT_MAX_CHARS} characters"
                )));
            }
            Some(Some(value))
        }
        Some(None) => Some(None),
        None => None,
    };
    let caption = match body.caption {
        Some(Some(value)) => {
            if value.trim().chars().count() > CAPTION_MAX_CHARS {
                return Err(ApiError::bad_request(format!(
                    "caption is longer than {CAPTION_MAX_CHARS} characters"
                )));
            }
            Some(Some(value))
        }
        Some(None) => Some(None),
        None => None,
    };
    let focal = match body.focal {
        Some(Some(value)) => {
            let x = value.x.as_u64().filter(|value| *value <= 10_000);
            let y = value.y.as_u64().filter(|value| *value <= 10_000);
            let (Some(x), Some(y)) = (x, y) else {
                return Err(ApiError::bad_request(
                    "focal point coordinates must be 0 to 10000",
                ));
            };
            Some(Some(FocalPoint::new(x as u16, y as u16).ok_or_else(
                || ApiError::bad_request("focal point coordinates must be 0 to 10000"),
            )?))
        }
        Some(None) => Some(None),
        None => None,
    };
    Ok(MetadataPatch {
        alt_text,
        caption,
        focal,
    })
}

fn response(metadata: Option<MediaMetadata>, can_edit: bool) -> MediaMetadataResponse {
    let (alt_text, caption, focal) = metadata
        .map(|metadata| {
            (
                metadata.alt_text,
                metadata.caption,
                metadata.focal.map(|focal| FocalJson {
                    x: focal.x,
                    y: focal.y,
                }),
            )
        })
        .unwrap_or((None, None, None));
    MediaMetadataResponse {
        alt_text,
        caption,
        focal,
        can_edit,
    }
}

async fn visible_row(
    state: &AppState,
    user: &AuthUser,
    path: &str,
) -> Result<sakka_db::media::MediaRow, ApiError> {
    let row = sakka_db::media::find(&state.pool, path)
        .await
        .map_err(|error| ApiError::internal(format!("DB error: {error}")))?
        .ok_or_else(|| ApiError::not_found("Media file not found"))?;
    let visible = listing::admin_media_visibility(state, user, &row, &mut HashMap::new()).await?;
    if visible.is_none() {
        return Err(ApiError::not_found("Media file not found"));
    }
    Ok(row)
}

/// `GET /api/media-metadata/{*path}`
///
/// Returns alt text, caption, focal point and whether the caller can edit.
/// Unauthenticated callers get 401; missing or hidden files get 404.
pub async fn get_metadata(
    State(state): State<Arc<AppState>>,
    axum::Extension(auth_user): axum::Extension<AuthUser>,
    Path(path): Path<String>,
) -> Result<Json<MediaMetadataResponse>, ApiError> {
    if auth_user.id == 0 {
        return Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "authentication required".to_string(),
        ));
    }
    let row = visible_row(&state, &auth_user, &path).await?;
    let metadata = sakka_db::media::metadata::get(&state.pool, &path).await?;
    let can_edit = can_edit_media(&state.pool, &auth_user, &row).await;
    Ok(Json(response(metadata, can_edit)))
}

/// `PUT /api/media-metadata/{*path}`
///
/// Updates the supplied alt text, caption and focal point fields. Unauthenticated callers get 401;
/// hidden files get 404; readers get 403; invalid values get 400.
pub async fn set_metadata(
    State(state): State<Arc<AppState>>,
    axum::Extension(auth_user): axum::Extension<AuthUser>,
    headers: HeaderMap,
    Path(path): Path<String>,
    Json(body): Json<MediaMetadataPatch>,
) -> Result<Json<MediaMetadataResponse>, ApiError> {
    let lease = super::operations::lease(&state).await?;
    crate::api::mutation::run_owned(set_metadata_owned(
        state, auth_user, headers, path, body, lease,
    ))
    .await
}

/// [`set_metadata`], under `_lease` from its first check to the claim's
/// resolution. It runs in a task the request does not own, so a dropped
/// request cannot leave the filename claim unresolved.
async fn set_metadata_owned(
    state: Arc<AppState>,
    auth_user: AuthUser,
    headers: HeaderMap,
    path: String,
    body: MediaMetadataPatch,
    _lease: crate::mutation_store::ReadGate,
) -> Result<Json<MediaMetadataResponse>, ApiError> {
    if auth_user.id == 0 {
        return Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "authentication required".to_string(),
        ));
    }
    let row = visible_row(&state, &auth_user, &path).await?;
    if !can_edit_media(&state.pool, &auth_user, &row).await {
        return Err(ApiError::forbidden(
            "insufficient permission to edit this file's details",
        ));
    }
    let patch = to_patch(body)?;
    let presenting_hash = crate::api::presented_credential_hash(&headers, state.is_https)
        .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?;
    let mut claim = super::operations::claim_current(
        &state,
        &auth_user,
        &headers,
        std::slice::from_ref(&path),
        false,
        sakka_db::media::uploads::MutationPurpose::Metadata,
    )
    .await?;
    claim.storage_confirmed();
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("media-metadata-final", &auth_user.username)
        .await;
    let (mut tx, _) = claim.begin_naming(Some(auth_user.id)).await?;
    let rejection = super::operations::refusal(
        sakka_db::media::uploads::authorize_mutation(
            &mut tx,
            sakka_db::grant_authority::GrantActor::Personal {
                user_id: auth_user.id,
                presenting_hash: &presenting_hash,
            },
            sakka_db::media::uploads::MutationPurpose::Metadata,
            std::slice::from_ref(&path),
        )
        .await?,
    );
    if let Some(error) = rejection {
        drop(tx);
        claim.finish_unchanged().await?;
        return Err(error);
    }
    claim.verify(&mut tx).await?;
    let stored =
        sakka_db::media::metadata::apply_in(&mut tx, &path, &patch, Some(auth_user.id)).await?;
    claim.keep_encodes(&mut tx).await?;
    claim.release(&mut tx, true).await?;
    tx.commit().await?;
    claim.committed();
    if patch.alt_text.is_some() || patch.focal.is_some() {
        state.build_queue.build_background();
    }
    Ok(Json(response(Some(stored), true)))
}

#[cfg(test)]
mod tests;
