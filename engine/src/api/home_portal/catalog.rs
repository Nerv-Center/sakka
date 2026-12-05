//! Authoring choices for the home Portal, from the public pool the home
//! renders from: listed spaces and public posts only. Script source is only
//! sent to instance administrators allowed to attach scripts.
use super::*;
use crate::api::{
    access,
    pages_handler::editor::{
        catalog::{self as shared, PageEditorCatalog},
        preview::context,
    },
    space_portals::catalog::{Choices, PortalCatalog, choices, script_snippets},
};
use sakka_content::{content::graph::ContentGraph, render::pages::home_collection_posts};
use std::collections::BTreeMap;

pub(super) async fn catalog(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<PortalCatalog>, ApiError> {
    let mut config = crate::site_config::load(&state.project_dir).await?;
    config.apply_overrides(&sakka_db::settings::get_site_overrides(&state.pool).await?);
    let allow_js = access::is_system_admin(&user) && config.security.allow_custom_js;
    let snippets = script_snippets(&state, allow_js).await?;
    // The homepage theme the build renders with, after the missing-folder
    // fallback.
    let theme = crate::site_themes::resolve(&state.pool, &state.project_dir)
        .await?
        .homepage;
    let preloaded = context::preload(&state).await?;
    let project = state.project_dir.clone();
    let types = shared::section_types();
    tokio::task::spawn_blocking(move || -> Result<Json<PortalCatalog>, ApiError> {
        let graph = ContentGraph::load(&project.join("content"), config, false, Some(&preloaded))?;
        let Choices {
            spaces,
            categories,
            bylines,
            posts,
        } = choices(&graph, None, home_collection_posts(&graph));
        let mut styles = BTreeMap::new();
        styles.insert(
            theme.clone(),
            shared::section_styles(&project.join("themes"), &theme)?,
        );
        Ok(Json(PortalCatalog {
            catalog: PageEditorCatalog {
                types,
                themes: vec![],
                spaces,
                categories,
                bylines,
                snippets,
                allow_custom_js: allow_js,
                styles,
            },
            posts,
            theme,
            name: graph.config().title.clone(),
        }))
    })
    .await
    .map_err(|e| ApiError::internal(format!("Home Portal catalog failed: {e}")))?
}
