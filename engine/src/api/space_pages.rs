//! Owner-authorized supporting pages; saving never publishes or changes routes.
use crate::{
    api::{ApiError, auth::AuthUser, space_portals},
    serve::AppState,
};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{delete, get, post},
};
use sakka_content::{
    navigation::ContentKey,
    publication_operation::PublicationOperation,
    space_page::{SpacePageDraft, SpacePageEditorState, SpacePageList, SpacePageStatus},
    space_portal::SpacePortalDraft,
};
use serde::Deserialize;
use std::sync::Arc;
pub(crate) mod errors;
mod preview;

#[cfg(test)]
mod tests;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/spaces/{space}/pages", get(list).post(create))
        .route("/spaces/{space}/pages/templates", get(templates))
        .route("/spaces/{space}/pages/{key}", delete(remove))
        .route(
            "/spaces/{space}/pages/{key}/editor",
            get(get_editor).put(save),
        )
        .route("/spaces/{space}/pages/{key}/catalog", get(catalog))
        .route(
            "/spaces/{space}/pages/{key}/preview",
            post(preview::preview),
        )
        .route("/spaces/{space}/pages/{key}/publish", post(publish))
        .route(
            "/spaces/{space}/pages/{key}/publications/{id}",
            get(publication),
        )
}

async fn load(state: &AppState, space: &str, key: &str) -> Result<SpacePageEditorState, ApiError> {
    ContentKey::try_from(key.to_owned()).map_err(|_| ApiError::not_found("Page not found"))?;
    let stored = sakka_db::space_pages::get(&state.pool, space, key)
        .await?
        .ok_or_else(|| ApiError::not_found("Page not found"))?;
    let mut config = crate::site_config::load(&state.project_dir).await?;
    config.apply_overrides(&sakka_db::settings::get_site_overrides(&state.pool).await?);
    Ok(SpacePageEditorState {
        key: stored.key,
        space: space.into(),
        public_url: format!(
            "{}/blogs/{space}/{}/",
            config.base_url.trim_end_matches('/'),
            stored
                .published_slug
                .as_deref()
                .unwrap_or(&stored.draft.slug)
        ),
        draft: stored.draft,
        revision: stored.revision,
        published_revision: stored.published_revision,
        publication: sakka_db::publications::latest_space_page(&state.pool, space, key)
            .await?
            .map(|op| op.response())
            .transpose()?,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListQuery {
    #[serde(default)]
    q: String,
    status: Option<SpacePageStatus>,
    limit: Option<i64>,
    #[serde(default)]
    offset: i64,
}
async fn list(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    Extension(user): Extension<AuthUser>,
    Query(query): Query<ListQuery>,
) -> Result<Json<SpacePageList>, ApiError> {
    space_portals::authorize(&state, &user, &space).await?;
    if query.q.len() > 256 || query.offset < 0 {
        return Err(ApiError::bad_request("Invalid page search"));
    }
    Ok(Json(
        sakka_db::space_pages::list(
            &state.pool,
            &space,
            &query.q,
            query.status,
            query.limit.unwrap_or(25),
            query.offset,
        )
        .await?,
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateRequest {
    title: String,
    slug: String,
    template: Option<String>,
    copy_from: Option<ContentKey>,
}
async fn templates(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Vec<&'static crate::api::pages_handler::PageTemplate>>, ApiError> {
    space_portals::authorize(&state, &user, &space).await?;
    Ok(Json(
        crate::api::pages_handler::TEMPLATES
            .iter()
            .filter(|template| template.mode == "sections")
            .collect(),
    ))
}
async fn create(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<CreateRequest>,
) -> Result<(StatusCode, Json<SpacePageEditorState>), ApiError> {
    let _sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    space_portals::authorize(&state, &user, &space).await?;
    let template = body.template.as_deref().unwrap_or("blank-sections");
    if !crate::api::pages_handler::TEMPLATES
        .iter()
        .any(|entry| entry.id == template && entry.mode == "sections")
    {
        return Err(ApiError::bad_request("Unknown section template"));
    }
    let mut draft = SpacePageDraft::blank(&body.title, &body.slug);
    if let Some(key) = body.copy_from {
        if body.template.is_some() {
            return Err(ApiError::bad_request(
                "Choose a template or a page to duplicate",
            ));
        }
        let source = load(&state, &space, key.as_str()).await?;
        draft.document = source.draft.document;
        draft.sidebar = source.draft.sidebar;
    } else {
        draft.document =
            crate::api::pages_handler::editor::initial_draft(&body.title, template).document;
    }
    validate(
        &state,
        &user,
        &space,
        &draft,
        &SpacePageDraft::blank(&body.title, &body.slug),
    )
    .await?;
    let writer = space_portals::begin_current_write(&state, &user, &headers, &space).await?;
    let page = writer
        .create_space_page(&draft)
        .await
        .map_err(errors::mutation)?;
    Ok((
        StatusCode::CREATED,
        Json(load(&state, &space, page.key.as_str()).await?),
    ))
}
async fn get_editor(
    State(state): State<Arc<AppState>>,
    Path((space, key)): Path<(String, String)>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<SpacePageEditorState>, ApiError> {
    space_portals::authorize(&state, &user, &space).await?;
    Ok(Json(load(&state, &space, &key).await?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveRequest {
    draft: SpacePageDraft,
    expected_revision: i64,
}
async fn validate(
    state: &AppState,
    user: &AuthUser,
    space: &str,
    draft: &SpacePageDraft,
    previous: &SpacePageDraft,
) -> Result<(), ApiError> {
    draft.validate(space).map_err(ApiError::bad_request)?;
    space_portals::validate(
        state,
        user,
        space,
        &SpacePortalDraft {
            document: draft.document.clone(),
        },
        &SpacePortalDraft {
            document: previous.document.clone(),
        },
    )
    .await
}
async fn save(
    State(state): State<Arc<AppState>>,
    Path((space, key)): Path<(String, String)>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<SaveRequest>,
) -> Result<Json<SpacePageEditorState>, ApiError> {
    let _sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    space_portals::authorize(&state, &user, &space).await?;
    let previous = load(&state, &space, &key).await?;
    validate(&state, &user, &space, &body.draft, &previous.draft).await?;
    let writer = space_portals::begin_current_write(&state, &user, &headers, &space).await?;
    writer
        .save_space_page(&key, &body.draft, body.expected_revision)
        .await
        .map_err(errors::mutation)?
        .ok_or_else(|| ApiError::conflict("Page changed. Reload before saving."))?;
    Ok(Json(load(&state, &space, &key).await?))
}
async fn remove(
    State(state): State<Arc<AppState>>,
    Path((space, key)): Path<(String, String)>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    space_portals::authorize(&state, &user, &space).await?;
    load(&state, &space, &key).await?;
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("space-page-delete", &user.username).await;
    let before = crate::builder::change_counters(&state.pool).await;
    let writer = space_portals::begin_current_write(&state, &user, &headers, &space).await?;
    // The delete closes the publication gate; only a build opens it again.
    // The delete runs in a task the request does not own, so a dropped
    // request cannot come between its commit and the build request.
    let (queue, pool) = (state.build_queue.clone(), state.pool.clone());
    crate::api::mutation::run_owned(async move {
        let deleted = match writer.delete_space_page(&key).await {
            Ok(deleted) => deleted,
            Err(error) => {
                drop(sources);
                crate::builder::build_if_changed_since(&queue, &pool, before).await;
                return Err(errors::mutation(error));
            }
        };
        if !deleted {
            return Err(ApiError::not_found("Page not found"));
        }
        queue.build_background();
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}
async fn catalog(
    State(state): State<Arc<AppState>>,
    Path((space, key)): Path<(String, String)>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<crate::api::space_portals::catalog::PortalCatalog>, ApiError> {
    space_portals::authorize(&state, &user, &space).await?;
    load(&state, &space, &key).await?;
    space_portals::catalog::catalog(State(state), Path(space), Extension(user)).await
}
async fn publish(
    State(state): State<Arc<AppState>>,
    Path((space, key)): Path<(String, String)>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<crate::api::pages_handler::editor::PublishRequest>,
) -> Result<(StatusCode, Json<PublicationOperation>), ApiError> {
    let sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    tokio::spawn(async move {
        let _sources = sources;
        space_portals::authorize(&state, &user, &space).await?;
        let current = load(&state, &space, &key).await?;
        validate(&state, &user, &space, &current.draft, &current.draft).await?;
        let request = crate::api::space_navigation::request_id(body.request_id)?;
        let writer = space_portals::begin_current_write(&state, &user, &headers, &space).await?;
        let op = writer
            .enqueue_space_page_publication(&key, body.expected_revision, &request)
            .await
            .map_err(errors::mutation)?
            .ok_or_else(|| {
                ApiError::conflict(
                    "Page changed or publication is pending. Reload before publishing.",
                )
            })?;
        if matches!(op.status.as_str(), "queued" | "building") {
            state.build_queue.build_background();
        }
        Ok((StatusCode::ACCEPTED, Json(op.response()?)))
    })
    .await
    .map_err(|e| ApiError::internal(format!("Publication acceptance failed: {e}")))?
}
async fn publication(
    State(state): State<Arc<AppState>>,
    Path((space, key, id)): Path<(String, String, String)>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<PublicationOperation>, ApiError> {
    space_portals::authorize(&state, &user, &space).await?;
    let owner = sakka_db::space_pages::get(&state.pool, &space, &key)
        .await?
        .ok_or_else(|| ApiError::not_found("Publication not found"))?;
    let op = sakka_db::publications::get(&state.pool, &id)
        .await?
        .filter(|op| op.resource_kind == "space_page" && op.resource_id == owner.id)
        .ok_or_else(|| ApiError::not_found("Publication not found"))?;
    Ok(Json(op.response()?))
}
