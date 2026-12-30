//! Isolated previews compose a sidebar draft with a real assigned public route.
//! Route selection is constrained to assignments; no arbitrary filesystem paths
//! or remote requests are accepted, and ordinary previews disable snippets.

use super::*;
use crate::api::pages_handler::editor;
use crate::api::{auth::AuthUser, preview_handler::StorePreviewResponse};
use crate::compiler_process::{
    CompileError, CompileRequest,
    sources::load_modules,
    supervisor::{self, CancelOnDrop, CancelSignal},
};
use axum::Extension;
use sakka_content::{
    compiler::typst_compiler::default_spoiler_labels_json,
    content::graph::ContentGraph,
    render::{pages, templates::TemplateEngine},
};

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SidebarPreviewRoute {
    Page { slug: String },
    Archive { slug: String },
    Article { path: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewRequest {
    pub draft: SidebarDraft,
    pub route: SidebarPreviewRoute,
    #[serde(default)]
    pub test_scripts: bool,
}

/// Why the public route a preview names cannot be shown with the draft.
#[derive(Debug)]
struct RouteRefused(&'static str);

impl std::fmt::Display for RouteRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for RouteRefused {}

pub async fn preview(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    Extension(user): Extension<AuthUser>,
    headers: axum::http::HeaderMap,
    Json(body): Json<PreviewRequest>,
) -> Result<Json<StorePreviewResponse>, ApiError> {
    let (user, sources) = crate::api::mutation::read_for_request(&state, user, &headers).await?;
    crate::api::require_admin(&user)?;
    let previous = load(&state, &slug).await?;
    validate(&state, &slug, &body.draft, Some(&previous.draft)).await?;
    if !state.preview_rate_limiter.check(user.id) {
        return Err(ApiError::too_many_requests());
    }
    let permit = state
        .preview_slots
        .try_acquire(user.id)
        .ok_or_else(|| ApiError::service_unavailable("Preview server busy; try again"))?;
    let mut config = crate::site_config::load(&state.project_dir).await?;
    config.apply_overrides(&sakka_db::settings::get_site_overrides(&state.pool).await?);
    config.nav_links = sakka_db::settings::get(&state.pool, sakka_db::settings::NAV_LINKS)
        .await?
        .map(|j| serde_json::from_str(&j))
        .transpose()?
        .unwrap_or_default();
    let pages = sakka_db::pages::list_full(&state.pool).await?;
    config.nav_pages = pages
        .iter()
        .filter(|p| p.in_nav)
        .map(|p| sakka_content::config::NavLink {
            label: p.title.clone(),
            url: p.slug.clone(),
            icon: String::new(),
        })
        .collect();
    let allow_js = config.security.allow_custom_js && body.test_scripts;
    let snippets = editor::catalog::load_snippets(&state.pool).await?;
    let mut snapshots = sakka_db::sidebars::list_published(&state.pool).await?;
    // The current draft may release an old assignment in preview. It may not
    // borrow a target reserved by another published sidebar.
    snapshots.retain(|s| s.slug != slug);
    let targets = body.draft.targets.clone();
    let root_id = format!("sidebar-{slug}");
    snapshots.push(sakka_content::sidebar_document::SidebarSnapshot {
        slug,
        draft: body.draft,
    });
    let registry = Arc::new(
        crate::builder::shared_sidebars(
            snapshots,
            snippets.clone(),
            allow_js,
            true,
            Some(Arc::clone(&permit)),
        )
        .await
        .map_err(ApiError::bad_request)?,
    );
    let preloaded =
        editor::preview::context::load_context(&state, Some(Arc::clone(&permit))).await?;
    let project = state.project_dir.clone();
    let cancel = CancelSignal::default();
    let _cancel_on_disconnect = CancelOnDrop(cancel.clone());
    let capture = sources.clone();
    let render_permit = Arc::clone(&permit);
    let (render, script_sources, theme) =
        tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
            let _sources = capture;
            let _permit = render_permit;
            let mut graph =
                ContentGraph::load(&project.join("content"), config, false, Some(&preloaded))?;
            let themes_dir = project.join("themes");
            let base_url = graph.config().base_url.clone();
            let default_theme = graph.config().theme().to_owned();
            type Render = Box<dyn FnOnce() -> anyhow::Result<String> + Send>;
            let (render, theme): (Render, String) = match body.route {
                SidebarPreviewRoute::Page { slug } => {
                    anyhow::ensure!(
                        targets.contains(&SidebarTarget::Page { slug: slug.clone() }),
                        RouteRefused("Choose an assigned page")
                    );
                    let page = pages
                        .iter()
                        .find(|p| p.slug == slug && p.mode == "sections")
                        .ok_or_else(|| RouteRefused("Public page not found"))?;
                    let document: PageDocument = serde_json::from_str(&page.body)?;
                    let theme = document
                        .theme
                        .as_deref()
                        .or_else(|| {
                            document.space.as_deref().and_then(|slug| {
                                graph
                                    .spaces()
                                    .into_iter()
                                    .find(|(_, s)| s.slug == slug)
                                    .and_then(|(_, s)| s.config.theme.as_deref())
                            })
                        })
                        .unwrap_or_else(|| graph.config().theme())
                        .to_string();
                    let engine = TemplateEngine::load_cached(&themes_dir, &theme)?
                        .with_sidebars(registry)?;
                    let html = pages::render_section_page(
                        &engine,
                        &graph,
                        &themes_dir,
                        &page.title,
                        &slug,
                        &document,
                        &snippets,
                        allow_js,
                        true,
                    )?;
                    (Box::new(move || Ok(html)), theme)
                }
                SidebarPreviewRoute::Archive { slug } => {
                    anyhow::ensure!(
                        targets.contains(&SidebarTarget::Space { slug: slug.clone() }),
                        RouteRefused("Choose an assigned space")
                    );
                    let (id, space) = graph
                        .public_spaces()
                        .into_iter()
                        .find(|(_, s)| s.slug == slug)
                        .ok_or_else(|| RouteRefused("Public space not found"))?;
                    let theme = space
                        .config
                        .theme
                        .as_deref()
                        .unwrap_or_else(|| graph.config().theme())
                        .to_string();
                    let engine = TemplateEngine::load_cached(&themes_dir, &theme)?
                        .with_sidebars(registry)?;
                    let html = pages::render_space_index(&engine, &graph, &themes_dir, id)?;
                    (Box::new(move || Ok(html)), theme)
                }
                SidebarPreviewRoute::Article { path } => {
                    let id = graph
                        .all_content()
                        .into_iter()
                        .find_map(|(id, sid, _)| {
                            let data = graph.content(id);
                            let (_, category) = graph.parent_category(id);
                            let space = graph.space(sid);
                            (space.config.visibility.is_listed()
                                && data.frontmatter.visibility.is_listed()
                                && !data.frontmatter.draft
                                && format!("{}/{}/{}", space.slug, category.slug, data.slug)
                                    == path)
                                .then_some(id)
                        })
                        .ok_or_else(|| RouteRefused("Public article not found"))?;
                    let (_, space) = graph.parent_space_of_content(id);
                    anyhow::ensure!(
                        targets.contains(&SidebarTarget::Space {
                            slug: space.slug.clone()
                        }),
                        RouteRefused("Choose an article from an assigned space")
                    );
                    let theme = space
                        .config
                        .theme
                        .as_deref()
                        .unwrap_or_else(|| graph.config().theme())
                        .to_string();
                    let media = space
                        .config
                        .backend_name
                        .as_deref()
                        .map(|name| graph.config().media.backend_base_url(name))
                        .unwrap_or_else(|| graph.config().media.base_url());
                    let source = &graph.content(id).typst_body;
                    let request = CompileRequest {
                        data: vec![],
                        body: source.clone(),
                        modules: load_modules(&project, source.len())?,
                        spoiler_labels_json: default_spoiler_labels_json(),
                        media_base: media,
                    };
                    let engine = TemplateEngine::load_cached(&themes_dir, &theme)?
                        .with_sidebars(registry)?;
                    let render = Box::new(move || {
                        let compiler = supervisor::shared();
                        let compiled =
                            compiler.compile_reserved(compiler.try_reserve()?, request, cancel)?;
                        graph.set_compiled_html(id, compiled);
                        pages::render_post_page(&engine, &graph, id)
                    });
                    (render, theme)
                }
            };
            let script_sources = crate::api::preview_handler::section_preview_script_sources(
                &base_url,
                &theme,
                &default_theme,
            )?;
            let render = move || {
                let mut html = render()?;
                editor::preview::append_site_snippets(&mut html, &snippets, allow_js)?;
                let html = pages::document_editor_preview(&html, allow_js, &root_id);
                anyhow::ensure!(html.len() <= 10 * 1024 * 1024, "Preview exceeds 10 MiB");
                Ok(html)
            };
            Ok((render, script_sources, theme))
        })
        .await
        .map_err(|e| ApiError::internal(format!("Preview task failed: {e}")))?
        .map_err(|error| match error.downcast::<CompileError>() {
            Ok(error) => crate::api::build_handler::compiler_error(error),
            Err(error) => match error.downcast::<RouteRefused>() {
                Ok(refused) => ApiError::bad_request(refused),
                Err(error) => ApiError::from(error),
            },
        })?;
    let token = crate::api::preview_handler::store_section_preview_render(
        &state,
        render,
        script_sources,
        &theme,
        &user,
        sources,
        permit,
    )
    .await?;
    Ok(Json(StorePreviewResponse { token }))
}
