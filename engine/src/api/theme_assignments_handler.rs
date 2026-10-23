use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use serde::Deserialize;

use super::ApiError;
use crate::api::responses::OkResponse;
use crate::serve::AppState;

#[derive(Deserialize)]
pub struct AssignBody {
    pub scope: String,
    pub theme_slug: String,
}

/// `GET /api/theme-assignments` — list all scope→theme assignments.
pub async fn list_assignments(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<(String, String)>>, ApiError> {
    let all = sakka_db::theme_assignments::get_all(&state.pool).await?;
    Ok(Json(all))
}

/// `PUT /api/theme-assignments` — set a scope→theme assignment.
pub async fn set_assignment(
    State(state): State<Arc<AppState>>,
    Json(body): Json<AssignBody>,
) -> Result<Json<OkResponse>, ApiError> {
    // The site default and the homepage read their themes from the
    // `site.default_theme` and `site.homepage_theme` settings only; an
    // assignment for either would be stored and never used.
    if let Some(error) = settings_scope_error(&body.scope) {
        return Err(error);
    }
    // Validate scope format. The login and invitation pages read their own
    // assignment (`auth::auth_theme`).
    if !matches!(body.scope.as_str(), "login" | "invitation") && !body.scope.starts_with("space.") {
        return Err(ApiError::bad_request(
            "Invalid scope. Must be 'login', 'invitation' or 'space.<slug>'",
        ));
    }

    // Validate the theme slug (rejects empty, path traversal, slashes, null bytes)
    crate::api::validate_slug(&body.theme_slug)?;

    sakka_db::theme_assignments::set(&state.pool, &body.scope, &body.theme_slug).await?;
    state.build_queue.build_background();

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
    Path(scope): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    if let Some(error) = settings_scope_error(&scope) {
        return Err(error);
    }

    sakka_db::theme_assignments::delete(&state.pool, &scope).await?;
    state.build_queue.build_background();

    Ok(Json(OkResponse { ok: true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The homepage reads its theme from the `site.homepage_theme` setting, so
    /// a homepage assignment would be stored and never used.
    #[tokio::test]
    async fn assigning_a_theme_to_the_homepage_is_refused() {
        let tmp = tempfile::TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);

        let error = set_assignment(
            State(state.clone()),
            Json(AssignBody {
                scope: "homepage".into(),
                theme_slug: "vanilla-base".into(),
            }),
        )
        .await
        .err()
        .expect("a homepage assignment is refused");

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
                Json(AssignBody {
                    scope: scope.into(),
                    theme_slug: "harbour".into(),
                }),
            )
            .await
            .unwrap_or_else(|error| panic!("{scope}: {error:?}"));
            assert_eq!(read().await, "harbour", "{scope}");

            let _ = delete_assignment(State(state.clone()), Path(scope.to_string()))
                .await
                .unwrap();
            assert_eq!(read().await, fallback, "{scope}");
        }

        // The theme name is checked as for every other scope.
        let error = set_assignment(
            State(state.clone()),
            Json(AssignBody {
                scope: "login".into(),
                theme_slug: "../evil".into(),
            }),
        )
        .await
        .err()
        .expect("an invalid theme name is refused");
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
            Json(AssignBody {
                scope: "default".into(),
                theme_slug: "harbour".into(),
            }),
        )
        .await
        .err()
        .expect("a default assignment is refused");
        let clear = delete_assignment(State(state.clone()), Path("default".into()))
            .await
            .err()
            .expect("clearing the default is refused");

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
}
