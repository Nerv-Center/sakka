//! Space-authorized adapter to the shared isolated document preview pipeline.
use super::*;
use crate::api::{
    pages_handler::editor::preview::{PreviewOwner, render_owned},
    preview_handler::StorePreviewResponse,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PreviewRequest {
    draft: SpacePortalDraft,
    #[serde(default)]
    test_scripts: bool,
}

pub(super) async fn preview(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    Extension(user): Extension<AuthUser>,
    headers: axum::http::HeaderMap,
    Json(body): Json<PreviewRequest>,
) -> Result<Json<StorePreviewResponse>, ApiError> {
    let (user, sources) = crate::api::mutation::read_for_request(&state, user, &headers).await?;
    let row = authorize(&state, &user, &space).await?;
    let previous = load(&state, &row).await?;
    validate(&state, &user, &space, &body.draft, &previous.draft).await?;
    if body.test_scripts
        && (!access::is_system_admin(&user)
            || !crate::site_config::load(&state.project_dir)
                .await?
                .security
                .allow_custom_js)
    {
        return Err(ApiError::forbidden(
            "Script testing requires an instance administrator and enabled custom JavaScript",
        ));
    }
    render_owned(
        state,
        user,
        sources,
        PreviewOwner::Space { slug: space },
        body.draft.document,
        body.test_scripts,
    )
    .await
}
