use std::sync::Arc;

use crate::api::auth::AuthUser;
use axum::extract::{Path, State};
use axum::{Extension, Json, http::HeaderMap};
use serde::Deserialize;

use super::ApiError;
use crate::api::responses::OkResponse;
use crate::serve::AppState;

#[cfg(test)]
mod inflight_tests;

#[derive(Deserialize)]
pub struct AssignBody {
    pub scope: String,
    pub theme_slug: String,
}

/// Refuses a theme name that is not a single path segment or has no folder
/// under `themes/`, so an assignment never points at a missing theme.
pub(crate) async fn require_theme(
    project_dir: &std::path::Path,
    theme: &str,
) -> Result<(), ApiError> {
    crate::api::validate_slug(theme)?;
    if !crate::site_themes::theme_exists(&project_dir.join("themes"), theme).await {
        return Err(ApiError::bad_request(format!(
            "Theme '{theme}' does not exist"
        )));
    }
    Ok(())
}

/// `GET /api/theme-assignments` — list all scope→theme assignments.
pub async fn list_assignments(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<AuthUser>,
) -> Result<Json<Vec<(String, String)>>, ApiError> {
    let all = sakka_db::theme_assignments::get_all_visible(&state.pool, actor.id).await?;
    Ok(Json(all))
}

/// `PUT /api/theme-assignments` — set a scope→theme assignment.
pub async fn set_assignment(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<AssignBody>,
) -> Result<Json<OkResponse>, ApiError> {
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause(
        "theme-assignment-capture",
        &state.project_dir.to_string_lossy(),
    )
    .await;
    let _sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    // The site default and the homepage read their themes from the
    // `site.default_theme` and `site.homepage_theme` settings only; an
    // assignment for either would be stored and never used.
    if let Some(error) = settings_scope_error(&body.scope) {
        return Err(error);
    }
    require_scope(&state.pool, &actor, &body.scope).await?;
    require_theme(&state.project_dir, &body.theme_slug).await?;

    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &actor, &headers, false)
            .await?;
    if let Some(space) = body.scope.strip_prefix("space.")
        && !writer.can_administer_space(actor.id, space).await?
    {
        return Err(ApiError::not_found("Space not found"));
    }
    writer
        .set_theme_assignment(&body.scope, &body.theme_slug)
        .await?;
    let mut rebuild = crate::builder::RebuildOnChange::new(&state.build_queue);
    rebuild.changed();
    writer.commit().await?;
    drop(rebuild);

    Ok(Json(OkResponse { ok: true }))
}

/// The 400 for a scope whose theme is a setting, not an assignment.
fn settings_scope_error(scope: &str) -> Option<ApiError> {
    match scope {
        "default" => Some(ApiError::bad_request(
            "The default theme is set in Settings, Appearance.",
        )),
        "homepage" => Some(ApiError::bad_request(
            "The homepage theme is set in Settings, Appearance.",
        )),
        _ => None,
    }
}

/// `DELETE /api/theme-assignments/:scope` — remove a scope assignment (reverts to default).
pub async fn delete_assignment(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<AuthUser>,
    headers: HeaderMap,
    Path(scope): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    if let Some(error) = settings_scope_error(&scope) {
        return Err(error);
    }
    let _sources = if scope.starts_with("space.") {
        Some(crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?)
    } else {
        None
    };
    require_scope(&state.pool, &actor, &scope).await?;

    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &actor, &headers, false)
            .await?;
    if let Some(space) = scope.strip_prefix("space.")
        && !writer.can_administer_space(actor.id, space).await?
    {
        return Err(ApiError::not_found("Space not found"));
    }
    writer.delete_theme_assignment(&scope).await?;
    let mut rebuild = crate::builder::RebuildOnChange::new(&state.build_queue);
    rebuild.changed();
    writer.commit().await?;
    drop(rebuild);

    Ok(Json(OkResponse { ok: true }))
}

async fn require_scope(
    pool: &sakka_db::Pool,
    actor: &AuthUser,
    scope: &str,
) -> Result<(), ApiError> {
    if let Some(space) = scope.strip_prefix("space.") {
        super::validate_slug(space)?;
        if sakka_db::spaces::get(pool, space).await?.is_none() {
            return Err(ApiError::not_found("Space not found"));
        }
        super::require_space_admin(pool, actor, space).await?;
    } else if !matches!(scope, "login" | "invitation") {
        return Err(ApiError::bad_request(
            "Unknown target. Choose the login page, the invitation page or a space.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn actor() -> Extension<AuthUser> {
        Extension(AuthUser {
            id: 0,
            username: "fixture-admin".into(),
            role: "admin".into(),
        })
    }

    /// The homepage reads its theme from the `site.homepage_theme` setting, so
    /// a homepage assignment would be stored and never used.
    #[tokio::test]
    async fn assigning_a_theme_to_the_homepage_is_refused() {
        let tmp = tempfile::TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);

        let error = set_assignment(
            State(state.clone()),
            actor(),
            HeaderMap::new(),
            Json(AssignBody {
                scope: "homepage".into(),
                theme_slug: "vanilla-base".into(),
            }),
        )
        .await
        .expect_err("a homepage assignment is refused");

        assert_eq!(error.status(), axum::http::StatusCode::BAD_REQUEST);
        assert!(
            format!("{error:?}").contains("Settings, Appearance"),
            "{error:?}"
        );
        assert!(
            sakka_db::theme_assignments::get(&state.pool, "homepage")
                .await
                .unwrap()
                .is_none()
        );
    }

    /// The login and invitation pages read their own assignment; it saves,
    /// reads back, and clearing it falls back to the default theme.
    #[tokio::test]
    async fn login_and_invitation_assignments_save_and_clear() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(tmp.path().join("themes/harbour")).unwrap();
        let pool = sakka_db::test_support::pool().await;
        let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);
        let fallback = crate::api::auth::login_theme(State(state.clone()))
            .await
            .0
            .theme;

        for scope in ["login", "invitation"] {
            let read = || async {
                if scope == "login" {
                    crate::api::auth::login_theme(State(state.clone()))
                        .await
                        .0
                        .theme
                } else {
                    crate::api::auth::invite_theme(State(state.clone()))
                        .await
                        .0
                        .theme
                }
            };
            let _ = set_assignment(
                State(state.clone()),
                actor(),
                HeaderMap::new(),
                Json(AssignBody {
                    scope: scope.into(),
                    theme_slug: "harbour".into(),
                }),
            )
            .await
            .unwrap_or_else(|error| panic!("{scope}: {error:?}"));
            assert_eq!(read().await, "harbour", "{scope}");

            let _ = delete_assignment(
                State(state.clone()),
                actor(),
                HeaderMap::new(),
                Path(scope.to_string()),
            )
            .await
            .unwrap();
            assert_eq!(read().await, fallback, "{scope}");
        }

        // The theme name is checked as for every other scope.
        let error = set_assignment(
            State(state.clone()),
            actor(),
            HeaderMap::new(),
            Json(AssignBody {
                scope: "login".into(),
                theme_slug: "../evil".into(),
            }),
        )
        .await
        .expect_err("an invalid theme name is refused");
        assert_eq!(error.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    /// Without their own assignment the login and invitation pages use the
    /// site default theme, which Settings, Appearance sets.
    #[tokio::test]
    async fn the_login_page_falls_back_to_the_site_default_setting() {
        let tmp = tempfile::TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);
        sakka_db::settings::set(
            &state.pool,
            sakka_db::settings::SITE_DEFAULT_THEME,
            "terminal",
        )
        .await
        .unwrap();

        assert_eq!(
            crate::api::auth::login_theme(State(state.clone()))
                .await
                .0
                .theme,
            "terminal"
        );
        assert_eq!(
            crate::api::auth::invite_theme(State(state.clone()))
                .await
                .0
                .theme,
            "terminal"
        );
    }

    /// The site default theme lives in the `site.default_theme` setting only.
    #[tokio::test]
    async fn setting_or_clearing_a_default_assignment_is_refused() {
        let tmp = tempfile::TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);

        let set = set_assignment(
            State(state.clone()),
            actor(),
            HeaderMap::new(),
            Json(AssignBody {
                scope: "default".into(),
                theme_slug: "harbour".into(),
            }),
        )
        .await
        .expect_err("a default assignment is refused");
        let clear = delete_assignment(
            State(state.clone()),
            actor(),
            HeaderMap::new(),
            Path("default".into()),
        )
        .await
        .expect_err("clearing the default is refused");

        for error in [set, clear] {
            assert_eq!(error.status(), axum::http::StatusCode::BAD_REQUEST);
            assert!(
                format!("{error:?}").contains("The default theme is set in Settings, Appearance."),
                "{error:?}"
            );
        }
        assert_ne!(
            sakka_db::theme_assignments::get(&state.pool, "default")
                .await
                .unwrap()
                .as_deref(),
            Some("harbour")
        );
    }

    /// An assignment must name a theme that exists, and a space scope a space
    /// that exists; otherwise it would point at nothing.
    #[tokio::test]
    async fn assignments_must_name_an_existing_theme_and_space() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(tmp.path().join("themes/harbour")).unwrap();
        let pool = sakka_db::test_support::pool().await;
        let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);
        sakka_db::spaces::insert(
            &state.pool,
            &sakka_db::spaces::SpaceRow {
                slug: "blog".into(),
                name: "Blog".into(),
                description: None,
                theme: None,
                space_type: "blog".into(),
                layout: None,
                sections_json: None,
                cover: None,
                cover_remix_id: None,
                visibility: "public".parse().unwrap(),
                default_visibility: None,
                default_license: None,
                sort_order: 0,
                backend_name: None,
                git_remote: None,
                cover_video: None,
                card_label: None,
                accent_color: None,
                card_source: None,
                card_animation: None,
            },
        )
        .await
        .unwrap();
        let assign = |scope: &str, theme: &str| {
            set_assignment(
                State(state.clone()),
                actor(),
                HeaderMap::new(),
                Json(AssignBody {
                    scope: scope.into(),
                    theme_slug: theme.into(),
                }),
            )
        };

        for (scope, theme) in [
            ("login", "missing"),
            ("space.blog", "missing"),
            ("space.nope", "harbour"),
            ("space.Bad Slug", "harbour"),
        ] {
            let error = assign(scope, theme)
                .await
                .err()
                .unwrap_or_else(|| panic!("{scope} {theme}"));
            assert_eq!(
                error.status(),
                if matches!(scope, "space.nope" | "space.Bad Slug") {
                    axum::http::StatusCode::NOT_FOUND
                } else {
                    axum::http::StatusCode::BAD_REQUEST
                },
                "{scope} {theme}"
            );
        }
        assert!(
            sakka_db::theme_assignments::get_all(&state.pool)
                .await
                .unwrap()
                .iter()
                .all(|(scope, _)| scope == "default")
        );

        let _ = assign("space.blog", "harbour").await.unwrap();
        assert_eq!(
            sakka_db::theme_assignments::get(&state.pool, "space.blog")
                .await
                .unwrap()
                .as_deref(),
            Some("harbour")
        );
    }
}
