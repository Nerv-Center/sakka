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

pub(crate) async fn render_page(
    state: &Arc<AppState>,
    user: &AuthUser,
    sources: Arc<ReadGate>,
    location: PostLocation,
    post_id: String,
    envelope: SourceEnvelope,
    compiled: String,
) -> Result<String, AuthoringError> {
    let permit = state
        .preview_semaphore
        .clone()
        .try_acquire_owned()
        .map_err(|_| {
            AuthoringError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "Preview server busy. Try again.",
            )
        })?;
    let mut config = crate::site_config::load(&state.project_dir)
        .await
        .map_err(crate::api::ApiError::from)?;
    config.apply_overrides(
        &sakka_db::settings::get_site_overrides(&state.pool)
            .await
            .map_err(crate::api::ApiError::from)?,
    );
    config.nav_links = sakka_db::settings::get(&state.pool, sakka_db::settings::NAV_LINKS)
        .await
        .map_err(crate::api::ApiError::from)?
        .map(|json| serde_json::from_str(&json))
        .transpose()
        .map_err(crate::api::ApiError::from)?
        .unwrap_or_else(|| config.nav_links.clone());
    config.nav_pages = sakka_db::pages::list_full(&state.pool)
        .await
        .map_err(crate::api::ApiError::from)?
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
        .map_err(crate::api::ApiError::from)?;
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
            let mut overlay = preloaded
                .post_inputs
                .as_deref()
                .ok_or_else(page_failed)?
                .clone();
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
                    .map_err(crate::api::ApiError::from)?;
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
                .ok_or_else(|| AuthoringError::invalid("Choose a category of this space"))?;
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
                .map_err(crate::api::ApiError::from)?;
            graph.set_compiled_html(id, compiled);
            let mut html =
                pages::render_post_page(&engine, &graph, id).map_err(crate::api::ApiError::from)?;
            preview::append_site_snippets(&mut html, &snippets, false)
                .map_err(crate::api::ApiError::from)?;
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
            .map_err(crate::api::ApiError::from)?;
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
