//! Supporting-page previews use the shared renderer and preview sandbox.
use super::*;
use crate::api::{
    access,
    pages_handler::editor::preview::{PreviewOwner, render_owned},
    preview_handler::StorePreviewResponse,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PreviewRequest {
    draft: SpacePageDraft,
    #[serde(default)]
    test_scripts: bool,
}
pub(super) async fn preview(
    State(state): State<Arc<AppState>>,
    Path((space, key)): Path<(String, String)>,
    Extension(user): Extension<AuthUser>,
    headers: axum::http::HeaderMap,
    Json(body): Json<PreviewRequest>,
) -> Result<Json<StorePreviewResponse>, ApiError> {
    let (user, sources) = crate::api::mutation::read_for_request(&state, user, &headers).await?;
    space_portals::authorize(&state, &user, &space).await?;
    let current = load(&state, &space, &key).await?;
    validate(&state, &user, &space, &body.draft, &current.draft).await?;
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
    let document = body.draft.document.clone();
    render_owned(
        state,
        user,
        sources,
        PreviewOwner::SpacePage {
            snapshot: sakka_content::space_page::SpacePageSnapshot {
                key: current.key,
                space,
                draft: body.draft,
                revision: current.revision,
            },
        },
        document,
        body.test_scripts,
    )
    .await
}
