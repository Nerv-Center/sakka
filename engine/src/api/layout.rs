use std::sync::Arc;

use axum::extract::State;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use super::{require_admin, ApiError};

#[derive(Debug, Serialize, Deserialize)]
pub struct LayoutConfig {
    pub max_width: i64,
    pub sticky_nav: bool,
    pub grid_min_width: i64,
}

/// `GET /api/layout` — read current layout settings.
pub async fn get_layout(
    State(state): State<Arc<AppState>>,
) -> Result<Json<LayoutConfig>, ApiError> {
    use sakka_db::settings as s;
    Ok(Json(LayoutConfig {
        max_width: s::layout_max_width(&state.pool).await,
        sticky_nav: s::layout_sticky_nav(&state.pool).await,
        grid_min_width: s::layout_grid_min_width(&state.pool).await,
    }))
}

/// `PUT /api/layout` — validate and update layout settings.
pub async fn update_layout(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<LayoutConfig>,
) -> Result<Json<LayoutConfig>, ApiError> {
    require_admin(&user)?;

    if !(30..=120).contains(&body.max_width) {
        return Err(ApiError::bad_request(
            "max_width must be between 30 and 120",
        ));
    }
    if !(10..=28).contains(&body.grid_min_width) {
        return Err(ApiError::bad_request(
            "grid_min_width must be between 10 and 28",
        ));
    }

    use sakka_db::settings as s;
    s::set(&state.pool, s::LAYOUT_MAX_WIDTH, &body.max_width.to_string()).await?;
    s::set(&state.pool, s::LAYOUT_STICKY_NAV, if body.sticky_nav { "true" } else { "false" }).await?;
    s::set(&state.pool, s::LAYOUT_GRID_MIN_WIDTH, &body.grid_min_width.to_string()).await?;

    Ok(Json(body))
}
