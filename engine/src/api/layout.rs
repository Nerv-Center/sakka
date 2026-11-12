use std::sync::Arc;

use axum::extract::State;
use axum::http::HeaderMap;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

use super::ApiError;
use crate::layout_cascade::{EffectiveLayout, LayoutSources, resolve_layout};
use crate::serve::AppState;

/// `GET /api/layout` response: the effective values (for the default theme),
/// where each came from, and what each field becomes on reset (the
/// no-instance resolution).
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct LayoutState {
    pub values: EffectiveLayout,
    pub sources: LayoutSources,
    pub inherited: EffectiveLayout,
}

async fn layout_state(state: &AppState) -> Result<LayoutState, ApiError> {
    use sakka_db::settings as s;
    let ov = s::layout_overrides(&state.pool).await;
    let default_theme = crate::site_themes::default_theme(&state.pool, &state.project_dir)
        .await
        .unwrap_or_else(|_| sakka_db::theme_assignments::BUILTIN_THEME.to_string());
    let theme_dir = state.project_dir.join("themes").join(&default_theme);
    let manifest_layout = crate::blocking::run(move || {
        sakka_content::render::manifest::ThemeManifest::load(&theme_dir)
    })
    .await
    .ok()
    .flatten()
    .and_then(|m| m.layout);
    let (values, sources) = resolve_layout(&ov, manifest_layout.as_ref());
    let (inherited, _) = resolve_layout(&Default::default(), manifest_layout.as_ref());
    Ok(LayoutState {
        values,
        sources,
        inherited,
    })
}

/// `GET /api/layout` — effective layout + per-field provenance.
pub async fn get_layout(State(state): State<Arc<AppState>>) -> Result<Json<LayoutState>, ApiError> {
    Ok(Json(layout_state(&state).await?))
}

/// `PUT /api/layout` body — partial: only present fields become instance
/// overrides; `reset` names revert fields to inheritance (deletes the row).
#[derive(Deserialize)]
pub struct LayoutPatch {
    pub max_width: Option<i64>,
    pub sticky_nav: Option<bool>,
    pub grid_min_width: Option<i64>,
    pub grid_max_columns: Option<i64>,
    pub post_width: Option<i64>,
    pub post_follows_page: Option<bool>,
    pub toc: Option<String>,
    pub show_tags: Option<bool>,
    pub show_date: Option<bool>,
    pub show_author: Option<bool>,
    #[serde(default)]
    pub reset: Vec<String>,
}

pub async fn update_layout(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<crate::api::auth::AuthUser>,
    headers: HeaderMap,
    Json(body): Json<LayoutPatch>,
) -> Result<Json<LayoutState>, ApiError> {
    let _sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    use sakka_db::settings as s;

    // Validate the complete draft before any mutation, so rejected values
    // cannot leave other fields silently saved.
    for (name, value, min, max) in [
        ("max_width", body.max_width, 20, 120),
        ("post_width", body.post_width, 20, 120),
        ("grid_min_width", body.grid_min_width, 10, 28),
        ("grid_max_columns", body.grid_max_columns, 0, 6),
    ] {
        if value.is_some_and(|v| !(min..=max).contains(&v)) {
            return Err(ApiError::bad_request(format!(
                "{name} must be between {min} and {max}"
            )));
        }
    }
    if body
        .toc
        .as_ref()
        .is_some_and(|v| !["floating", "none"].contains(&v.as_str()))
    {
        return Err(ApiError::bad_request(
            "Choose Floating sidebar or Hidden for the table of contents.",
        ));
    }
    for name in &body.reset {
        if ![
            "max_width",
            "post_width",
            "post_follows_page",
            "grid_min_width",
            "grid_max_columns",
            "sticky_nav",
            "toc",
            "show_tags",
            "show_date",
            "show_author",
        ]
        .contains(&name.as_str())
        {
            return Err(ApiError::bad_request(
                "This layout setting is not recognised. Reload the page.",
            ));
        }
    }
    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &actor, &headers, true)
            .await?;
    if let Some(v) = body.grid_max_columns {
        writer
            .set(s::LAYOUT_GRID_MAX_COLUMNS, &v.to_string())
            .await?;
    }
    if let Some(v) = body.post_follows_page {
        writer
            .set(
                s::LAYOUT_POST_FOLLOWS_PAGE,
                if v { "true" } else { "false" },
            )
            .await?;
    }
    if let Some(v) = body.max_width {
        writer.set(s::LAYOUT_MAX_WIDTH, &v.to_string()).await?;
    }
    if let Some(v) = body.sticky_nav {
        writer
            .set(s::LAYOUT_STICKY_NAV, if v { "true" } else { "false" })
            .await?;
    }
    if let Some(v) = body.grid_min_width {
        writer.set(s::LAYOUT_GRID_MIN_WIDTH, &v.to_string()).await?;
    }
    if let Some(v) = body.post_width {
        writer.set(s::LAYOUT_POST_WIDTH, &v.to_string()).await?;
    }
    if let Some(v) = &body.toc {
        writer.set(s::LAYOUT_TOC, v).await?;
    }
    if let Some(v) = body.show_tags {
        writer
            .set(s::LAYOUT_SHOW_TAGS, if v { "true" } else { "false" })
            .await?;
    }
    if let Some(v) = body.show_date {
        writer
            .set(s::LAYOUT_SHOW_DATE, if v { "true" } else { "false" })
            .await?;
    }
    if let Some(v) = body.show_author {
        writer
            .set(s::LAYOUT_SHOW_AUTHOR, if v { "true" } else { "false" })
            .await?;
    }

    for name in &body.reset {
        let key = match name.as_str() {
            "max_width" => s::LAYOUT_MAX_WIDTH,
            "sticky_nav" => s::LAYOUT_STICKY_NAV,
            "grid_min_width" => s::LAYOUT_GRID_MIN_WIDTH,
            "post_width" => s::LAYOUT_POST_WIDTH,
            "post_follows_page" => s::LAYOUT_POST_FOLLOWS_PAGE,
            "grid_max_columns" => s::LAYOUT_GRID_MAX_COLUMNS,
            "toc" => s::LAYOUT_TOC,
            "show_tags" => s::LAYOUT_SHOW_TAGS,
            "show_date" => s::LAYOUT_SHOW_DATE,
            "show_author" => s::LAYOUT_SHOW_AUTHOR,
            _ => {
                return Err(ApiError::bad_request(
                    "This layout setting is not recognised. Reload the page.",
                ));
            }
        };
        writer.delete(key).await?;
    }
    writer.commit().await?;

    Ok(Json(layout_state(&state).await?))
}

#[cfg(test)]
mod inflight_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout_cascade::Source;
    use tempfile::TempDir;

    async fn update_layout(
        State(state): State<Arc<AppState>>,
        body: Json<LayoutPatch>,
    ) -> Result<Json<LayoutState>, ApiError> {
        let username = format!("layout-test-{}", sakka_auth::generate_token());
        let actor_id = sakka_db::users::create(
            &state.pool,
            &username,
            "test-hash",
            sakka_db::users::Role::Admin,
        )
        .await?;
        sakka_db::operators::grant(&state.pool, actor_id).await?;
        let headers = crate::api::settings_scoped::test_headers_for(&state, actor_id).await;
        super::update_layout(
            State(state),
            Extension(crate::api::auth::AuthUser {
                id: actor_id,
                username,
                role: "admin".into(),
            }),
            headers,
            body,
        )
        .await
    }

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    fn empty_patch() -> LayoutPatch {
        LayoutPatch {
            grid_max_columns: None,
            post_follows_page: None,
            max_width: None,
            sticky_nav: None,
            grid_min_width: None,
            post_width: None,
            toc: None,
            show_tags: None,
            show_date: None,
            show_author: None,
            reset: vec![],
        }
    }

    #[tokio::test]
    async fn get_layout_all_builtin_on_fresh_instance() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let Json(st) = get_layout(State(state)).await.unwrap();
        assert_eq!(st.values.max_width, 48);
        assert_eq!(st.sources.max_width, Source::Builtin);
        assert_eq!(
            st.values, st.inherited,
            "nothing overridden -> values == inherited"
        );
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

    /// The layout read and write wait for the default theme's manifest
    /// without holding the runtime thread.
    #[cfg(unix)]
    #[tokio::test]
    async fn layout_reads_the_theme_manifest_off_the_runtime_thread() {
        use crate::test_fifo::assert_reads_off_runtime;
        const MANIFEST: &[u8] = b"[layout]\nmax_width = 60\n";
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let theme_dir = state.project_dir.join("themes").join("vanilla-base");
        std::fs::create_dir_all(&theme_dir).unwrap();
        let manifest = theme_dir.join("theme.toml");

        let request = get_layout(State(state.clone()));
        let Json(st) = assert_reads_off_runtime(&manifest, MANIFEST, request)
            .await
            .unwrap();
        assert_eq!(st.values.max_width, 60);
        let patch = Json(LayoutPatch {
            show_tags: Some(false),
            ..empty_patch()
        });
        let request = update_layout(State(state), patch);
        let Json(st) = assert_reads_off_runtime(&manifest, MANIFEST, request)
            .await
            .unwrap();
        assert_eq!((st.values.max_width, st.values.show_tags), (60, false));
    }

    #[tokio::test]
    async fn partial_put_overrides_only_sent_fields() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let Json(st) = update_layout(
            State(state.clone()),
            Json(LayoutPatch {
                max_width: Some(72),
                ..empty_patch()
            }),
        )
        .await
        .unwrap();
        assert_eq!(st.values.max_width, 72);
        assert_eq!(st.sources.max_width, Source::Instance);
        assert_eq!(
            st.sources.sticky_nav,
            Source::Builtin,
            "unsent fields stay inherited"
        );
    }

    #[tokio::test]
    async fn reset_returns_field_to_inheritance() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let _ = update_layout(
            State(state.clone()),
            Json(LayoutPatch {
                max_width: Some(72),
                sticky_nav: Some(true),
                ..empty_patch()
            }),
        )
        .await
        .unwrap();

        let Json(st) = update_layout(
            State(state.clone()),
            Json(LayoutPatch {
                reset: vec!["max_width".into()],
                ..empty_patch()
            }),
        )
        .await
        .unwrap();
        assert_eq!(st.values.max_width, 48, "back to inherited");
        assert_eq!(st.sources.max_width, Source::Builtin);
        assert_eq!(
            st.sources.sticky_nav,
            Source::Instance,
            "other override kept"
        );
    }

    #[tokio::test]
    async fn narrow_page_widths_round_trip_without_changing_reading_width() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        for width in [20, 24, 29, 120] {
            let _ = update_layout(
                State(state.clone()),
                Json(LayoutPatch {
                    max_width: Some(width),
                    ..empty_patch()
                }),
            )
            .await
            .unwrap();
            let Json(st) = get_layout(State(state.clone())).await.unwrap();
            assert_eq!(st.values.max_width, width);
            assert_eq!(st.values.post_width, 42);
        }
    }

    #[tokio::test]
    async fn put_rejects_out_of_range_and_unknown_reset() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = update_layout(
            State(state.clone()),
            Json(LayoutPatch {
                max_width: Some(19),
                ..empty_patch()
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);

        let err = update_layout(
            State(state.clone()),
            Json(LayoutPatch {
                grid_min_width: Some(5),
                ..empty_patch()
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);

        let err = update_layout(
            State(state),
            Json(LayoutPatch {
                reset: vec!["bogus".into()],
                ..empty_patch()
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }
    #[tokio::test]
    async fn fluid_layout_controls_round_trip_and_reset_independently() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let patch: LayoutPatch = serde_json::from_value(serde_json::json!({
            "grid_max_columns": 3, "post_follows_page": true, "post_width": 30
        }))
        .unwrap();
        let Json(st) = update_layout(State(state.clone()), Json(patch))
            .await
            .unwrap();
        let json = serde_json::to_value(&st).unwrap();
        assert_eq!(json["values"]["grid_max_columns"], 3);
        assert_eq!(json["values"]["post_follows_page"], true);
        assert_eq!(
            st.values.post_width, 30,
            "linking retains the independent width"
        );
        let css = crate::layout_cascade::layout_css(&st.values);
        assert!(css.contains("--post-width: 100%"));
        assert!(css.contains("grid-template-columns: repeat(auto-fill"));
        let Json(st) = update_layout(
            State(state.clone()),
            Json(LayoutPatch {
                reset: vec!["grid_max_columns".into(), "post_follows_page".into()],
                ..empty_patch()
            }),
        )
        .await
        .unwrap();
        let json = serde_json::to_value(&st).unwrap();
        assert_eq!(json["values"]["grid_max_columns"], 0);
        assert_eq!(json["values"]["post_follows_page"], false);
        assert_eq!(json["sources"]["grid_max_columns"], "builtin");
        assert_eq!(st.values.post_width, 30);
    }

    #[tokio::test]
    async fn invalid_column_limit_does_not_partially_save_page_width() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        for invalid in [-1, 7] {
            let patch = serde_json::from_value(serde_json::json!({
                "max_width": 72, "grid_max_columns": invalid
            }))
            .unwrap();
            assert!(
                update_layout(State(state.clone()), Json(patch))
                    .await
                    .is_err()
            );
            let Json(st) = get_layout(State(state.clone())).await.unwrap();
            assert_eq!(st.values.max_width, 48);
        }
    }
}
