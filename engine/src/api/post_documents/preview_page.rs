//! Renders a draft through its space theme for the preview dialog; it never writes files or changes what is live.
use crate::{
    api::{
        auth::AuthUser,
        pages_handler::editor::{catalog, preview},
        post_documents::errors::AuthoringError,
        preview_handler::{section_preview_script_sources, store_section_preview_html},
    },
    mutation_store::ReadGate,
    serve::{AppState, PreviewPermit},
};
use anyhow::{Context, anyhow, ensure};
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

/// Refuse a page preview of a post the site build leaves out because a part of
/// its stored address breaks the identifier rule: its page cannot be built.
pub(crate) fn check_location(location: &PostLocation) -> Result<(), AuthoringError> {
    sakka_content::identifier::check_address(&location.space, &location.category, &location.slug)
        .map_err(|error| {
            AuthoringError::invalid(format!(
                "{error}. Move the post to a new address to preview it."
            ))
        })
}

pub(crate) async fn render_page(
    state: &Arc<AppState>,
    user: &AuthUser,
    sources: Arc<ReadGate>,
    location: PostLocation,
    post_id: String,
    envelope: SourceEnvelope,
    compiled: String,
    permit: Arc<PreviewPermit>,
) -> anyhow::Result<String> {
    let mut config = crate::site_config::load(&state.project_dir).await?;
    config.apply_overrides(&sakka_db::settings::get_site_overrides(&state.pool).await?);
    config.nav_links = sakka_db::settings::get(&state.pool, sakka_db::settings::NAV_LINKS)
        .await?
        .map(|json| serde_json::from_str(&json))
        .transpose()?
        .unwrap_or_else(|| config.nav_links.clone());
    config.nav_pages = sakka_db::pages::list_full(&state.pool)
        .await?
        .into_iter()
        .filter(|page| page.in_nav)
        .map(|page| sakka_content::config::NavLink {
            label: page.title,
            url: page.slug,
            icon: String::new(),
        })
        .collect();
    let snippets = catalog::load_snippets(&state.pool)
        .await
        .map_err(|error| anyhow!(error.1))
        .context("Load preview site snippets")?;
    let sidebars = sakka_db::sidebars::list_published(&state.pool).await?;
    let portals = sakka_db::space_portals::list_published(&state.pool).await?;
    let owned = sakka_content::navigation::identity::OwnedSnapshots {
        portals: vec![],
        pages: sakka_db::space_pages::list_published(&state.pool).await?,
        navigation: sakka_db::space_navigation::list_published(&state.pool).await?,
        references: sakka_db::space_exports::references(&state.pool).await?,
    };
    let mut preloaded = preview::context::load_context(state, Some(Arc::clone(&permit)))
        .await
        .map_err(|error| anyhow!(error.1))
        .context("Load preview content context")?;
    if let Some(space) = preloaded.spaces.get_mut(&location.space)
        && !space.visibility.is_readable_without_role()
    {
        space.visibility = SpaceVisibility::Unlisted;
    }
    let project = state.project_dir.clone();
    let capture = sources.clone();
    let (html, script_sources, theme, permit) =
        tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
            let _sources = capture;
            let mut overlay = Arc::unwrap_or_clone(
                preloaded
                    .post_inputs
                    .take()
                    .context("Preview published inputs are unavailable")?,
            );
            overlay
                .posts
                .retain(|post| post.post_id != post_id && post.location != location);
            overlay.suppressed.insert(location.clone());
            overlay.posts.push(PublishedPostInput::new(
                post_id,
                i64::MAX.to_string(),
                location.clone(),
                envelope,
            )?);
            preloaded.post_inputs = Some(Arc::new(overlay));
            let mut graph =
                ContentGraph::load(&project.join("content"), config, false, Some(&preloaded))?;
            graph.set_portals(&portals)?;
            graph.set_owned_snapshots(owned)?;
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
                .context("Preview post not found in the content graph")?;
            let (_, space) = graph.parent_space_of_content(id);
            let theme = space
                .config
                .theme
                .as_deref()
                .unwrap_or_else(|| graph.config().theme())
                .to_owned();
            let engine = TemplateEngine::load_cached(&project.join("themes"), &theme).and_then(
                |engine| {
                    engine.with_sidebars(Arc::new(pages::SharedSidebars::new(
                        sidebars,
                        snippets.clone(),
                        false,
                        true,
                    )?))
                },
            )?;
            graph.set_compiled_html(id, compiled);
            let mut html = pages::render_post_page(&engine, &graph, id)?;
            preview::append_site_snippets(&mut html, &snippets, false)?;
            ensure!(
                html.len() <= 10 * 1024 * 1024,
                "Preview page exceeds 10 MiB"
            );
            let script_sources = section_preview_script_sources(
                &graph.config().base_url,
                &theme,
                graph.config().theme(),
            )?;
            Ok((html, script_sources, theme, permit))
        })
        .await
        .context("Preview page render task failed")??;
    let token =
        store_section_preview_html(state, html, script_sources, &theme, user, sources, permit)
            .await
            .map_err(|error| anyhow!(error.1))
            .context("Store preview page")?;
    Ok(format!("/api/preview/html/{token}"))
}
