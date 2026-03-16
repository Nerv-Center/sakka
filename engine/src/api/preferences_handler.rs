use std::collections::HashMap;
use std::sync::Arc;

use axum::{extract::State, Extension, Json};
use serde::{Deserialize, Serialize};

use super::auth::AuthUser;
use super::{ApiError, AppState};
use sakka_db as db;

#[derive(Serialize)]
pub struct PreferencesResponse {
    pub preferences: HashMap<String, String>,
}

/// GET /api/user/preferences — get all preferences for the current user.
pub async fn get_preferences(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<PreferencesResponse>, ApiError> {
    let prefs = db::user_preferences::get_all(&state.pool, auth_user.id).await?;
    Ok(Json(PreferencesResponse { preferences: prefs }))
}

#[derive(Deserialize)]
pub struct UpdatePreferences {
    pub preferences: HashMap<String, String>,
}

/// PUT /api/user/preferences — set multiple preferences at once (merge, not replace).
pub async fn update_preferences(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<UpdatePreferences>,
) -> Result<Json<PreferencesResponse>, ApiError> {
    db::user_preferences::set_batch(&state.pool, auth_user.id, &body.preferences).await?;
    let prefs = db::user_preferences::get_all(&state.pool, auth_user.id).await?;
    Ok(Json(PreferencesResponse { preferences: prefs }))
}
