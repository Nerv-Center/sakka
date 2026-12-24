//! The reason a migration to another storage lists for a file it did not take.
//! The whole error goes to the server log.

use sakka_media::UploadNewError;

pub(super) const READ: &str = "The file could not be read";
pub(super) const STORE: &str = "The file could not be stored";
pub(super) const VERSIONS: &str = "The encoded versions could not be stored";

/// What the list says for `filename` after `error` from `backend`, where
/// `failed` is one of the sentences above.
pub(super) fn reason(failed: &str, filename: &str, backend: &str, error: &anyhow::Error) -> String {
    tracing::warn!(
        filename = %filename,
        backend = %backend,
        error = %format!("{error:#}"),
        "Media was not moved to another storage"
    );
    if sakka_media::is_unanswered(error) {
        return "The storage stopped answering.".to_owned();
    }
    match error.downcast_ref() {
        Some(UploadNewError::Unknown(cause)) => format!("{failed}: {cause}"),
        _ => format!("{failed}: {error}"),
    }
}
