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
use sakka_content::{
    config::SiteConfig,
    page_document::{PageDraft, SnippetPlacement},
};
use serde::Deserialize;
use std::sync::Arc;
mod context;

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
    Json(body): Json<PreviewRequest>,
) -> Result<Json<StorePreviewResponse>, ApiError> {
    let previous = load(&state, &slug).await?;
    validate_draft(&state, &slug, &body.draft, Some(&previous.draft)).await?;
    if !state.preview_rate_limiter.check(user.id) {
        return Err(ApiError::too_many_requests());
    }
    let permit = state
        .preview_semaphore
        .clone()
        .try_acquire_owned()
        .map_err(|_| ApiError::service_unavailable("Preview server busy; try again"))?;
    let mut config = SiteConfig::load(&state.project_dir)?;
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
    let allow_js = config.security.allow_custom_js && body.test_scripts;
    let snippets = super::catalog::load_snippets(&state.pool).await?;
    let preloaded = context::preload(&state).await?;
    let project_dir = state.project_dir.clone();
    let (html, script_sources) =
        tokio::task::spawn_blocking(move || -> anyhow::Result<(String, Vec<String>)> {
            // Hold the shared CPU permit in the blocking closure until rendering
            // ends, even if the requesting browser disconnects.
            let _permit = permit;
            let themes_dir = project_dir.join("themes");
            let graph = sakka_content::content::graph::ContentGraph::load(
                &project_dir.join("content"),
                config,
                false,
                Some(&preloaded),
            )?;
            let theme = body
                .draft
                .document
                .theme
                .as_deref()
                .or_else(|| {
                    body.draft.document.space.as_ref().and_then(|slug| {
                        graph
                            .spaces()
                            .into_iter()
                            .find(|(_, space)| space.slug == *slug)
                            .and_then(|(_, space)| space.config.theme.as_deref())
                    })
                })
                .unwrap_or_else(|| graph.config().theme());
            let templates =
                sakka_content::render::templates::TemplateEngine::load_cached(&themes_dir, theme)?;
            let script_sources = crate::api::preview_handler::section_preview_script_sources(
                &graph.config().base_url,
                theme,
                graph.config().theme(),
            )?;
            let html = sakka_content::render::pages::render_section_page(
                &templates,
                &graph,
                &themes_dir,
                &body.draft.title,
                &slug,
                &body.draft.document,
                &snippets,
                allow_js,
                true,
            )?;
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
            let mut html = html;
            let end = html.rfind("</body>").unwrap_or(html.len());
            html.insert_str(end, &additions);
            let html = sakka_content::render::pages::page_editor_preview(&html, allow_js);
            if html.len() > 10 * 1024 * 1024 {
                anyhow::bail!("Preview exceeds 10 MiB");
            }
            Ok((html, script_sources))
        })
        .await
        .map_err(|e| ApiError::internal(format!("Preview task failed: {e}")))??;
    let token =
        crate::api::preview_handler::store_section_preview_html(&state, html, script_sources).await;
    Ok(Json(StorePreviewResponse { token }))
}
