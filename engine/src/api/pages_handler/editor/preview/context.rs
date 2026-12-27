//! Build the same database-backed space/category inputs used by public output.
//! Queries are batched so preview cost does not grow by a query per section.

use crate::{
    api::ApiError,
    serve::{AppState, PreviewPermit},
};
use sakka_content::{
    content::{category::CategoryConfig, graph::PreloadedConfig, space::SpaceConfig},
    render::manifest::ThemeManifest,
};
use std::collections::{BTreeMap, HashMap};

pub(crate) async fn preload(state: &AppState) -> Result<PreloadedConfig, ApiError> {
    load_context(state, None).await
}

pub(crate) async fn load_context(
    state: &AppState,
    permit: Option<std::sync::Arc<PreviewPermit>>,
) -> Result<PreloadedConfig, ApiError> {
    let rows = sakka_db::spaces::list(&state.pool).await?;
    let covers: Vec<String> = rows.iter().filter_map(|row| row.cover.clone()).collect();
    let library_focal = crate::media_read::library_focals(&state.pool, &covers).await?;
    let metadata = sakka_db::page_drafts::context::load(&state.pool).await?;
    let category_rows = metadata.categories;
    let site_default = crate::site_themes::default_theme(&state.pool, &state.project_dir).await?;
    let assignments: HashMap<_, _> = sakka_db::theme_assignments::get_all(&state.pool)
        .await?
        .into_iter()
        .collect();
    let mut configs_by_theme: HashMap<String, Vec<(String, String, String)>> = HashMap::new();
    for (theme, scope, key, json) in metadata.theme_configs {
        configs_by_theme
            .entry(theme)
            .or_default()
            .push((scope, key, json));
    }
    let focal_by_id: HashMap<_, _> = metadata
        .cover_transforms
        .into_iter()
        .filter_map(|(id, json)| {
            serde_json::from_str::<serde_json::Value>(&json)
                .ok()
                .and_then(|v| {
                    v.get("focal")
                        .and_then(|f| f.as_str())
                        .map(|f| (id, f.to_string()))
                })
        })
        .collect();
    let post_inputs = std::sync::Arc::new(
        sakka_db::publications::posts::list_published_inputs(&state.pool, None).await?,
    );
    let refused_schedules = sakka_db::post_schedules::refused_schedules(&state.pool).await?;
    let themes_dir = state.project_dir.join("themes");
    // Theme manifests live on disk; parsing them must not block an async worker
    // while a debounced preview is waiting on the database and renderer.
    tokio::task::spawn_blocking(move || -> anyhow::Result<PreloadedConfig> {
        let _permit = permit;
        let mut structure_by_theme = HashMap::new();
        let mut card_defaults = HashMap::new();
        for entry in std::fs::read_dir(&themes_dir)?.flatten() {
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let theme = entry.file_name().to_string_lossy().to_string();
            let manifest = ThemeManifest::load(&entry.path()).ok().flatten();
            let mut structure = manifest
                .as_ref()
                .map(|m| m.structure_defaults())
                .unwrap_or_default();
            let mut card = manifest
                .as_ref()
                .and_then(|m| m.components.get("cards"))
                .and_then(|c| c.get("image_style"))
                .cloned();
            for (scope, key, json) in configs_by_theme.get(&theme).into_iter().flatten() {
                if scope == "default" && key == "structure" {
                    if let Ok(overrides) = serde_json::from_str::<BTreeMap<String, String>>(json) {
                        structure.extend(overrides);
                    }
                } else if scope == "component"
                    && key == "cards"
                    && let Ok(v) = serde_json::from_str::<serde_json::Value>(json)
                    && let Some(style) = v.get("image_style").and_then(|s| s.as_str())
                {
                    card = Some(style.into());
                }
            }
            if !structure.is_empty() {
                structure_by_theme.insert(theme.clone(), structure);
            }
            card_defaults.insert(theme, card);
        }
        let default = site_default;
        let spaces = rows
            .into_iter()
            .map(|row| {
                let cover = row.cover;
                let cover_focal = row
                    .cover_remix_id
                    .and_then(|id| focal_by_id.get(&id).cloned())
                    .or_else(|| {
                        cover
                            .as_ref()
                            .and_then(|cover| library_focal.get(cover).cloned())
                    });
                let theme = assignments
                    .get(&format!("space.{}", row.slug))
                    .cloned()
                    .unwrap_or_else(|| default.clone());
                let theme = if themes_dir.join(&theme).is_dir() {
                    theme
                } else {
                    default.clone()
                };
                let config = SpaceConfig {
                    name: row.name,
                    description: row.description,
                    theme: Some(theme.clone()),
                    space_type: row.space_type,
                    layout: row.layout,
                    sections: row
                        .sections_json
                        .and_then(|json| serde_json::from_str(&json).ok()),
                    cover,
                    cover_focal,
                    cover_video: row.cover_video,
                    theme_card_default: card_defaults.get(&theme).cloned().flatten(),
                    card_label: row.card_label,
                    accent_color: row.accent_color,
                    card_source: row.card_source,
                    card_animation: row.card_animation,
                    visibility: row.visibility,
                    default_visibility: row.default_visibility,
                    default_license: row.default_license,
                    backend_name: row.backend_name,
                };
                (row.slug, config)
            })
            .collect();
        let categories = category_rows
            .into_iter()
            .map(|row| {
                (
                    (row.space, row.slug),
                    CategoryConfig {
                        name: row.name,
                        description: row.description,
                        icon: row.icon,
                        color: row.color,
                    },
                )
            })
            .collect();
        Ok(PreloadedConfig {
            spaces,
            categories,
            structure_by_theme,
            refused_schedules,
            post_inputs: Some(post_inputs),
        })
    })
    .await
    .map_err(|e| ApiError::internal(format!("Preview context task failed: {e}")))?
    .map_err(Into::into)
}
