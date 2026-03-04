use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::ApiError;

fn sha256_hex(input: &str) -> String {
    Sha256::digest(input.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Serialize)]
pub struct ApiTokenEntry {
    pub id:           i64,
    pub name:         String,
    pub token_hash:   String,
    pub created_at:   i64,
    pub last_used_at: Option<i64>,
    pub expires_at:   Option<i64>,
}

impl From<crate::db::api_tokens::ApiTokenRow> for ApiTokenEntry {
    fn from(r: crate::db::api_tokens::ApiTokenRow) -> Self {
        ApiTokenEntry {
            id:           r.id,
            name:         r.name,
            token_hash:   r.token_hash,
            created_at:   r.created_at,
            last_used_at: r.last_used_at,
            expires_at:   r.expires_at,
        }
    }
}

#[derive(Serialize)]
pub struct CreateTokenResponse {
    pub token:      String,   // raw token — shown once
    pub id:         i64,
    pub name:       String,
    pub created_at: i64,
    pub expires_at: Option<i64>,
}

#[derive(Deserialize)]
pub struct CreateTokenRequest {
    pub name:              String,
    pub expires_in_days:   Option<u32>,
}

/// `GET /api/auth/tokens`
///
/// Lists the current user's personal API tokens (metadata only — no raw tokens).
pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<Vec<ApiTokenEntry>>, ApiError> {
    let rows = crate::db::api_tokens::list_for_user(&state.pool, auth_user.id).await?;
    Ok(Json(rows.into_iter().map(ApiTokenEntry::from).collect()))
}

/// `POST /api/auth/tokens`
///
/// Creates a new personal API token. Returns the raw token (shown once — store it).
pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<CreateTokenRequest>,
) -> Result<Json<CreateTokenResponse>, ApiError> {
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::bad_request("token name must not be empty"));
    }
    if name.len() > 64 {
        return Err(ApiError::bad_request("token name must be at most 64 characters"));
    }

    let raw_token = uuid::Uuid::new_v4().to_string();
    let token_hash = sha256_hex(&raw_token);

    let now = chrono::Utc::now().timestamp();
    let expires_at = payload.expires_in_days
        .map(|days| now + (days as i64) * 86400);

    let id = crate::db::api_tokens::create(
        &state.pool,
        auth_user.id,
        &name,
        &token_hash,
        expires_at,
    ).await?;

    Ok(Json(CreateTokenResponse {
        token: raw_token,
        id,
        name,
        created_at: now,
        expires_at,
    }))
}

/// `DELETE /api/auth/tokens/:id`
///
/// Deletes one of the current user's API tokens. The user can only delete
/// their own tokens (enforced by listing and checking ownership).
pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // Verify ownership before deletion.
    let owned = crate::db::api_tokens::list_for_user(&state.pool, auth_user.id)
        .await?
        .into_iter()
        .any(|t| t.id == id);

    if !owned {
        return Err(ApiError::not_found("token not found"));
    }

    crate::db::api_tokens::delete(&state.pool, id).await?;
    Ok(Json(serde_json::json!({ "deleted": id })))
}
