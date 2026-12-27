//! The storage work on one file of a move: checking its name, writing its
//! copies, and taking them back when that fails.

use axum::http::StatusCode;
use sakka_db::media::uploads::Claim;
use sakka_media::MediaBackend;

use super::failure_text;
use super::storage_copy::{StorageCopy, VersionError};
use crate::api::ApiError;
use crate::api::media::BulkDeleteFailure;

/// Why the destination cannot hold `filename`, if it cannot.
pub(super) async fn unusable_name(
    dst: &dyn MediaBackend,
    filename: &str,
    destination: &str,
) -> Option<String> {
    let error = sakka_media::local_identity::validate(dst, filename)
        .await
        .err()?;
    failure_text::log(filename, destination, format!("{error:#}"));
    // The check reads the folders of the storage, which can fail too.
    Some(if error.downcast_ref::<std::io::Error>().is_some() {
        format!("{} {}", failure_text::STORE, failure_text::IN_LOG)
    } else {
        failure_text::NAME.to_owned()
    })
}

/// A file on its way from the storage `source` to the storage `destination`.
pub(super) struct Transfer<'a> {
    pub(super) src: &'a dyn MediaBackend,
    pub(super) dst: &'a dyn MediaBackend,
    pub(super) source: &'a str,
    pub(super) destination: &'a str,
    pub(super) filename: &'a str,
}

/// Why the copies of a file were not all written.
pub(super) struct NotCopied<'a> {
    step: &'static str,
    /// The storage that failed.
    backend: &'a str,
    error: anyhow::Error,
}

impl<'a> Transfer<'a> {
    /// Write the file, `data`, and its versions to the destination. Returns
    /// whether the destination already had the file.
    pub(super) async fn copy(
        &self,
        copy: &mut StorageCopy,
        data: &[u8],
        content_type: &str,
        file_bytes: u64,
    ) -> Result<bool, NotCopied<'a>> {
        copy.put(self.dst, self.filename, data, content_type)
            .await
            .map_err(|error| NotCopied {
                step: failure_text::STORE,
                backend: self.destination,
                error: error.into(),
            })?;
        // Set here only when the destination already had the file.
        let had_file = copy.has_unowned();
        copy.put_variants(self.src, self.dst, self.filename, file_bytes)
            .await
            .map_err(|error| {
                let (step, backend, error) = match error {
                    VersionError::Read(error) => (failure_text::VERSIONS_READ, self.source, error),
                    VersionError::Store(error) => {
                        (failure_text::VERSIONS_STORE, self.destination, error)
                    }
                };
                NotCopied {
                    step,
                    backend,
                    error,
                }
            })?;
        Ok(had_file)
    }

    /// Delete what `copy` wrote and give up `claim`. Returns what the list says
    /// for the file, and whether a storage stopped answering.
    pub(super) async fn undo(
        &self,
        copy: StorageCopy,
        mut claim: Claim,
        not_copied: NotCopied<'_>,
    ) -> Result<(BulkDeleteFailure, bool), ApiError> {
        let NotCopied {
            step,
            backend,
            error,
        } = not_copied;
        let message = failure_text::reason(step, self.filename, backend, &error);
        let mut unanswered = sakka_media::is_unanswered(&error);
        let mut copy_may_remain = copy.has_unowned();
        if let Err(error) = copy.delete_written(self.dst).await {
            copy_may_remain = true;
            unanswered |= sakka_media::is_unanswered(&error);
            tracing::warn!(
                filename = %self.filename,
                backend = %self.destination,
                error = %format!("{error:#}"),
                "Media was not moved and its copy could not be deleted"
            );
        }
        if copy_may_remain {
            claim.record_replica().await?;
        }
        claim.finish_unchanged().await?;
        let failure = BulkDeleteFailure::new(
            self.filename.to_owned(),
            StatusCode::INTERNAL_SERVER_ERROR,
            message,
        );
        Ok((failure, unanswered))
    }
}
