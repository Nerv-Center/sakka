use std::sync::Arc;

use axum::extract::State;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use super::{require_admin, ApiError};

#[derive(Debug, Serialize, Deserialize)]
pub struct LayoutConfig {
    // Site-wide
    pub max_width: i64,
    pub sticky_nav: bool,
    pub grid_min_width: i64,
    // Posts
    pub post_width: i64,
    pub toc: String,
    pub show_tags: bool,
    pub show_date: bool,
    pub show_author: bool,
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
        post_width: s::layout_post_width(&state.pool).await,
        toc: s::layout_toc(&state.pool).await,
        show_tags: s::layout_show_tags(&state.pool).await,
        show_date: s::layout_show_date(&state.pool).await,
        show_author: s::layout_show_author(&state.pool).await,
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
    if !(20..=80).contains(&body.post_width) {
        return Err(ApiError::bad_request(
            "post_width must be between 20 and 80",
        ));
    }
    if !["floating", "none"].contains(&body.toc.as_str()) {
        return Err(ApiError::bad_request(
            "toc must be 'floating' or 'none'",
        ));
    }

    use sakka_db::settings as s;
    s::set(&state.pool, s::LAYOUT_MAX_WIDTH, &body.max_width.to_string()).await?;
    s::set(&state.pool, s::LAYOUT_STICKY_NAV, if body.sticky_nav { "true" } else { "false" }).await?;
    s::set(&state.pool, s::LAYOUT_GRID_MIN_WIDTH, &body.grid_min_width.to_string()).await?;
    s::set(&state.pool, s::LAYOUT_POST_WIDTH, &body.post_width.to_string()).await?;
    s::set(&state.pool, s::LAYOUT_TOC, &body.toc).await?;
    s::set(&state.pool, s::LAYOUT_SHOW_TAGS, if body.show_tags { "true" } else { "false" }).await?;
    s::set(&state.pool, s::LAYOUT_SHOW_DATE, if body.show_date { "true" } else { "false" }).await?;
    s::set(&state.pool, s::LAYOUT_SHOW_AUTHOR, if body.show_author { "true" } else { "false" }).await?;

    Ok(Json(body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    fn admin_user(id: i64) -> AuthUser {
        AuthUser { id, username: "admin".into(), role: "admin".into() }
    }

    /// Default posts fields for tests that only care about site-wide settings.
    fn with_post_defaults(max_width: i64, sticky_nav: bool, grid_min_width: i64) -> LayoutConfig {
        LayoutConfig {
            max_width, sticky_nav, grid_min_width,
            post_width: 42, toc: "floating".into(),
            show_tags: true, show_date: true, show_author: true,
        }
    }

    #[tokio::test]
    async fn get_layout_returns_defaults() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let Json(layout) = get_layout(State(state)).await.expect("get layout");
        assert_eq!(layout.max_width, 48);
        assert!(!layout.sticky_nav);
        assert_eq!(layout.grid_min_width, 16);
    }

    #[tokio::test]
    async fn update_layout_persists_values() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = sakka_db::users::create(
            &state.pool, "admin", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();

        let body = with_post_defaults(72, true, 20);
        let Json(result) = update_layout(
            State(state.clone()), Extension(admin_user(user_id)), Json(body),
        ).await.expect("update layout");

        assert_eq!(result.max_width, 72);
        assert!(result.sticky_nav);
        assert_eq!(result.grid_min_width, 20);

        // Re-read to confirm persistence
        let Json(layout) = get_layout(State(state)).await.expect("re-read layout");
        assert_eq!(layout.max_width, 72);
        assert!(layout.sticky_nav);
        assert_eq!(layout.grid_min_width, 20);
    }

    #[tokio::test]
    async fn update_layout_rejects_max_width_too_low() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = sakka_db::users::create(
            &state.pool, "admin", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();

        let body = with_post_defaults(20, false, 16);
        let err = update_layout(
            State(state), Extension(admin_user(user_id)), Json(body),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn update_layout_rejects_max_width_too_high() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = sakka_db::users::create(
            &state.pool, "admin", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();

        let body = with_post_defaults(200, false, 16);
        let err = update_layout(
            State(state), Extension(admin_user(user_id)), Json(body),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn update_layout_rejects_grid_min_width_out_of_range() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = sakka_db::users::create(
            &state.pool, "admin", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();

        let body = with_post_defaults(48, false, 5);
        let err = update_layout(
            State(state), Extension(admin_user(user_id)), Json(body),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }
}
