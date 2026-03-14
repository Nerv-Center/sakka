use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Extension;
use axum::Json;
use serde::Serialize;

use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::{require_admin, ApiError};

#[derive(Serialize)]
pub struct HoneypotListResponse {
    pub entries: Vec<sakka_db::honeypot::HoneypotEntry>,
    pub total: usize,
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<HoneypotListResponse>, ApiError> {
    require_admin(&auth_user)?;

    let entries = sakka_db::honeypot::list_blocked(&state.pool).await?;
    let total = entries.len();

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
