use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::{require_admin, ApiError};

/// Default page size for paginated list endpoints.
const DEFAULT_PAGE_SIZE: i64 = 100;

fn sha256_hex(input: &str) -> String {
    Sha256::digest(input.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Serialize)]
pub struct InvitationEntry {
    pub token_hash: String,
    pub email:      Option<String>,
    pub role:       String,
    pub invited_by: Option<i64>,
    pub created_at: i64,
    pub expires_at: i64,
    pub used_at:    Option<i64>,
}

impl From<sakka_db::invitations::InvitationRow> for InvitationEntry {
    fn from(r: sakka_db::invitations::InvitationRow) -> Self {
        InvitationEntry {
            token_hash: r.token_hash,
            email:      r.email,
            role:       r.role,
            invited_by: r.invited_by,
            created_at: r.created_at,
            expires_at: r.expires_at,
            used_at:    r.used_at,
        }
    }
}

/// `GET /api/admin/invitations[?limit=100&offset=0]`
///
/// Returns all invitations (pending and used), newest first. Requires admin.
pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Query(params): Query<PaginationParams>,
) -> Result<Json<Vec<InvitationEntry>>, ApiError> {
    require_admin(&auth_user)?;
    let limit = params.limit.unwrap_or(DEFAULT_PAGE_SIZE).min(500);
    let offset = params.offset.unwrap_or(0);
    let rows = sakka_db::invitations::list(&state.pool, limit, offset).await?;
    Ok(Json(rows.into_iter().map(InvitationEntry::from).collect()))
}

#[derive(Deserialize)]
pub struct PaginationParams {
    pub limit:  Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Deserialize)]
pub struct CreateInvitation {
    pub email:  Option<String>,
    pub role:   Option<String>,
}

#[derive(Serialize)]
pub struct CreateInvitationResponse {
    pub token:      String,
    pub token_hash: String,
    pub expires_at: i64,
}

/// `POST /api/admin/invitations`
///
/// Creates a new invitation. Returns the raw token (shown once — store it).
/// TTL is controlled by the `invite_ttl_hours` runtime setting (default 72 h).
pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<CreateInvitation>,
) -> Result<Json<CreateInvitationResponse>, ApiError> {
    require_admin(&auth_user)?;

    let role = payload.role.as_deref().unwrap_or("author");
    if !matches!(role, "admin" | "editor" | "author") {
        return Err(ApiError::bad_request(format!("Invalid role: '{role}'")));
    }

    let ttl_hours = sakka_db::settings::invite_ttl_hours(&state.pool)
        .await
        .unwrap_or(72);
    let ttl_secs = (ttl_hours as i64) * 3600;

    let raw_token = uuid::Uuid::new_v4().to_string();
    let token_hash = sha256_hex(&raw_token);

    let expires_at = chrono::Utc::now().timestamp() + ttl_secs;

    sakka_db::invitations::create(
        &state.pool,
        &token_hash,
        payload.email.as_deref(),
        role,
        Some(auth_user.id).filter(|&id| id != 0),
        ttl_secs,
    ).await?;

    Ok(Json(CreateInvitationResponse {
        token: raw_token,
        token_hash,
        expires_at,
    }))
}

/// `DELETE /api/admin/invitations/expired`
///
/// Purges all expired invitations from the database. Admin only.
pub async fn purge_expired(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;
    sakka_db::invitations::delete_expired(&state.pool).await?;
    Ok(Json(serde_json::json!({ "purged": true })))
}

/// `DELETE /api/admin/invitations/:token_hash`
///
/// Revokes (deletes) a single invitation by its token hash. Admin only.
pub async fn revoke(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(token_hash): Path<String>,
) -> Result<StatusCode, ApiError> {
    require_admin(&auth_user)?;
    let found = sakka_db::invitations::delete_one(&state.pool, &token_hash).await?;
    if found {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("invitation not found"))
    }
}
