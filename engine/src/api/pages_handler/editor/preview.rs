//! Render unsaved drafts through the visitor renderer with live DB metadata.
//! Ordinary previews cannot execute administrator snippets.

use super::{load, validate_draft};
use crate::{
    api::{ApiError, auth::AuthUser, preview_handler::StorePreviewResponse},
    serve::AppState,
};
use axum::{
    Extension, Json,
    extract::{Path, State},
};
use sakka_content::page_document::{PageDraft, SnippetPlacement};
use serde::Deserialize;
use std::sync::Arc;
pub(crate) mod context;

#[derive(Deserialize)]
pub struct PreviewRequest {
    pub draft: PageDraft,
    #[serde(default)]
    pub test_scripts: bool,
}

pub async fn preview(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    Extension(user): Extension<AuthUser>,
    headers: axum::http::HeaderMap,
    Json(body): Json<PreviewRequest>,
) -> Result<Json<StorePreviewResponse>, ApiError> {
    let (user, sources) = crate::api::mutation::read_for_request(&state, user, &headers).await?;
    crate::api::operator_access::require(&state.pool, &user).await?;
    let previous = load(&state, &slug).await?;
    validate_draft(&state, &slug, &body.draft, Some(&previous.draft)).await?;
    render_owned(
        state,
        user,
        sources,
        PreviewOwner::Page {
            title: body.draft.title,
            slug,
        },
        body.draft.document,
        body.test_scripts,
    )
    .await
}

pub(crate) enum PreviewOwner {
    Page {
        title: String,
        slug: String,
    },
    Space {
        slug: String,
    },
    SpacePage {
        snapshot: sakka_content::space_page::SpacePageSnapshot,
    },
    Navigation {
        snapshot: sakka_content::navigation::NavigationSnapshot,
    },
    /// The instance home Portal.
    Home,
}
impl PreviewOwner {
    fn space(&self) -> Option<&str> {
        match self {
            Self::Space { slug } => Some(slug),
            Self::SpacePage { snapshot } => Some(&snapshot.space),
            Self::Navigation { snapshot } => Some(&snapshot.space),
            Self::Page { .. } | Self::Home => None,
        }
    }
}

/// One isolated preview pipeline for authored pages and space indexes.
pub(crate) async fn render_owned(
    state: Arc<AppState>,
    user: AuthUser,
    sources: Arc<crate::mutation_store::ReadGate>,
    owner: PreviewOwner,
    document: sakka_content::page_document::PageDocument,
    test_scripts: bool,
) -> Result<Json<StorePreviewResponse>, ApiError> {
    if !state.preview_rate_limiter.check(user.id) {
        return Err(ApiError::too_many_requests());
    }
    let permit = state
        .preview_slots
        .try_acquire(user.id)
        .ok_or_else(|| ApiError::service_unavailable("Preview server busy; try again"))?;
    let mut config = crate::site_config::load(&state.project_dir).await?;
    let overrides = sakka_db::settings::get_site_overrides(&state.pool).await?;
    config.apply_overrides(&overrides);
    config.nav_links = sakka_db::settings::get(&state.pool, sakka_db::settings::NAV_LINKS)
        .await?
        .map(|json| serde_json::from_str(&json))
        .transpose()?
        .unwrap_or_else(|| config.nav_links.clone());
    config.nav_pages = sakka_db::pages::list_full(&state.pool)
        .await?
        .into_iter()
        .filter(|p| p.in_nav)
        .map(|p| sakka_content::config::NavLink {
            label: p.title,
            url: p.slug,
            icon: String::new(),
        })
        .collect();
    // The build renders the home in the site theme when the homepage
    // theme's folder is missing; the home preview does the same.
    if matches!(&owner, PreviewOwner::Home)
        && !crate::site_themes::theme_exists(&state.project_dir.join("themes"), config.home_theme())
            .await
    {
        config.homepage_theme = None;
    }
    let allow_js = config.security.allow_custom_js && test_scripts;
    let snippets = super::catalog::load_snippets(&state.pool).await?;
    let shared_sidebars = crate::builder::shared_sidebars(
        sakka_db::sidebars::list_published(&state.pool).await?,
        snippets.clone(),
        allow_js,
        true,
        Some(Arc::clone(&permit)),
    )
    .await?;
    let mut preloaded = context::load_context(&state, Some(Arc::clone(&permit))).await?;
    // Private owner previews can contain its public articles, but never make
    // that space discoverable to another owner's collections.
    if let Some(slug) = owner.space()
        && let Some(space) = preloaded.spaces.get_mut(slug)
        && !space.visibility.is_readable_without_role()
    {
        space.visibility = sakka_content::content::space_visibility::SpaceVisibility::Unlisted;
    }
    let mut portals = sakka_db::space_portals::list_published(&state.pool).await?;
    let mut owned = sakka_content::navigation::identity::OwnedSnapshots {
        portals: vec![],
        pages: sakka_db::space_pages::list_published(&state.pool).await?,
        navigation: sakka_db::space_navigation::list_published(&state.pool).await?,
        references: sakka_db::space_exports::references(&state.pool).await?,
    };
    match &owner {
        PreviewOwner::SpacePage { snapshot } => {
            owned.pages.retain(|p| p.key != snapshot.key);
            owned.pages.push(snapshot.clone());
        }
        PreviewOwner::Navigation { snapshot } => {
            owned.navigation.retain(|n| n.space != snapshot.space);
            owned.navigation.push(snapshot.clone());
        }
        PreviewOwner::Space { slug } => {
            portals.retain(|p| p.space != *slug);
            portals.push(sakka_content::space_portal::PortalSnapshot {
                space: slug.clone(),
                revision: 1,
                draft: sakka_content::space_portal::SpacePortalDraft {
                    document: document.clone(),
                },
            });
        }
        _ => {}
    }
    for page in &owned.pages {
        if let Some(reference) = owned.references.iter_mut().find(|r| r.key == page.key) {
            reference.slug = page.draft.slug.clone();
        }
    }
    let project_dir = state.project_dir.clone();
    let capture = sources.clone();
    let render_permit = Arc::clone(&permit);
    let (html, script_sources, theme) =
        tokio::task::spawn_blocking(move || -> anyhow::Result<(String, Vec<String>, String)> {
            // Hold the shared CPU permit in the blocking closure until rendering
            // ends, even if the requesting browser disconnects.
            let _permit = render_permit;
            let _sources = capture;
            let themes_dir = project_dir.join("themes");
            let mut graph = sakka_content::content::graph::ContentGraph::load(
                &project_dir.join("content"),
                config,
                false,
                Some(&preloaded),
            )?;
            graph.set_portals(&portals)?;
            graph.set_owned_snapshots(owned)?;
            let owner_space = owner.space().or(document.space.as_deref());
            let theme = document
                .theme
                .as_deref()
                .or_else(|| {
                    owner_space.and_then(|slug| {
                        graph
                            .spaces()
                            .into_iter()
                            .find(|(_, space)| space.slug == slug)
                            .and_then(|(_, space)| space.config.theme.as_deref())
                    })
                })
                .unwrap_or_else(|| {
                    if matches!(&owner, PreviewOwner::Home) {
                        graph.config().home_theme()
                    } else {
                        graph.config().theme()
                    }
                });
            let templates =
                sakka_content::render::templates::TemplateEngine::load_cached(&themes_dir, theme)?;
            let templates = templates.with_sidebars(Arc::new(shared_sidebars))?;
            let script_sources = crate::api::preview_handler::section_preview_script_sources(
                &graph.config().base_url,
                theme,
                graph.config().theme(),
            )?;
            let (html, root) = match owner {
                PreviewOwner::Page { title, slug } => (
                    sakka_content::render::pages::render_section_page(
                        &templates,
                        &graph,
                        &themes_dir,
                        &title,
                        &slug,
                        &document,
                        &snippets,
                        allow_js,
                        true,
                    )?,
                    format!("page-{slug}"),
                ),
                PreviewOwner::Space { slug } => {
                    let space = graph
                        .spaces()
                        .into_iter()
                        .find(|(_, s)| s.slug == slug)
                        .map(|(id, _)| id)
                        .ok_or_else(|| anyhow::anyhow!("Portal space not found"))?;
                    (
                        sakka_content::render::pages::SectionPageRenderer::for_portal(
                            &templates,
                            &graph,
                            &themes_dir,
                            space,
                            &document,
                            &snippets,
                            allow_js,
                            true,
                        )?
                        .render(1)?,
                        format!("portal-{slug}"),
                    )
                }
                PreviewOwner::Navigation { snapshot } => {
                    let space = graph
                        .spaces()
                        .into_iter()
                        .find(|(_, s)| s.slug == snapshot.space)
                        .map(|(id, _)| id)
                        .ok_or_else(|| anyhow::anyhow!("Space not found"))?;
                    (
                        sakka_content::render::pages::SectionPageRenderer::for_portal(
                            &templates,
                            &graph,
                            &themes_dir,
                            space,
                            &document,
                            &snippets,
                            allow_js,
                            true,
                        )?
                        .render(1)?,
                        format!("portal-{}", snapshot.space),
                    )
                }
                PreviewOwner::SpacePage { snapshot } => {
                    let space = graph
                        .spaces()
                        .into_iter()
                        .find(|(_, s)| s.slug == snapshot.space)
                        .map(|(id, _)| id)
                        .ok_or_else(|| anyhow::anyhow!("Page owner not found"))?;
                    (
                        sakka_content::render::pages::SectionPageRenderer::for_space_page(
                            &templates,
                            &graph,
                            &themes_dir,
                            space,
                            &snapshot,
                            &snippets,
                            allow_js,
                            true,
                        )?
                        .render(1)?,
                        format!("owned-{}", snapshot.key.as_str()),
                    )
                }
                PreviewOwner::Home => (
                    sakka_content::render::pages::SectionPageRenderer::for_home(
                        &templates,
                        &graph,
                        &themes_dir,
                        &document,
                        &snippets,
                        allow_js,
                        true,
                    )?
                    .render(1)?,
                    "home-portal".to_owned(),
                ),
            };
            let mut html = html;
            append_site_snippets(&mut html, &snippets, allow_js)?;
            let html =
                sakka_content::render::pages::document_editor_preview(&html, allow_js, &root);
            if html.len() > 10 * 1024 * 1024 {
                anyhow::bail!("Preview exceeds 10 MiB");
            }
            Ok((html, script_sources, theme.to_owned()))
        })
        .await
        .map_err(|e| ApiError::internal(format!("Preview task failed: {e}")))??;
    let token = crate::api::preview_handler::store_section_preview_html(
        &state,
        html,
        script_sources,
        &theme,
        &user,
        sources,
        permit,
    )
    .await?;
    Ok(Json(StorePreviewResponse { token }))
}

/// Site-wide CSS and explicitly enabled script testing match the page preview.
pub(crate) fn append_site_snippets(
    html: &mut String,
    snippets: &[sakka_content::page_document::ManagedSnippet],
    allow_js: bool,
) -> anyhow::Result<()> {
    let mut additions = String::new();
    let mut site_snippets: Vec<_> = snippets
        .iter()
        .filter(|s| s.enabled && s.placement == SnippetPlacement::Site)
        .collect();
    site_snippets.sort_by_key(|s| s.sort_order);
    for snippet in site_snippets {
        if snippet.snippet_type == "css" {
            // Escape '<' in inline CSS so a stylesheet cannot close the
            // style element and create executable HTML in ordinary preview.
            additions.push_str(&format!(
                "<style>{}</style>",
                snippet.code.replace('<', "\\3c ")
            ));
        } else if snippet.snippet_type == "js" && allow_js {
            if snippet.code.to_ascii_lowercase().contains("</script") {
                anyhow::bail!("Script '{}' contains a closing script tag", snippet.name);
            }
            additions.push_str(&format!(
                "<script data-sakka-preview-script>\n{}\n</script>",
                snippet.code
            ));
        }
    }
    let end = html.rfind("</body>").unwrap_or(html.len());
    html.insert_str(end, &additions);
    Ok(())
}
