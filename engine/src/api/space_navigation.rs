//! Space-owned menus share publication, theme slots and isolated previews.
use crate::{
    api::{ApiError, auth::AuthUser, space_portals},
    serve::AppState,
};
use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use sakka_content::{
    navigation::{MenuSlot, NavigationDraft, NavigationEditorState, NavigationSnapshot},
    publication_operation::PublicationOperation,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
pub(crate) mod destinations;
#[cfg(test)]
mod inflight_tests;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/spaces/{space}/navigation/editor",
            get(get_editor).put(save),
        )
        .route("/spaces/{space}/navigation/catalog", get(catalog))
        .route("/spaces/{space}/navigation/preview", post(preview))
        .route("/spaces/{space}/navigation/publish", post(publish))
        .route(
            "/spaces/{space}/navigation/publications/{id}",
            get(publication),
        )
        .route("/spaces/{space}/destinations", get(destinations::search))
        .route(
            "/spaces/{space}/destinations/{key}/sections",
            get(destinations::sections),
        )
}
pub(crate) fn request_id(id: Option<String>) -> Result<String, ApiError> {
    let id = id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(ApiError::bad_request("Invalid publication request ID"));
    }
    Ok(id)
}
async fn load(state: &AppState, space: &str) -> Result<NavigationEditorState, ApiError> {
    let stored = sakka_db::space_navigation::get(&state.pool, space).await?;
    let (draft, revision, published_revision) = stored
        .map(|s| (s.draft, s.revision, s.published_revision))
        .unwrap_or_default();
    Ok(NavigationEditorState {
        space: space.into(),
        draft,
        revision,
        published_revision,
        publication: sakka_db::publications::latest_space_navigation(&state.pool, space)
            .await?
            .map(|op| op.response())
            .transpose()?,
    })
}
async fn get_editor(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<NavigationEditorState>, ApiError> {
    space_portals::authorize(&state, &user, &space).await?;
    Ok(Json(load(&state, &space).await?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveRequest {
    draft: NavigationDraft,
    expected_revision: i64,
}
async fn save(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<SaveRequest>,
) -> Result<Json<NavigationEditorState>, ApiError> {
    let _sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    space_portals::authorize(&state, &user, &space).await?;
    body.draft.validate().map_err(ApiError::bad_request)?;
    let writer = begin_current_write(&state, &user, &headers, &space).await?;
    writer
        .save_navigation(&body.draft, body.expected_revision)
        .await?
        .ok_or_else(|| ApiError::conflict("Navigation changed. Reload before saving."))?;
    Ok(Json(load(&state, &space).await?))
}

async fn begin_current_write(
    state: &AppState,
    user: &AuthUser,
    headers: &HeaderMap,
    space: &str,
) -> Result<sakka_db::spaces::authorized_write::SpaceWrite, ApiError> {
    use sakka_db::grant_authority::GrantActor;
    use sakka_db::spaces::authorized_write::BeginSpaceWrite;
    let hash = if user.id == 0 {
        None
    } else {
        Some(
            crate::api::presented_credential_hash(&headers, state.is_https)
                .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?,
        )
    };
    let actor = match hash.as_deref() {
        Some(presenting_hash) => GrantActor::Personal {
            user_id: user.id,
            presenting_hash,
        },
        None => GrantActor::GlobalToken,
    };
    let mut writer =
        match sakka_db::spaces::authorized_write::begin_authorized_write(&state.pool, actor, space)
            .await?
        {
            BeginSpaceWrite::Granted(writer) => writer,
            BeginSpaceWrite::CredentialRevoked => {
                return Err(ApiError(
                    StatusCode::UNAUTHORIZED,
                    "Credential revoked".into(),
                ));
            }
            BeginSpaceWrite::DeniedPublic => {
                return Err(ApiError::forbidden(
                    "Space administrator permission required",
                ));
            }
            BeginSpaceWrite::HiddenOrMissing => return Err(ApiError::not_found("Space not found")),
        };
    if !writer.can_customize().await? {
        return Err(ApiError::forbidden(
            "Space customization is disabled by the instance administrator",
        ));
    }
    if writer.row().space_type != "blog" {
        return Err(ApiError::bad_request(
            "Portal, Pages and Navigation require a blog space",
        ));
    }
    Ok(writer)
}
#[derive(Serialize, schemars::JsonSchema)]
pub struct NavigationCatalog {
    pub theme: String,
    pub slots: Vec<MenuSlot>,
}
async fn theme_catalog(state: &AppState, space: &str) -> Result<NavigationCatalog, ApiError> {
    let themes = state.project_dir.join("themes");
    let mut theme =
        crate::site_themes::scope_theme(&state.pool, &state.project_dir, &format!("space.{space}"))
            .await?;
    if !themes.join(&theme).is_dir() {
        theme = crate::site_themes::default_theme(&state.pool, &state.project_dir).await?;
    }
    tokio::task::spawn_blocking(move || -> Result<_, ApiError> {
        let engine =
            sakka_content::render::templates::TemplateEngine::load_cached(&themes, &theme)?;
        Ok(NavigationCatalog {
            slots: engine.menu_slots(&theme)?.to_vec(),
            theme,
        })
    })
    .await
    .map_err(|e| ApiError::internal(format!("Navigation catalog failed: {e}")))?
}
async fn catalog(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<NavigationCatalog>, ApiError> {
    space_portals::authorize(&state, &user, &space).await?;
    Ok(Json(theme_catalog(&state, &space).await?))
}
async fn publish(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<crate::api::pages_handler::editor::PublishRequest>,
) -> Result<(StatusCode, Json<PublicationOperation>), ApiError> {
    let sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    tokio::spawn(async move {
        let _sources = sources;
        space_portals::authorize(&state, &user, &space).await?;
        let current = load(&state, &space).await?;
        current
            .draft
            .validate_slots(&theme_catalog(&state, &space).await?.slots)
            .map_err(ApiError::bad_request)?;
        let request = request_id(body.request_id)?;
        let writer = begin_current_write(&state, &user, &headers, &space).await?;
        let op = writer
            .enqueue_navigation_publication(body.expected_revision, &request)
            .await
            .map_err(crate::api::space_pages::errors::mutation)?
            .ok_or_else(|| {
                ApiError::conflict(
                    "Navigation changed or publication is pending. Reload before publishing.",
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
    Path((space, id)): Path<(String, String)>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<PublicationOperation>, ApiError> {
    space_portals::authorize(&state, &user, &space).await?;
    let owner = sakka_db::space_navigation::get(&state.pool, &space)
        .await?
        .ok_or_else(|| ApiError::not_found("Publication not found"))?;
    let op = sakka_db::publications::get(&state.pool, &id)
        .await?
        .filter(|op| op.resource_kind == "space_navigation" && op.resource_id == owner.id)
        .ok_or_else(|| ApiError::not_found("Publication not found"))?;
    Ok(Json(op.response()?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewRequest {
    draft: NavigationDraft,
}
async fn preview(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<PreviewRequest>,
) -> Result<Json<crate::api::preview_handler::StorePreviewResponse>, ApiError> {
    let (user, sources) = crate::api::mutation::read_for_request(&state, user, &headers).await?;
    let row = space_portals::authorize(&state, &user, &space).await?;
    body.draft
        .validate_slots(&theme_catalog(&state, &space).await?.slots)
        .map_err(ApiError::bad_request)?;
    let document = if let Some(portal) = sakka_db::space_portals::list_published(&state.pool)
        .await?
        .into_iter()
        .find(|p| p.space == space)
    {
        portal.draft.document
    } else {
        let sections: Option<Vec<sakka_content::content::space::Section>> = row
            .sections_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?;
        let config = serde_json::from_value(
            serde_json::json!({"name":row.name,"space_type":row.space_type,"layout":row.layout,"sections":sections}),
        )?;
        sakka_content::space_portal::legacy_portal_document(&config)?
    };
    crate::api::pages_handler::editor::preview::render_owned(
        state,
        user,
        sources,
        crate::api::pages_handler::editor::preview::PreviewOwner::Navigation {
            snapshot: NavigationSnapshot {
                space,
                draft: body.draft,
                revision: 1,
            },
        },
        document,
        false,
    )
    .await
}
