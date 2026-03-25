use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::{require_admin, ApiError};

#[derive(Deserialize)]
pub struct PaginationQuery {
    pub limit:  Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Serialize)]
pub struct HoneypotListResponse {
    pub entries: Vec<sakka_db::honeypot::HoneypotEntry>,
    pub total: i64,
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Query(query): Query<PaginationQuery>,
) -> Result<Json<HoneypotListResponse>, ApiError> {
    require_admin(&auth_user)?;

    let limit = query.limit.unwrap_or(100).min(500);
    let offset = query.offset.unwrap_or(0);
    let entries = sakka_db::honeypot::list_blocked_paginated(&state.pool, limit, offset).await?;
    let total = sakka_db::honeypot::count(&state.pool).await?;

    Ok(Json(HoneypotListResponse { entries, total }))
}

pub async fn unblock(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(ip): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;

    let removed = sakka_db::honeypot::unblock(&state.pool, &ip).await?;

    if removed {
        let detail = format!("unblocked ip={ip}");
        let _ = sakka_db::audit::log(
            &state.pool, Some(auth_user.id).filter(|&id| id != 0),
            "crawler.honeypot_unblock",
            None, None, Some(&detail), None,
        ).await;
    }

    Ok(Json(serde_json::json!({ "removed": removed })))
}
