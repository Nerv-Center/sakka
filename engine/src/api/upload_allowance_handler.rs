//! Admin endpoint for per-account upload allowance overrides.

use std::sync::Arc;

use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};

use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::serve::AppState;
use sakka_db::media::upload_limits::Allowance;

#[derive(Serialize, schemars::JsonSchema, Debug, PartialEq, Eq)]
pub struct UploadAllowance {
    pub kind: UploadAllowanceKind,
    pub bytes: Option<u64>,
}

#[derive(Serialize, schemars::JsonSchema, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum UploadAllowanceKind {
    Default,
    None,
    Bytes,
}

impl From<Allowance> for UploadAllowance {
    fn from(allowance: Allowance) -> Self {
        match allowance {
            Allowance::Default => Self {
                kind: UploadAllowanceKind::Default,
                bytes: None,
            },
            Allowance::Unlimited => Self {
                kind: UploadAllowanceKind::None,
                bytes: None,
            },
            Allowance::Bytes(bytes) => Self {
                kind: UploadAllowanceKind::Bytes,
                bytes: Some(bytes),
            },
        }
    }
}

#[derive(Deserialize)]
pub struct UpdateAllowance {
    allowance: AllowanceValue,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum AllowanceValue {
    Keyword(AllowanceKeyword),
    Bytes(u64),
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum AllowanceKeyword {
    Default,
    None,
}

/// `PUT /api/admin/users/{id}/upload-allowance`
pub async fn update(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(payload): Json<UpdateAllowance>,
) -> Result<Json<UploadAllowance>, ApiError> {
    let _mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;

    crate::api::operator_access::protect_account(&state.pool, &auth_user, id).await?;

    let allowance = match payload.allowance {
        AllowanceValue::Keyword(AllowanceKeyword::Default) => Allowance::Default,
        AllowanceValue::Keyword(AllowanceKeyword::None) => Allowance::Unlimited,
        AllowanceValue::Bytes(bytes) if bytes > i64::MAX as u64 => {
            return Err(ApiError::bad_request("Allowance is too large."));
        }
        AllowanceValue::Bytes(bytes) => Allowance::Bytes(bytes),
    };

    let presenting_hash = if auth_user.id == 0 {
        None
    } else {
        Some(
            super::presented_credential_hash(&headers, state.is_https)
                .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?,
        )
    };
    let actor = match presenting_hash.as_deref() {
        Some(hash) => sakka_db::grant_authority::GrantActor::Personal {
            user_id: auth_user.id,
            presenting_hash: hash,
        },
        None => sakka_db::grant_authority::GrantActor::GlobalToken,
    };

    match sakka_db::media::upload_limits::set_allowance_authorized(
        &state.pool,
        id,
        allowance,
        actor,
    )
    .await?
    {
        sakka_db::media::upload_limits::AllowanceUpdate::Applied { .. } => {
            Ok(Json(UploadAllowance::from(allowance)))
        }
        sakka_db::media::upload_limits::AllowanceUpdate::TooSmall => {
            Err(ApiError::bad_request("Enter at least 1 MB."))
        }
        sakka_db::media::upload_limits::AllowanceUpdate::NotFound => {
            Err(ApiError::not_found(format!("User {id} not found")))
        }
        sakka_db::media::upload_limits::AllowanceUpdate::CredentialRevoked => Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Credential revoked".into(),
        )),
        sakka_db::media::upload_limits::AllowanceUpdate::AuthorityRevoked => {
            Err(ApiError::forbidden("Administrator permission required"))
        }
    }
}

#[cfg(test)]
mod tests;
