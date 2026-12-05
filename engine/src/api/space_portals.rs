//! Space-owned Portal editing. Drafts are private and publication uses captured
//! revisions; the route owner controls theme, authorization and public URLs.

use crate::{
    api::{ApiError, access, auth::AuthUser},
    serve::AppState,
};
use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use sakka_content::{
    content::space::SpaceConfig,
    page_document::PageDocument,
    publication_operation::PublicationOperation,
    space_portal::{SpacePortalDraft, SpacePortalEditorState, legacy_portal_document},
};
use serde::Deserialize;
use std::sync::Arc;
pub(crate) mod catalog;
mod preview;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/spaces/{space}/portal/editor", get(get_editor).put(save))
        .route("/spaces/{space}/portal/catalog", get(catalog::catalog))
        .route("/spaces/{space}/portal/preview", post(preview::preview))
        .route("/spaces/{space}/portal/publish", post(publish))
        .route("/spaces/{space}/portal/publications/{id}", get(publication))
}

pub(crate) async fn authorize(
    state: &AppState,
    user: &AuthUser,
    space: &str,
) -> Result<sakka_db::spaces::SpaceRow, ApiError> {
    crate::api::validate_slug(space)?;
    crate::api::require_space_admin(&state.pool, user, space).await?;
    let role = access::user_space_role(state, user, space).await?;
    if !access::can_customize_space(state, user, space, role).await {
        return Err(ApiError::forbidden(
            "Space customization is disabled by the instance administrator",
        ));
    }
    let row = sakka_db::spaces::get(&state.pool, space)
        .await?
        .ok_or_else(|| ApiError::not_found("Space not found"))?;
    if row.space_type != "blog" {
        return Err(ApiError::bad_request(
            "Portal, Pages and Navigation require a blog space",
        ));
    }
    Ok(row)
}

#[cfg(test)]
pub(crate) async fn check_legacy_write(
    state: &AppState,
    space: &str,
    changes_layout: bool,
) -> Result<(), ApiError> {
    if changes_layout && sakka_db::space_portals::has_published(&state.pool, space).await? {
        return Err(ApiError::conflict(
            "This space has a published Portal. Edit its layout in Portal.",
        ));
    }
    Ok(())
}

async fn load(
    state: &AppState,
    row: &sakka_db::spaces::SpaceRow,
) -> Result<SpacePortalEditorState, ApiError> {
    let stored = sakka_db::space_portals::get(&state.pool, &row.slug).await?;
    let (draft, revision, published_revision) = if let Some(stored) = stored {
        (stored.draft, stored.revision, stored.published_revision)
    } else {
        let sections: Option<Vec<sakka_content::content::space::Section>> = row
            .sections_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?;
        let config: SpaceConfig = serde_json::from_value(serde_json::json!({
            "name":row.name,"description":row.description,"layout":row.layout,"space_type":row.space_type,"sections":sections
        }))?;
        (
            SpacePortalDraft {
                document: legacy_portal_document(&config)
                    .map_err(|e| ApiError::conflict(format!("Cannot open legacy Portal: {e:#}")))?,
            },
            0,
            None,
        )
    };
    let mut config = crate::site_config::load(&state.project_dir).await?;
    config.apply_overrides(&sakka_db::settings::get_site_overrides(&state.pool).await?);
    Ok(SpacePortalEditorState {
        space: row.slug.clone(),
        public_url: format!(
            "{}/blogs/{}/",
            config.base_url.trim_end_matches('/'),
            row.slug
        ),
        draft,
        revision,
        published_revision,
        publication: sakka_db::publications::latest_portal(&state.pool, &row.slug)
            .await?
            .map(|op| op.response())
            .transpose()?,
    })
}

async fn get_editor(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<SpacePortalEditorState>, ApiError> {
    let row = authorize(&state, &user, &space).await?;
    Ok(Json(load(&state, &row).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveRequest {
    draft: SpacePortalDraft,
    expected_revision: i64,
}

pub(crate) async fn validate(
    state: &AppState,
    user: &AuthUser,
    space: &str,
    draft: &SpacePortalDraft,
    previous: &SpacePortalDraft,
) -> Result<(), ApiError> {
    draft.validate(space).map_err(ApiError::bad_request)?;
    check_scripts(state, user, &draft.document, &previous.document).await
}

/// Refuse a document that attaches or enables a script `previous` lacks,
/// unless the caller is an instance administrator and custom JavaScript is
/// allowed. Keeping or disabling a script is always allowed.
pub(crate) async fn check_scripts(
    state: &AppState,
    user: &AuthUser,
    draft: &PageDocument,
    previous: &PageDocument,
) -> Result<(), ApiError> {
    let allowed = access::is_system_admin(user)
        && crate::site_config::load(&state.project_dir)
            .await?
            .security
            .allow_custom_js;
    let scripts = |document: &PageDocument| -> Result<Vec<(String, String, bool)>, ApiError> {
        let mut values = Vec::new();
        if let Some(id) = &document.script {
            values.push(("portal".into(), id.clone(), document.script_enabled));
        }
        for section in document.all_sections().map_err(ApiError::bad_request)? {
            if let Some(id) = &section.script {
                values.push((section.id.clone(), id.clone(), section.script_enabled));
            }
        }
        Ok(values)
    };
    if !allowed {
        let previous = scripts(previous)?;
        if scripts(draft)?.iter().any(|(root, id, enabled)| {
            !previous.iter().any(|(old_root, old_id, old_enabled)| {
                root == old_root && id == old_id && (!enabled || *old_enabled)
            })
        }) {
            return Err(ApiError::forbidden(
                "Only instance administrators may attach or enable scripts",
            ));
        }
    }
    Ok(())
}

/// Refuse script testing in a preview unless the caller is an instance
/// administrator and custom JavaScript is allowed.
pub(crate) async fn check_script_testing(
    state: &AppState,
    user: &AuthUser,
    test_scripts: bool,
) -> Result<(), ApiError> {
    if test_scripts
        && (!access::is_system_admin(user)
            || !crate::site_config::load(&state.project_dir)
                .await?
                .security
                .allow_custom_js)
    {
        return Err(ApiError::forbidden(
            "Script testing requires an instance administrator and enabled custom JavaScript",
        ));
    }
    Ok(())
}

async fn save(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<SaveRequest>,
) -> Result<Json<SpacePortalEditorState>, ApiError> {
    let _sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    let row = authorize(&state, &user, &space).await?;
    let previous = load(&state, &row).await?;
    validate(&state, &user, &space, &body.draft, &previous.draft).await?;
    let writer = begin_current_write(&state, &user, &headers, &space).await?;
    let saved = writer
        .save_portal(&body.draft, body.expected_revision)
        .await?
        .ok_or_else(|| ApiError::conflict("Portal changed. Reload before saving."))?;
    Ok(Json(SpacePortalEditorState {
        draft: saved.draft,
        revision: saved.revision,
        published_revision: saved.published_revision,
        ..previous
    }))
}

pub(crate) async fn begin_current_write(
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
            crate::api::presented_credential_hash(headers, state.is_https)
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
        let row = authorize(&state, &user, &space).await?;
        let current = load(&state, &row).await?;
        validate(&state, &user, &space, &current.draft, &current.draft).await?;
        let id = body
            .request_id
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        if id.is_empty()
            || id.len() > 64
            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(ApiError::bad_request("Invalid publication request ID"));
        }
        let writer = begin_current_write(&state, &user, &headers, &space).await?;
        let operation = writer
            .enqueue_portal_publication(body.expected_revision, &id)
            .await
            .map_err(crate::api::space_pages::errors::mutation)?
            .ok_or_else(|| {
                ApiError::conflict(
                    "Portal changed or publication is pending. Reload before publishing.",
                )
            })?;
        if matches!(operation.status.as_str(), "queued" | "building") {
            state.build_queue.build_background();
        }
        Ok((StatusCode::ACCEPTED, Json(operation.response()?)))
    })
    .await
    .map_err(|e| ApiError::internal(format!("Publication acceptance failed: {e}")))?
}

async fn publication(
    State(state): State<Arc<AppState>>,
    Path((space, id)): Path<(String, String)>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<PublicationOperation>, ApiError> {
    authorize(&state, &user, &space).await?;
    let owner = sakka_db::space_portals::get(&state.pool, &space)
        .await?
        .ok_or_else(|| ApiError::not_found("Publication not found"))?;
    let operation = sakka_db::publications::get(&state.pool, &id)
        .await?
        .filter(|op| op.resource_kind == "space_portal" && op.resource_id == owner.id)
        .ok_or_else(|| ApiError::not_found("Publication not found"))?;
    Ok(Json(operation.response()?))
}

#[cfg(test)]
mod tests;
