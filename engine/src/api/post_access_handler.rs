//! Admin API for per-post access control — grant/revoke user access and
//! create/revoke share links.

use std::sync::Arc;

use axum::{
    extract::{Path, State},
    Extension, Json,
};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::{require_admin, require_editor_or_admin, ApiError};

// ── Request/Response types ──

#[derive(Deserialize)]
pub struct GrantRequest {
    pub user_id: i64,
}

#[derive(Serialize)]
pub struct GrantResponse {
    pub bit_index: u32,
    pub user_id: i64,
}

#[derive(Serialize)]
pub struct AccessListEntry {
    pub user_id: i64,
    pub username: String,
}

#[derive(Serialize)]
pub struct AccessListResponse {
    pub bit_index: Option<u32>,
    pub users: Vec<AccessListEntry>,
}

#[derive(Deserialize)]
pub struct ShareRequest {
    /// Hours until the link expires (default: 72)
    pub ttl_hours: Option<u64>,
}

#[derive(Serialize)]
pub struct ShareResponse {
    pub token: String,
    pub url: String,
    pub expires_at: u64,
}

#[derive(Serialize)]
pub struct RevokeShareResponse {
    pub revoked: bool,
}

// ── Handlers ──

/// Grant a user access to a private post.
pub async fn grant_access(
    State(state): State<Arc<AppState>>,
    Extension(auth): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
    Json(body): Json<GrantRequest>,
) -> Result<Json<GrantResponse>, ApiError> {
    require_admin(&auth)?;

    let bit_index =
        sakka_db::post_access::ensure_bit_index(&state.pool, &space, &category, &slug).await?;
    sakka_db::post_access::grant(&state.pool, body.user_id, bit_index).await?;

    Ok(Json(GrantResponse { bit_index, user_id: body.user_id }))
}

/// Revoke a user's access to a private post.
pub async fn revoke_access(
    State(state): State<Arc<AppState>>,
    Extension(auth): Extension<AuthUser>,
    Path((space, category, slug, user_id)): Path<(String, String, String, i64)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth)?;

    let bit_index = sakka_db::post_access::get_bit_index(&state.pool, &space, &category, &slug)
        .await?
        .ok_or_else(|| ApiError::not_found("Post has no access control configured"))?;

    sakka_db::post_access::revoke(&state.pool, user_id, bit_index).await?;

    Ok(Json(serde_json::json!({ "revoked": true })))
}

/// List users who have access to a private post.
pub async fn list_access(
    State(state): State<Arc<AppState>>,
    Extension(auth): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
) -> Result<Json<AccessListResponse>, ApiError> {
    require_admin(&auth)?;

    let bit_index =
        sakka_db::post_access::get_bit_index(&state.pool, &space, &category, &slug).await?;

    let users = if let Some(idx) = bit_index {
        let rows: Vec<(i64, String, Option<Vec<u8>>)> = sqlx::query_as(
            "SELECT id, username, post_access FROM users WHERE post_access IS NOT NULL",
        )
        .fetch_all(&state.pool)
        .await?;

        rows.into_iter()
            .filter(|(_, _, mask)| {
                mask.as_ref()
                    .map_or(false, |m| sakka_auth::bitfield::has_bit(m, idx))
            })
            .map(|(id, username, _)| AccessListEntry { user_id: id, username })
            .collect()
    } else {
        Vec::new()
    };

    Ok(Json(AccessListResponse { bit_index, users }))
}

/// Create a share link for a private post.
pub async fn create_share_link(
    State(state): State<Arc<AppState>>,
    Extension(auth): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
    Json(body): Json<ShareRequest>,
) -> Result<Json<ShareResponse>, ApiError> {
    require_editor_or_admin(&auth)?;

    let nonce =
        sakka_db::post_access::ensure_share_nonce(&state.pool, &space, &category, &slug).await?;
    let ttl = body.ttl_hours.unwrap_or(72);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let expires_at = now + ttl * 3600;

    let secret = state
        .api_token_hash
        .as_deref()
        .unwrap_or("sakka-default-share-secret")
        .as_bytes();

    let post_path = format!("{}/{}/{}", space, category, slug);
    let token =
        sakka_auth::share_token::create_share_token(secret, &post_path, &nonce, expires_at);

    let url = format!(
        "/api/spaces/{}/{}/posts/{}?token={}",
        space, category, slug, token,
    );

    Ok(Json(ShareResponse { token, url, expires_at }))
}

/// Revoke all outstanding share links for a post by rotating its nonce.
pub async fn revoke_share_links(
    State(state): State<Arc<AppState>>,
    Extension(auth): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
) -> Result<Json<RevokeShareResponse>, ApiError> {
    require_admin(&auth)?;

    sakka_db::post_access::rotate_share_nonce(&state.pool, &space, &category, &slug).await?;

    Ok(Json(RevokeShareResponse { revoked: true }))
}
