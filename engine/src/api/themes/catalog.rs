//! Theme listing, creation and deletion. File editing and transfer remain in their own modules.

use crate::api::responses::DeletedName;
use crate::api::themes::copy_theme_filtered;
use crate::api::{ApiError, auth::AuthUser, validate_slug};
use crate::serve::AppState;
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::HeaderMap,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ThemeInfo {
    pub(super) slug: String,
    pub(super) templates: Vec<String>,
    pub(super) palette: Option<crate::api::themes::palette::ThemePalette>,
    /// The site rebuild a create or import started, which publishes the new
    /// theme's stylesheet; follow it with `GET /api/build/{id}`. Absent in
    /// listings, and when too many rebuilds are tracked to track this one (it
    /// runs either way).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) build_id: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateTheme {
    name: String,
    from: Option<String>,
    /// Theme type: "homepage", "content", or "full" (default).
    /// Controls which files are copied from the base theme.
    theme_type: Option<String>,
    /// Also copy the base theme's settings stored in the database (token
    /// overrides, structure, background, decoration, component settings), so
    /// the new theme looks like the base does now. The admin's Duplicate and
    /// New theme both set it; without it only the files are copied.
    #[serde(default)]
    copy_settings: bool,
}

pub async fn list(State(state): State<Arc<AppState>>) -> Result<Json<Vec<ThemeInfo>>, ApiError> {
    let themes_dir = state.project_dir.join("themes");
    let dir = themes_dir.clone();
    let mut themes = tokio::task::spawn_blocking(move || collect_themes(&dir))
        .await
        .map_err(|e| ApiError::internal(format!("Theme listing failed: {e}")))?;
    let slugs = themes.iter().map(|theme| theme.slug.clone()).collect();
    let palettes = crate::api::themes::palette::load_many(themes_dir, slugs, &state.pool).await?;
    for (theme, palette) in themes.iter_mut().zip(palettes) {
        theme.palette = palette;
    }
    Ok(Json(themes))
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(payload): Json<CreateTheme>,
) -> Result<Json<ThemeInfo>, ApiError> {
    crate::api::mutation::run(async move {
        let slug = slug::slugify(&payload.name);
        validate_slug(&slug)?;

        let themes_dir = state.project_dir.join("themes");
        let target = themes_dir.join(&slug);

        if target.exists() {
            return Err(ApiError::conflict(format!(
                "Theme '{}' already exists",
                slug
            )));
        }

        let base = payload
            .from
            .as_deref()
            .unwrap_or(sakka_db::theme_assignments::BUILTIN_THEME);
        validate_slug(base)?;
        let source = themes_dir.join(base);
        if !source.exists() {
            return Err(ApiError::not_found(format!(
                "Base theme '{}' not found",
                base
            )));
        }

        let theme_type = payload.theme_type.as_deref().unwrap_or("full");
        let mut authority = crate::api::settings_scoped::begin_current_admin_write(
            &state, &auth_user, &headers, true,
        )
        .await?;
        tokio::task::spawn_blocking({
            let (target, theme_type) = (target.clone(), theme_type.to_owned());
            move || copy_theme_filtered(&source, &target, &theme_type)
        })
        .await?
        .map_err(ApiError::from)?;
        if payload.copy_settings
            && let Err(error) = authority.copy_theme_configs(base, &slug).await
        {
            // Don't leave a copy that looks like the base but lost its settings.
            let _ = tokio::fs::remove_dir_all(&target).await;
            return Err(error.into());
        }
        if let Err(error) = authority.commit().await {
            let _ = tokio::fs::remove_dir_all(&target).await;
            return Err(error.into());
        }

        let pool = state.pool.clone();
        let uid = auth_user.id;
        let slug_audit = slug.clone();
        tokio::spawn(async move {
            let _ = sakka_db::audit::log(
                &pool,
                Some(uid),
                sakka_db::audit::actions::THEME_CREATE,
                Some("theme"),
                Some(&slug_audit),
                None,
                None,
            )
            .await;
        });

        let build_id = start_site_rebuild(&state);

        let templates = tokio::task::spawn_blocking(move || list_templates(&target)).await?;
        let palette = crate::api::themes::palette::load_one(themes_dir, &slug, &state.pool).await;
        Ok(Json(ThemeInfo {
            slug,
            templates,
            palette,
            build_id,
        }))
    })
    .await
}

/// The name of the first space whose `_space.toml` selects `theme`.
fn space_using_theme(
    content_dir: &std::path::Path,
    theme: &str,
) -> Result<Option<String>, ApiError> {
    if !content_dir.exists() {
        return Ok(None);
    }
    for entry in std::fs::read_dir(content_dir)? {
        let config_path = entry?.path().join("_space.toml");
        if config_path.exists() {
            let content = std::fs::read_to_string(&config_path)?;
            let space_config: sakka_content::content::space::SpaceConfig =
                toml::from_str(&content)?;
            if space_config.theme.as_deref() == Some(theme) {
                return Ok(Some(space_config.name));
            }
        }
    }
    Ok(None)
}

/// Start a site rebuild without waiting for it and return its tracking id.
/// The build publishes a theme that was just added at
/// `/static/themes/<slug>/style.css`, which the editor previews it with. The
/// caller returns the id so the admin can wait for that build and report its
/// failure; `None` means the build runs untracked.
pub(super) fn start_site_rebuild(state: &Arc<AppState>) -> Option<String> {
    state
        .build_queue
        .build_background_tracked()
        .map(|operation| operation.id)
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(name): Path<String>,
    headers: HeaderMap,
) -> Result<Json<DeletedName>, ApiError> {
    crate::api::mutation::run(async move {
        validate_slug(&name)?;

        if name == sakka_db::theme_assignments::BUILTIN_THEME {
            return Err(ApiError::forbidden("Cannot delete the built-in theme"));
        }

        let themes_dir = state.project_dir.join("themes");
        let target = themes_dir.join(&name);

        if !target.exists() {
            return Err(ApiError::not_found(format!("Theme '{}' not found", name)));
        }

        // Refuse while the site uses the theme: as its default or homepage theme
        // (sakka.toml with the settings laid over it, as the build resolves them),
        // or through an assignment (login, invitation, a space). Those surfaces
        // would lose their theme and its stored settings.
        let site = crate::site_themes::resolve(&state.pool, &state.project_dir).await?;
        let mut places: Vec<String> = Vec::new();
        if site.default == name {
            places.push("the site default".to_string());
        }
        if site.homepage == name {
            places.push("the homepage".to_string());
        }
        for scope in sakka_db::theme_assignments::list_for_theme(&state.pool, &name).await? {
            places.push(match scope.as_str() {
                "login" => "the login page".to_string(),
                "invitation" => "the invitation page".to_string(),
                other => format!("space '{}'", other.strip_prefix("space.").unwrap_or(other)),
            });
        }
        if !places.is_empty() {
            return Err(ApiError::conflict(format!(
                "Theme '{}' is in use by {}. Assign another theme there, then delete it.",
                name,
                places.join(", ")
            )));
        }

        // Check if any space uses this theme
        let content_dir = state.project_dir.join("content");
        let theme = name.clone();
        if let Some(space) =
            tokio::task::spawn_blocking(move || space_using_theme(&content_dir, &theme)).await??
        {
            return Err(ApiError::conflict(format!(
                "Theme '{}' is in use by space '{}'. Assign another theme there, then delete it.",
                name, space
            )));
        }

        let mut authority = crate::api::settings_scoped::begin_current_admin_write(
            &state, &auth_user, &headers, true,
        )
        .await?;

        // The stored settings go with the folder, so a later theme with this
        // name doesn't inherit them. Move the folder aside first (a rename on the
        // same volume), then delete the rows; if that fails, put the folder back.
        // The slow recursive removal runs last, off the async workers and outside
        // any database transaction.
        let trash = state
            .project_dir
            .join(".theme-trash")
            .join(format!("{name}-{}", uuid::Uuid::new_v4()));
        if let Some(parent) = trash.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::rename(&target, &trash).await?;
        if let Err(error) = authority.delete_theme_configs(&name).await {
            if let Err(restore) = tokio::fs::rename(&trash, &target).await {
                tracing::error!(
                    "Theme '{name}' kept its settings but its folder is at {}: {restore}",
                    trash.display()
                );
            }
            return Err(error.into());
        }
        if let Err(error) = authority.commit().await {
            if let Err(restore) = tokio::fs::rename(&trash, &target).await {
                tracing::error!(
                    "Theme '{name}' commit failed; its folder is at {}: {restore}",
                    trash.display()
                );
            }
            return Err(error.into());
        }
        tokio::task::spawn_blocking(move || {
            if let Err(error) = std::fs::remove_dir_all(&trash) {
                tracing::warn!("Could not remove {}: {error}", trash.display());
            }
        });

        let pool = state.pool.clone();
        let uid = auth_user.id;
        let name_audit = name.clone();
        tokio::spawn(async move {
            let _ = sakka_db::audit::log(
                &pool,
                Some(uid),
                sakka_db::audit::actions::THEME_DELETE,
                Some("theme"),
                Some(&name_audit),
                None,
                None,
            )
            .await;
        });

        Ok(Json(DeletedName { deleted: name }))
    })
    .await
}

fn collect_themes(themes_dir: &std::path::Path) -> Vec<ThemeInfo> {
    let mut themes = Vec::new();

    if let Ok(entries) = std::fs::read_dir(themes_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir()
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
                && !name.starts_with('.')
            {
                themes.push(ThemeInfo {
                    slug: name.to_string(),
                    templates: list_templates(&path),
                    palette: None,
                    build_id: None,
                });
            }
        }
    }

    themes.sort_by(|a, b| a.slug.cmp(&b.slug));
    themes
}

fn list_templates(theme_dir: &std::path::Path) -> Vec<String> {
    let mut templates = Vec::new();

    if let Ok(entries) = std::fs::read_dir(theme_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file()
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
                && name.ends_with(".html")
            {
                templates.push(name.to_string());
            }
        }
    }

    templates.sort();
    templates
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::api::settings::tests_support::admin_auth;

    /// App state over a minimal project that can build: a config and the
    /// built-in theme.
    pub(in crate::api::themes) async fn project_state(tmp: &std::path::Path) -> Arc<AppState> {
        std::fs::write(
            tmp.join("sakka.toml"),
            "title = \"Test\"\nbase_url = \"https://example.com\"\n",
        )
        .unwrap();
        crate::commands::restore_default_theme(tmp).unwrap();
        let pool = sakka_db::test_support::pool().await;
        Arc::new(crate::serve::test_app_state(tmp, pool).await)
    }

    pub(in crate::api::themes) async fn operator_headers(state: &AppState) -> HeaderMap {
        let headers = crate::api::settings_scoped::test_headers_for(state, 1).await;
        sakka_db::operators::grant(&state.pool, 1).await.unwrap();
        headers
    }

    /// Follow a rebuild the server started until it finishes.
    pub(in crate::api::themes) async fn finish_build(
        state: &AppState,
        id: &str,
    ) -> crate::builder::BuildStatus {
        use crate::builder::BuildStatus;
        tokio::time::timeout(std::time::Duration::from_secs(60), async {
            loop {
                let status = state.build_queue.operation(id).expect("tracked").status;
                if matches!(status, BuildStatus::Succeeded | BuildStatus::Failed) {
                    return status;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the build finishes")
    }

    /// Theme creation still starts a build, but an unassigned theme stays out of
    /// the public output. Create must not wait for
    /// that build inside the request: `/api` requests time out after 30 s, and a
    /// build queued behind a running one can take longer.
    #[tokio::test]
    async fn create_names_the_rebuild_it_started_without_waiting_for_it() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = project_state(tmp.path()).await;
        // Hold the publication writer, so a build cannot finish meanwhile.
        let writer = crate::publication::BuildGeneration::begin(&state.output_dir).unwrap();

        let created = tokio::time::timeout(
            std::time::Duration::from_millis(500),
            create(
                State(state.clone()),
                Extension(admin_auth()),
                operator_headers(&state).await,
                Json(CreateTheme {
                    name: "Harbour Light".into(),
                    from: Some("vanilla-base".into()),
                    theme_type: None,
                    copy_settings: false,
                }),
            ),
        )
        .await;
        drop(writer);
        let Json(theme) = created
            .expect("create must not wait for the build")
            .unwrap();
        assert_eq!(theme.slug, "harbour-light");

        let id = theme.build_id.expect("create names the rebuild it started");
        assert_eq!(
            finish_build(&state, &id).await,
            crate::builder::BuildStatus::Succeeded
        );
        assert!(
            !serves_stylesheet(&state, "harbour-light"),
            "an unassigned theme must stay out of the public build"
        );
    }

    /// Whether the live site (the active build generation, when there is one)
    /// has `static/themes/<slug>/style.css`.
    pub(in crate::api::themes) fn serves_stylesheet(state: &AppState, slug: &str) -> bool {
        crate::publication::Snapshot::open(&state.output_dir).is_ok_and(|site| {
            site.path()
                .join("static/themes")
                .join(slug)
                .join("style.css")
                .is_file()
        })
    }

    async fn create_from_vanilla_base(state: &Arc<AppState>, name: &str, copy_settings: bool) {
        let _ = create(
            State(state.clone()),
            Extension(admin_auth()),
            operator_headers(state).await,
            Json(CreateTheme {
                name: name.into(),
                from: Some("vanilla-base".into()),
                theme_type: None,
                copy_settings,
            }),
        )
        .await
        .unwrap();
    }

    async fn edit_accent(state: &AppState, theme: &str) {
        let accent = serde_json::json!({"color.accent": "#0f766e"});
        sakka_db::theme_configs::set(&state.pool, theme, "default", "tokens", &accent)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn duplicating_a_theme_copies_its_settings() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = project_state(tmp.path()).await;
        edit_accent(&state, "vanilla-base").await;

        create_from_vanilla_base(&state, "Harbour Night", true).await;

        let source = sakka_db::theme_configs::get_all(&state.pool, "vanilla-base")
            .await
            .unwrap();
        let copy = sakka_db::theme_configs::get_all(&state.pool, "harbour-night")
            .await
            .unwrap();
        assert!(!source.is_empty());
        assert_eq!(copy, source);
    }

    /// On the same instance a copy keeps the homepage and per-space rows too, so
    /// assigning it where the source was assigned looks the same.
    #[tokio::test]
    async fn duplicating_a_theme_copies_its_homepage_and_space_settings() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = project_state(tmp.path()).await;
        for scope in ["default", "homepage", "space.example"] {
            let accent = serde_json::json!({"color.accent": "#0f766e"});
            sakka_db::theme_configs::set(&state.pool, "vanilla-base", scope, "tokens", &accent)
                .await
                .unwrap();
        }

        create_from_vanilla_base(&state, "Harbour Night", true).await;

        let scopes: Vec<String> = sakka_db::theme_configs::get_all(&state.pool, "harbour-night")
            .await
            .unwrap()
            .into_iter()
            .map(|(scope, _, _)| scope)
            .collect();
        assert_eq!(scopes, ["default", "homepage", "space.example"]);
    }

    /// The tokenized editor preview builds an unassigned theme separately, with
    /// its copied component settings, outside the public output.
    #[tokio::test]
    async fn an_unassigned_duplicate_has_its_component_settings_built() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = project_state(tmp.path()).await;
        let elevated = serde_json::json!({ "depth": "elevated" });
        sakka_db::theme_configs::set(&state.pool, "vanilla-base", "component", "cards", &elevated)
            .await
            .unwrap();

        let Json(theme) = create(
            State(state.clone()),
            Extension(admin_auth()),
            operator_headers(&state).await,
            Json(CreateTheme {
                name: "Harbour Night".into(),
                from: Some("vanilla-base".into()),
                theme_type: None,
                copy_settings: true,
            }),
        )
        .await
        .unwrap();
        finish_build(&state, &theme.build_id.unwrap()).await;

        assert!(!serves_stylesheet(&state, "harbour-night"));
        let preview = tempfile::TempDir::new().unwrap();
        crate::builder::build_preview_theme_assets(
            &state.project_dir,
            &state.pool,
            "harbour-night",
            preview.path(),
        )
        .await
        .unwrap();
        let css =
            std::fs::read_to_string(preview.path().join("static/themes/harbour-night/style.css"))
                .unwrap();
        assert!(css.contains("--shadow-lg: 0 8px 24px rgb(0 0 0 / 18%);"));
    }

    /// A copy of a theme with no stored settings starts with none, even when
    /// rows were left under its name by a deleted theme.
    #[tokio::test]
    async fn copying_a_theme_without_settings_clears_rows_left_under_the_name() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = project_state(tmp.path()).await;
        edit_accent(&state, "harbour-night").await;

        create_from_vanilla_base(&state, "Harbour Night", true).await;

        let settings = sakka_db::theme_configs::get_all(&state.pool, "harbour-night")
            .await
            .unwrap();
        assert!(settings.is_empty(), "{settings:?}");
    }

    /// Without `copy_settings` only the files are copied.
    #[tokio::test]
    async fn create_without_copy_settings_copies_only_the_files() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = project_state(tmp.path()).await;
        edit_accent(&state, "vanilla-base").await;

        create_from_vanilla_base(&state, "Harbour Night", false).await;

        let settings = sakka_db::theme_configs::get_all(&state.pool, "harbour-night")
            .await
            .unwrap();
        assert!(settings.is_empty(), "{settings:?}");
    }
}

#[cfg(test)]
mod inflight_delete_tests;
