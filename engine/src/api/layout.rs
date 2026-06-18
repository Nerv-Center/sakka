use std::sync::Arc;

use axum::extract::State;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::layout_cascade::{resolve_layout, EffectiveLayout, LayoutSources};
use crate::serve::AppState;
use super::{require_admin, ApiError};

/// `GET /api/layout` response: the effective values (for the default theme),
/// where each came from, and what each field becomes on reset (the
/// no-instance resolution).
#[derive(Debug, Serialize)]
pub struct LayoutState {
    pub values: EffectiveLayout,
    pub sources: LayoutSources,
    pub inherited: EffectiveLayout,
}

async fn layout_state(state: &AppState) -> Result<LayoutState, ApiError> {
    use sakka_db::settings as s;
    let ov = s::layout_overrides(&state.pool).await;
    let default_theme = sakka_db::theme_assignments::get_default(&state.pool)
        .await
        .unwrap_or_else(|_| "vanilla-base".to_string());
    let manifest_layout = sakka_content::render::manifest::ThemeManifest::load(
        &state.project_dir.join("themes").join(&default_theme),
    )
    .ok()
    .flatten()
    .and_then(|m| m.layout);
    let (values, sources) = resolve_layout(&ov, manifest_layout.as_ref());
    let (inherited, _) = resolve_layout(&Default::default(), manifest_layout.as_ref());
    Ok(LayoutState { values, sources, inherited })
}

/// `GET /api/layout` — effective layout + per-field provenance.
pub async fn get_layout(
    State(state): State<Arc<AppState>>,
) -> Result<Json<LayoutState>, ApiError> {
    Ok(Json(layout_state(&state).await?))
}

/// `PUT /api/layout` body — partial: only present fields become instance
/// overrides; `reset` names revert fields to inheritance (deletes the row).
#[derive(Deserialize)]
pub struct LayoutPatch {
    pub max_width: Option<i64>,
    pub sticky_nav: Option<bool>,
    pub grid_min_width: Option<i64>,
    pub post_width: Option<i64>,
    pub toc: Option<String>,
    pub show_tags: Option<bool>,
    pub show_date: Option<bool>,
    pub show_author: Option<bool>,
    #[serde(default)]
    pub reset: Vec<String>,
}

pub async fn update_layout(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<LayoutPatch>,
) -> Result<Json<LayoutState>, ApiError> {
    require_admin(&user)?;
    use sakka_db::settings as s;

    if let Some(v) = body.max_width {
        if !(30..=120).contains(&v) {
            return Err(ApiError::bad_request("max_width must be between 30 and 120"));
        }
        s::set(&state.pool, s::LAYOUT_MAX_WIDTH, &v.to_string()).await?;
    }
    if let Some(v) = body.sticky_nav {
        s::set(&state.pool, s::LAYOUT_STICKY_NAV, if v { "true" } else { "false" }).await?;
    }
    if let Some(v) = body.grid_min_width {
        if !(10..=28).contains(&v) {
            return Err(ApiError::bad_request("grid_min_width must be between 10 and 28"));
        }
        s::set(&state.pool, s::LAYOUT_GRID_MIN_WIDTH, &v.to_string()).await?;
    }
    if let Some(v) = body.post_width {
        if !(20..=80).contains(&v) {
            return Err(ApiError::bad_request("post_width must be between 20 and 80"));
        }
        s::set(&state.pool, s::LAYOUT_POST_WIDTH, &v.to_string()).await?;
    }
    if let Some(v) = &body.toc {
        if !["floating", "none"].contains(&v.as_str()) {
            return Err(ApiError::bad_request("toc must be 'floating' or 'none'"));
        }
        s::set(&state.pool, s::LAYOUT_TOC, v).await?;
    }
    if let Some(v) = body.show_tags {
        s::set(&state.pool, s::LAYOUT_SHOW_TAGS, if v { "true" } else { "false" }).await?;
    }
    if let Some(v) = body.show_date {
        s::set(&state.pool, s::LAYOUT_SHOW_DATE, if v { "true" } else { "false" }).await?;
    }
    if let Some(v) = body.show_author {
        s::set(&state.pool, s::LAYOUT_SHOW_AUTHOR, if v { "true" } else { "false" }).await?;
    }

    for name in &body.reset {
        let key = match name.as_str() {
            "max_width" => s::LAYOUT_MAX_WIDTH,
            "sticky_nav" => s::LAYOUT_STICKY_NAV,
            "grid_min_width" => s::LAYOUT_GRID_MIN_WIDTH,
            "post_width" => s::LAYOUT_POST_WIDTH,
            "toc" => s::LAYOUT_TOC,
            "show_tags" => s::LAYOUT_SHOW_TAGS,
            "show_date" => s::LAYOUT_SHOW_DATE,
            "show_author" => s::LAYOUT_SHOW_AUTHOR,
            other => return Err(ApiError::bad_request(format!("unknown layout field `{other}`"))),
        };
        s::delete(&state.pool, key).await?;
    }

    Ok(Json(layout_state(&state).await?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout_cascade::Source;
    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    fn admin_user(id: i64) -> AuthUser {
        AuthUser { id, username: "admin".into(), role: "admin".into() }
    }

    async fn admin_id(state: &Arc<AppState>) -> i64 {
        sakka_db::users::create(
            &state.pool, "admin",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap()
    }

    fn empty_patch() -> LayoutPatch {
        LayoutPatch {
            max_width: None, sticky_nav: None, grid_min_width: None, post_width: None,
            toc: None, show_tags: None, show_date: None, show_author: None, reset: vec![],
        }
    }

    #[tokio::test]
    async fn get_layout_all_builtin_on_fresh_instance() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let Json(st) = get_layout(State(state)).await.unwrap();
        assert_eq!(st.values.max_width, 48);
        assert_eq!(st.sources.max_width, Source::Builtin);
        assert_eq!(st.values, st.inherited, "nothing overridden -> values == inherited");
    }

    #[tokio::test]
    async fn default_theme_posture_is_the_inherited_leg() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // The default theme ships a posture in its manifest.
        let theme_dir = state.project_dir.join("themes").join("vanilla-base");
        std::fs::create_dir_all(&theme_dir).unwrap();
        std::fs::write(theme_dir.join("theme.toml"), "[layout]\nmax_width = 60\n").unwrap();

        let Json(st) = get_layout(State(state)).await.unwrap();
        assert_eq!(st.values.max_width, 60);
        assert_eq!(st.sources.max_width, Source::Theme);
        assert_eq!(st.values.post_width, 42, "undeclared fields stay builtin");
    }

    #[tokio::test]
    async fn partial_put_overrides_only_sent_fields() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = admin_id(&state).await;

        let Json(st) = update_layout(
            State(state.clone()), Extension(admin_user(uid)),
            Json(LayoutPatch { max_width: Some(72), ..empty_patch() }),
        ).await.unwrap();
        assert_eq!(st.values.max_width, 72);
        assert_eq!(st.sources.max_width, Source::Instance);
        assert_eq!(st.sources.sticky_nav, Source::Builtin, "unsent fields stay inherited");
    }

    #[tokio::test]
    async fn reset_returns_field_to_inheritance() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = admin_id(&state).await;

        let _ = update_layout(
            State(state.clone()), Extension(admin_user(uid)),
            Json(LayoutPatch { max_width: Some(72), sticky_nav: Some(true), ..empty_patch() }),
        ).await.unwrap();

        let Json(st) = update_layout(
            State(state.clone()), Extension(admin_user(uid)),
            Json(LayoutPatch { reset: vec!["max_width".into()], ..empty_patch() }),
        ).await.unwrap();
        assert_eq!(st.values.max_width, 48, "back to inherited");
        assert_eq!(st.sources.max_width, Source::Builtin);
        assert_eq!(st.sources.sticky_nav, Source::Instance, "other override kept");
    }

    #[tokio::test]
    async fn put_rejects_out_of_range_and_unknown_reset() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = admin_id(&state).await;

        let err = update_layout(
            State(state.clone()), Extension(admin_user(uid)),
            Json(LayoutPatch { max_width: Some(20), ..empty_patch() }),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);

        let err = update_layout(
            State(state.clone()), Extension(admin_user(uid)),
            Json(LayoutPatch { grid_min_width: Some(5), ..empty_patch() }),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);

        let err = update_layout(
            State(state), Extension(admin_user(uid)),
            Json(LayoutPatch { reset: vec!["bogus".into()], ..empty_patch() }),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }
}
