//! Source writes validate candidate ownership in their existing transaction.
use super::*;
use storage::Tx;
pub(super) async fn validate_bindings(
    tx: &mut Tx<'_>,
    actor: &WriteActor,
    space: &str,
    post: &str,
    session: Option<&str>,
    document: &DocumentDraft,
) -> Result<(), DocumentError> {
    crate::table_sources::candidates::validate_bindings(
        tx,
        actor.user_id(),
        space,
        post,
        session,
        &document.table_sources,
        sakka_content::dates::now_seconds(),
    )
    .await
    .map_err(Into::into)
}
pub(super) fn validate_legacy_bindings(document: &DocumentDraft) -> Result<(), DocumentError> {
    if document
        .table_sources
        .iter()
        .any(|b| b.resolution == sakka_content::content::table_sources::BindingResolution::Linked)
    {
        return Err(DocumentError::Denied);
    }
    Ok(())
}
impl From<crate::table_sources::candidates::CandidateError> for DocumentError {
    fn from(e: crate::table_sources::candidates::CandidateError) -> Self {
        use crate::table_sources::candidates::CandidateError as E;
        match e {
            E::CredentialRevoked => Self::CredentialRevoked,
            E::Denied => Self::Denied,
            E::Missing => Self::Missing,
            E::Conflict => Self::Conflict,
            E::Expired => Self::Expired,
            E::SourceChanged => Self::SourceChanged,
            E::Invalid(s) => Self::Invalid(s.into()),
            E::Limit => Self::Limit,
            E::Storage(e) => Self::Storage(e),
        }
    }
}
