//! Publication status remains scoped to its current document owner and space.
use super::*;
pub(crate) async fn publication_status(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path((post, operation)): Path<(String, String)>,
) -> Result<PrivateJson<sakka_content::publication_operation::PublicationOperation>, AuthoringError>
{
    Ok(PrivateJson(
        sakka_db::publications::posts::operation_for_actor(
            &state.pool,
            &reader(&user),
            &post,
            &operation,
        )
        .await?
        .response()
        .map_err(store::DocumentError::Storage)?,
    ))
}
