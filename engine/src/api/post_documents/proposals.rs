//! Protected access to external source observations and explicit private acceptance.
use super::*;
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AcceptProposalRequest {
    pub expected_revision: String,
}
pub(crate) async fn proposals(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
) -> Result<PrivateJson<Vec<store::ExternalProposalSummary>>, AuthoringError> {
    Ok(PrivateJson(
        store::list_external_proposals(&state.pool, &reader(&user), &post).await?,
    ))
}
pub(crate) async fn proposal(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path((post, hash)): Path<(String, String)>,
) -> Result<PrivateJson<store::ExternalProposal>, AuthoringError> {
    Ok(PrivateJson(
        store::get_external_proposal(&state.pool, &reader(&user), &post, &hash).await?,
    ))
}
pub(crate) async fn accept_proposal(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path((post, hash)): Path<(String, String)>,
    headers: HeaderMap,
    Json(body): Json<AcceptProposalRequest>,
) -> Result<PrivateJson<PostDocumentState>, AuthoringError> {
    Ok(PrivateJson(
        store::accept_external_proposal(
            &state.pool,
            writer(&state, &user, &headers)?.actor(),
            &post,
            &hash,
            &body.expected_revision,
        )
        .await?,
    ))
}
