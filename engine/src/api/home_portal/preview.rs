//! The home Portal adapter to the shared isolated document preview pipeline.
use super::*;
use crate::api::{
    pages_handler::editor::preview::{PreviewOwner, render_owned},
    preview_handler::StorePreviewResponse,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PreviewRequest {
    draft: HomePortalDraft,
    #[serde(default)]
    test_scripts: bool,
}

pub(super) async fn preview(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<PreviewRequest>,
) -> Result<Json<StorePreviewResponse>, ApiError> {
    let (user, sources) = crate::api::mutation::read_for_request(&state, user, &headers).await?;
    if !crate::api::access::is_system_admin(&user) {
        return Err(ApiError::forbidden("Administrator permission required"));
    }
    let previous = load(&state).await?;
    validate(&state, &user, &body.draft, &previous.draft).await?;
    crate::api::space_portals::check_script_testing(&state, &user, body.test_scripts).await?;
    render_owned(
        state,
        user,
        sources,
        PreviewOwner::Home,
        body.draft.document,
        body.test_scripts,
    )
    .await
}
