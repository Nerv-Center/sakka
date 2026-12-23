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
use sakka_content::{
    content::graph::{ContentGraph, ContentId},
    page_document::{ManagedSnippet, SnippetPlacement},
    render::pages::portal_collection_posts,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct PortalCatalog {
    #[serde(flatten)]
    pub catalog: PageEditorCatalog,
    pub posts: Vec<PostEntry>,
    pub theme: String,
    pub name: String,
}

/// The page scripts a Portal editor may attach: none unless `allow_js`.
pub(crate) async fn script_snippets(
    state: &AppState,
    allow_js: bool,
) -> Result<Vec<ManagedSnippet>, ApiError> {
    if !allow_js {
        return Ok(vec![]);
    }
    Ok(shared::load_snippets(&state.pool)
        .await?
        .into_iter()
        .filter(|s| s.placement == SnippetPlacement::Pages && s.snippet_type == "js")
        .collect())
}

/// The spaces, categories, bylines and posts a Portal may pick from.
pub(crate) struct Choices {
    pub(crate) spaces: Vec<CatalogChoice>,
    pub(crate) categories: Vec<CategoryChoice>,
    pub(crate) bylines: Vec<BylineChoice>,
    pub(crate) posts: Vec<PostEntry>,
}

/// Listed spaces, plus the space `owner` names, with their categories; the
/// bylines and entries of the posts in `ids`.
pub(crate) fn choices(graph: &ContentGraph, owner: Option<&str>, ids: Vec<ContentId>) -> Choices {
    let spaces = graph
        .spaces()
        .into_iter()
        .filter(|(_, s)| s.config.visibility.is_listed() || owner == Some(s.slug.as_str()))
        .map(|(_, s)| CatalogChoice {
            slug: s.slug.clone(),
            name: s.config.name.clone(),
        })
        .collect::<Vec<_>>();
    let categories = graph
        .spaces()
        .into_iter()
        .filter(|(_, s)| s.config.visibility.is_listed() || owner == Some(s.slug.as_str()))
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
                    // The graph leaves out a post whose time does not publish it.
                    false,
                    sakka_content::dates::now_seconds(),
                )),
                info: post_info(content.slug.clone(), &content.frontmatter),
                space: graph.parent_space_of_content(id).1.slug.clone(),
                category: graph.parent_category(id).1.slug.clone(),
                limited_editing: false,
            }
        })
        .collect();
    Choices {
        spaces,
        categories,
        bylines,
        posts,
    }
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
    let snippets = script_snippets(&state, allow_js).await?;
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
        let Choices {
            spaces,
            categories,
            bylines,
            posts,
        } = choices(
            &graph,
            Some(space.as_str()),
            portal_collection_posts(&graph, owner),
        );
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
