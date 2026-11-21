//! Scoped authoring choices projected from the same public pool as rendering.
//! Drafts and foreign private spaces are not disclosed. Script source is only
//! available to instance administrators already allowed to edit snippets.
use super::*;
use crate::api::{
    pages_handler::editor::{
        catalog::{self as shared, BylineChoice, CatalogChoice, CategoryChoice, PageEditorCatalog},
        preview::context,
    },
    posts::{PostEntry, post_info},
};
use sakka_content::{content::graph::ContentGraph, render::pages::portal_collection_posts};
use std::collections::{BTreeMap, BTreeSet};

#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct PortalCatalog {
    #[serde(flatten)]
    pub catalog: PageEditorCatalog,
    pub posts: Vec<PostEntry>,
    pub theme: String,
    pub name: String,
}

pub(crate) async fn catalog(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<PortalCatalog>, ApiError> {
    let row = authorize(&state, &user, &space).await?;
    let mut config = crate::site_config::load(&state.project_dir).await?;
    config.apply_overrides(&sakka_db::settings::get_site_overrides(&state.pool).await?);
    let allow_js = access::is_system_admin(&user) && config.security.allow_custom_js;
    let snippets = if allow_js {
        shared::load_snippets(&state.pool)
            .await?
            .into_iter()
            .filter(|s| {
                s.placement == sakka_content::page_document::SnippetPlacement::Pages
                    && s.snippet_type == "js"
            })
            .collect()
    } else {
        vec![]
    };
    let mut preloaded = context::preload(&state).await?;
    if let Some(owner) = preloaded.spaces.get_mut(&space)
        && !owner.visibility.is_readable_without_role()
    {
        owner.visibility = sakka_content::content::space_visibility::SpaceVisibility::Unlisted;
    }
    let project = state.project_dir.clone();
    let mut types = shared::section_types();
    for field in types
        .iter_mut()
        .filter(|t| t.name == "posts")
        .flat_map(|t| &mut t.fields)
    {
        if field.name == "allocation" {
            field.default = Some(serde_json::json!("remaining"));
        }
    }
    tokio::task::spawn_blocking(move || -> Result<Json<PortalCatalog>, ApiError> {
        let graph = ContentGraph::load(&project.join("content"), config, false, Some(&preloaded))?;
        let (owner, data) = graph
            .spaces()
            .into_iter()
            .find(|(_, s)| s.slug == space)
            .ok_or_else(|| ApiError::not_found("Portal space not found"))?;
        let theme = data
            .config
            .theme
            .clone()
            .unwrap_or_else(|| graph.config().theme().into());
        let spaces = graph
            .spaces()
            .into_iter()
            .filter(|(_, s)| s.config.visibility.is_listed() || s.slug == space)
            .map(|(_, s)| CatalogChoice {
                slug: s.slug.clone(),
                name: s.config.name.clone(),
            })
            .collect::<Vec<_>>();
        let categories = graph
            .spaces()
            .into_iter()
            .filter(|(_, s)| s.config.visibility.is_listed() || s.slug == space)
            .flat_map(|(id, s)| {
                graph
                    .categories_of(id)
                    .into_iter()
                    .map(move |(_, c)| CategoryChoice {
                        space: s.slug.clone(),
                        slug: c.slug.clone(),
                        name: c.config.name.clone(),
                    })
            })
            .collect();
        let ids = portal_collection_posts(&graph, owner);
        let bylines = ids
            .iter()
            .filter_map(|id| {
                graph
                    .content(*id)
                    .frontmatter
                    .byline
                    .clone()
                    .map(|byline| (graph.parent_space_of_content(*id).1.slug.clone(), byline))
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|(space, name)| BylineChoice { space, name })
            .collect();
        let posts = ids
            .into_iter()
            .map(|id| {
                let content = graph.content(id);
                PostEntry {
                    status: Some(sakka_db::post_documents::file_status(
                        content.frontmatter.draft,
                        content.frontmatter.publish_at.as_deref(),
                        sakka_content::dates::now_seconds(),
                    )),
                    info: post_info(content.slug.clone(), &content.frontmatter),
                    space: graph.parent_space_of_content(id).1.slug.clone(),
                    category: graph.parent_category(id).1.slug.clone(),
                }
            })
            .collect();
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
            name: row.name,
        }))
    })
    .await
    .map_err(|e| ApiError::internal(format!("Portal catalog failed: {e}")))?
}
