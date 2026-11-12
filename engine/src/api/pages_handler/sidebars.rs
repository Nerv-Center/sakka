//! Admin-only shared sidebar drafts, bounded assignments and durable publication.
//! No sidebar has a public route; targets must expose a theme sidebar region.

use crate::{api::ApiError, api::auth::AuthUser, serve::AppState};
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use sakka_content::{
    page_document::{PageDocument, PageDraft},
    publication_operation::PublicationOperation,
    sidebar_document::{SidebarDraft, SidebarEditorState, SidebarSummary, SidebarTarget},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
pub mod preview;

#[cfg(test)]
mod inflight_tests;

#[derive(Serialize, schemars::JsonSchema)]
pub struct SidebarTargetChoice {
    pub target: SidebarTarget,
    pub name: String,
    pub theme: String,
}

pub async fn choices(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<SidebarTargetChoice>>, ApiError> {
    Ok(Json(target_choices(&state).await?))
}

async fn target_choices(state: &AppState) -> Result<Vec<SidebarTargetChoice>, ApiError> {
    let spaces = sakka_db::spaces::list(&state.pool).await?;
    let pages = sakka_db::pages::list_full(&state.pool).await?;
    let assignments: std::collections::HashMap<_, _> =
        sakka_db::theme_assignments::get_all(&state.pool)
            .await?
            .into_iter()
            .collect();
    let default = crate::site_themes::default_theme(&state.pool, &state.project_dir).await?;
    let root = state.project_dir.join("themes");
    tokio::task::spawn_blocking(move || -> Result<_, ApiError> {
        let theme_for = |space: &str| {
            assignments
                .get(&format!("space.{space}"))
                .cloned()
                .unwrap_or_else(|| default.clone())
        };
        let mut items = Vec::new();
        for space in spaces
            .into_iter()
            .filter(|s| s.visibility.is_readable_without_role())
        {
            items.push(SidebarTargetChoice {
                theme: theme_for(&space.slug),
                target: SidebarTarget::Space { slug: space.slug },
                name: space.name,
            });
        }
        for page in pages.into_iter().filter(|p| p.mode == "sections") {
            let document: PageDocument =
                serde_json::from_str(&page.body).map_err(anyhow::Error::from)?;
            let theme = document.theme.unwrap_or_else(|| {
                document
                    .space
                    .map(|s| theme_for(&s))
                    .unwrap_or_else(|| default.clone())
            });
            items.push(SidebarTargetChoice {
                theme,
                target: SidebarTarget::Page { slug: page.slug },
                name: page.title,
            });
        }
        let mut supported = std::collections::HashMap::new();
        items.retain(|item| {
            *supported.entry(item.theme.clone()).or_insert_with(|| {
                sakka_content::render::manifest::ThemeManifest::load(&root.join(&item.theme))
                    .ok()
                    .flatten()
                    .is_some_and(|m| m.regions.sidebar)
            })
        });
        Ok(items)
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
}

pub async fn list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<SidebarSummary>>, ApiError> {
    Ok(Json(sakka_db::sidebars::list(&state.pool).await?))
}

async fn load(state: &AppState, slug: &str) -> Result<SidebarEditorState, ApiError> {
    sakka_db::sidebars::get(&state.pool, slug)
        .await?
        .ok_or_else(|| ApiError::not_found("Shared sidebar not found"))
}

pub async fn get(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
) -> Result<Json<SidebarEditorState>, ApiError> {
    Ok(Json(load(&state, &slug).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateRequest {
    pub title: String,
    pub theme: String,
}

async fn begin_sidebar_write(
    state: &AppState,
    auth_user: &AuthUser,
    headers: &HeaderMap,
) -> Result<sakka_db::sidebars::SidebarWrite, ApiError> {
    use sakka_db::grant_authority::GrantActor;
    use sakka_db::sidebars::BeginOperatorWrite;

    let hash = if auth_user.id == 0 {
        None
    } else {
        Some(
            crate::api::presented_credential_hash(headers, state.is_https)
                .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?,
        )
    };
    let actor = match hash.as_deref() {
        Some(presenting_hash) => GrantActor::Personal {
            user_id: auth_user.id,
            presenting_hash,
        },
        None => GrantActor::GlobalToken,
    };
    match sakka_db::sidebars::begin_operator_write(&state.pool, actor).await? {
        BeginOperatorWrite::Granted(writer) => Ok(writer),
        BeginOperatorWrite::CredentialRevoked => Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Credential revoked".into(),
        )),
        BeginOperatorWrite::AuthorityRevoked => {
            Err(ApiError::forbidden("Operator permission required"))
        }
    }
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<CreateRequest>,
) -> Result<(StatusCode, Json<SidebarEditorState>), ApiError> {
    let _sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    let slug = uuid::Uuid::new_v4().to_string();
    let draft = SidebarDraft {
        title: body.title,
        document: PageDocument {
            theme: Some(body.theme),
            ..Default::default()
        },
        targets: vec![],
    };
    validate(&state, &slug, &draft, None).await?;
    let mut writer = begin_sidebar_write(&state, &auth_user, &headers).await?;
    writer.create(&slug, &draft).await.map_err(write_error)?;
    writer.commit().await?;
    Ok((StatusCode::CREATED, Json(load(&state, &slug).await?)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveRequest {
    pub draft: SidebarDraft,
    pub expected_revision: i64,
}

pub async fn save(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    Json(body): Json<SaveRequest>,
) -> Result<Json<SidebarEditorState>, ApiError> {
    let _sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    let previous = load(&state, &slug).await?;
    validate(&state, &slug, &body.draft, Some(&previous.draft)).await?;
    let mut writer = begin_sidebar_write(&state, &auth_user, &headers).await?;
    let saved = writer
        .save_state(&slug, &body.draft, body.expected_revision)
        .await
        .map_err(write_error)?
        .ok_or_else(|| ApiError::conflict("Sidebar changed; reload before saving"))?;
    writer.commit().await?;
    Ok(Json(saved))
}

pub async fn publish(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    Json(body): Json<super::editor::PublishRequest>,
) -> Result<(StatusCode, Json<PublicationOperation>), ApiError> {
    let sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    tokio::spawn(async move {
        let _sources = sources;
        let _guard = super::editor::publication_guard().await;
        let current = load(&state, &slug).await?;
        validate(&state, &slug, &current.draft, Some(&current.draft)).await?;
        let request_id = body
            .request_id
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        if request_id.is_empty()
            || request_id.len() > 64
            || !request_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(ApiError::bad_request("Invalid publication request ID"));
        }
        let mut writer = begin_sidebar_write(&state, &auth_user, &headers).await?;
        let op = writer
            .enqueue_publication(&slug, body.expected_revision, &request_id)
            .await
            .map_err(crate::api::space_pages::errors::mutation)?
            .ok_or_else(|| {
                ApiError::conflict(
                    "Sidebar changed or publication is already pending. Reload before publishing.",
                )
            })?;
        writer.commit().await?;
        if matches!(op.status.as_str(), "queued" | "building") {
            state.build_queue.build_background();
        }
        Ok((StatusCode::ACCEPTED, Json(op.response()?)))
    })
    .await
    .map_err(|e| ApiError::internal(format!("Publication request failed: {e}")))?
}

fn write_error(error: anyhow::Error) -> ApiError {
    if sakka_db::is_unique_violation(&error) {
        ApiError::conflict("A sidebar is already assigned to one of these targets")
    } else {
        error.into()
    }
}

async fn validate(
    state: &AppState,
    slug: &str,
    draft: &SidebarDraft,
    previous: Option<&SidebarDraft>,
) -> Result<(), ApiError> {
    draft.validate(slug).map_err(ApiError::bad_request)?;
    let as_page = |d: &SidebarDraft| PageDraft {
        title: d.title.clone(),
        document: d.document.clone(),
        in_nav: false,
        nav_order: 0,
    };
    super::editor::validate_draft(state, slug, &as_page(draft), previous.map(as_page).as_ref())
        .await?;
    let available = target_choices(state).await?;
    if draft
        .targets
        .iter()
        .any(|target| !available.iter().any(|c| &c.target == target))
    {
        return Err(ApiError::bad_request(
            "A selected target is unavailable or its theme has no sidebar region",
        ));
    }
    Ok(())
}
