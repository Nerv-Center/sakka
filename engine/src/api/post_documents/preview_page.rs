//! Renders a draft through its space theme for the preview dialog; it never writes files or changes what is live.
use crate::{
    api::{
        auth::AuthUser,
        pages_handler::editor::{catalog, preview},
        post_documents::errors::AuthoringError,
        preview_handler::{section_preview_script_sources, store_section_preview_html},
    },
    mutation_store::ReadGate,
    serve::AppState,
};
use axum::http::StatusCode;
use sakka_content::{
    content::{
        graph::ContentGraph,
        published_inputs::{PostLocation, PublishedPostInput},
        source_envelope::SourceEnvelope,
        space_visibility::SpaceVisibility,
    },
    render::{pages, templates::TemplateEngine},
};
use std::sync::Arc;
use tokio::sync::OwnedSemaphorePermit;

pub(crate) async fn render_page(
    state: &Arc<AppState>,
    user: &AuthUser,
    sources: Arc<ReadGate>,
    location: PostLocation,
    post_id: String,
    envelope: SourceEnvelope,
    compiled: String,
    permit: OwnedSemaphorePermit,
) -> Result<String, AuthoringError> {
    let mut config = crate::site_config::load(&state.project_dir)
        .await
        .map_err(page_error)?;
    config.apply_overrides(
        &sakka_db::settings::get_site_overrides(&state.pool)
            .await
            .map_err(page_error)?,
    );
    config.nav_links = sakka_db::settings::get(&state.pool, sakka_db::settings::NAV_LINKS)
        .await
        .map_err(page_error)?
        .map(|json| serde_json::from_str(&json))
        .transpose()
        .map_err(page_error)?
        .unwrap_or_else(|| config.nav_links.clone());
    config.nav_pages = sakka_db::pages::list_full(&state.pool)
        .await
        .map_err(page_error)?
        .into_iter()
        .filter(|page| page.in_nav)
        .map(|page| sakka_content::config::NavLink {
            label: page.title,
            url: page.slug,
            icon: String::new(),
        })
        .collect();
    let snippets = catalog::load_snippets(&state.pool).await?;
    let sidebars = sakka_db::sidebars::list_published(&state.pool)
        .await
        .map_err(page_error)?;
    let portals = sakka_db::space_portals::list_published(&state.pool)
        .await
        .map_err(page_error)?;
    let owned = sakka_content::navigation::identity::OwnedSnapshots {
        portals: vec![],
        pages: sakka_db::space_pages::list_published(&state.pool)
            .await
            .map_err(page_error)?,
        navigation: sakka_db::space_navigation::list_published(&state.pool)
            .await
            .map_err(page_error)?,
        references: sakka_db::space_exports::references(&state.pool)
            .await
            .map_err(page_error)?,
    };
    let mut preloaded = preview::context::preload(state).await?;
    if let Some(space) = preloaded.spaces.get_mut(&location.space)
        && !space.visibility.is_readable_without_role()
    {
        space.visibility = SpaceVisibility::Unlisted;
    }
    let project = state.project_dir.clone();
    let capture = sources.clone();
    let (html, script_sources, theme, _permit) =
        tokio::task::spawn_blocking(move || -> Result<_, AuthoringError> {
            let _sources = capture;
            let mut overlay =
                Arc::unwrap_or_clone(preloaded.post_inputs.take().ok_or_else(page_failed)?);
            overlay
                .posts
                .retain(|post| post.post_id != post_id && post.location != location);
            overlay.suppressed.insert(location.clone());
            overlay.posts.push(
                PublishedPostInput::new(post_id, i64::MAX.to_string(), location.clone(), envelope)
                    .map_err(sakka_db::post_documents::DocumentError::from)?,
            );
            preloaded.post_inputs = Some(Arc::new(overlay));
            let mut graph =
                ContentGraph::load(&project.join("content"), config, false, Some(&preloaded))
                    .map_err(page_error)?;
            graph.set_portals(&portals).map_err(page_error)?;
            graph.set_owned_snapshots(owned).map_err(page_error)?;
            let id = graph
                .all_content()
                .into_iter()
                .find_map(|(id, sid, _)| {
                    let post = graph.content(id);
                    let (_, category) = graph.parent_category(id);
                    let space = graph.space(sid);
                    (space.slug == location.space
                        && category.slug == location.category
                        && post.slug == location.slug)
                        .then_some(id)
                })
                .ok_or_else(page_failed)?;
            let (_, space) = graph.parent_space_of_content(id);
            let theme = space
                .config
                .theme
                .as_deref()
                .unwrap_or_else(|| graph.config().theme())
                .to_owned();
            let engine = TemplateEngine::load_cached(&project.join("themes"), &theme)
                .and_then(|engine| {
                    engine.with_sidebars(Arc::new(pages::SharedSidebars::new(
                        sidebars,
                        snippets.clone(),
                        false,
                        true,
                    )?))
                })
                .map_err(page_error)?;
            graph.set_compiled_html(id, compiled);
            let mut html = pages::render_post_page(&engine, &graph, id).map_err(page_error)?;
            preview::append_site_snippets(&mut html, &snippets, false).map_err(page_error)?;
            if html.len() > 10 * 1024 * 1024 {
                return Err(AuthoringError::new(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "limit",
                    "Preview limit exceeded",
                ));
            }
            let script_sources = section_preview_script_sources(
                &graph.config().base_url,
                &theme,
                graph.config().theme(),
            )
            .map_err(page_error)?;
            Ok((html, script_sources, theme, permit))
        })
        .await
        .map_err(|_| page_failed())??;
    let token =
        store_section_preview_html(state, html, script_sources, &theme, user, sources).await?;
    Ok(format!("/api/preview/html/{token}"))
}

fn page_failed() -> AuthoringError {
    AuthoringError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "unavailable",
        "Preview page failed. Try again.",
    )
}

fn page_error(error: impl std::fmt::Display) -> AuthoringError {
    AuthoringError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "unavailable",
        error.to_string(),
    )
}
