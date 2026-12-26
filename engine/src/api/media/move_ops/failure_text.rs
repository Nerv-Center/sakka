//! The reason a migration to another storage lists for a file it did not take,
//! or whose old copy it kept. No reason holds a path, an address or the text of
//! an error; the whole error goes to the server log.

use std::io::ErrorKind;

use axum::http::StatusCode;
use sakka_db::Pool;
use sakka_db::media::uploads;
use sakka_media::{MediaBackend, UploadNewError};

use super::transfer::unusable_name;

pub(super) const READ: &str = "The file could not be read.";
pub(super) const STORE: &str = "The file could not be stored.";
pub(super) const VERSIONS_READ: &str = "The encoded versions could not be read.";
pub(super) const VERSIONS_STORE: &str = "The encoded versions could not be stored.";
pub(super) const NAME: &str = "This file name cannot be used on a local storage.";
pub(super) const DISK: &str = "The server's disk does not have enough free space.";
pub(super) const CHANGED: &str = "The file has changed since it was uploaded.";
pub(super) const DATABASE: &str =
    "The database could not be changed. The reason is in the server log.";
pub(super) const COMMIT: &str =
    "The database did not confirm the move. The reason is in the server log.";
pub(super) const IN_LOG: &str = "The reason is in the server log.";
const UNANSWERED: &str = "The storage stopped answering.";
const TAKEN: &str = "A file with this name already exists in that storage.";
const MISSING: &str = "The file is missing on this server.";
const DENIED: &str = "Access to the file was denied on this server.";
const IN_USE: &str = "This file is being used by another operation. Try again in a moment.";
const NOT_MOVED: &str = "The file could not be moved. The reason is in the server log.";

/// Log why `filename` was not moved. `backend` is the storage that failed, or
/// the destination when none did.
pub(super) fn log(filename: &str, backend: &str, error: impl std::fmt::Display) {
    tracing::warn!(
        filename = %filename,
        backend = %backend,
        error = %error,
        "Media was not moved to another storage"
    );
}

/// What the list says for `filename` after `error` from `backend`, where
/// `failed` is one of the sentences above.
pub(super) fn reason(failed: &str, filename: &str, backend: &str, error: &anyhow::Error) -> String {
    log(filename, backend, whole(error));
    let reading = failed != STORE && failed != VERSIONS_STORE;
    match own_sentence(error, reading) {
        Some(sentence) => sentence.to_owned(),
        None => format!("{failed} {}", detail(error)),
    }
}

/// What the list says for a file whose claim was refused with `status` and
/// `message`. `src`, called `backend`, is the storage that has the file.
pub(super) async fn claim_refused(
    pool: &Pool,
    src: &dyn MediaBackend,
    filename: &str,
    backend: &str,
    status: StatusCode,
    message: &str,
) -> anyhow::Result<String> {
    let why = match status {
        StatusCode::CONFLICT if uploads::unresolved(pool, filename).await? => {
            log(
                filename,
                backend,
                "an earlier move of this name is unresolved",
            );
            NOT_MOVED
        }
        StatusCode::CONFLICT => {
            log(filename, backend, message);
            IN_USE
        }
        // The claim checks the name against the source, which refuses one
        // and fails to read its folders alike.
        StatusCode::BAD_REQUEST => {
            if let Some(why) = unusable_name(src, filename, backend).await {
                return Ok(why);
            }
            log(filename, backend, message);
            NOT_MOVED
        }
        _ => {
            log(filename, backend, message);
            NOT_MOVED
        }
    };
    Ok(why.to_owned())
}

/// What the list says for a moved file whose old copy `backend` did not delete.
pub(super) fn old_copy_not_deleted(filename: &str, backend: &str, error: &anyhow::Error) -> String {
    tracing::warn!(
        filename = %filename,
        backend = %backend,
        error = %format!("{error:#}"),
        "Media was moved and its old copy could not be deleted"
    );
    let why = own_sentence(error, true).map_or_else(|| detail(error), str::to_owned);
    format!("The file was moved. The old copy could not be deleted. {why}")
}

/// What the list says for a moved file whose old copy was kept because
/// `destination` had the file, or else one of its versions, before the move.
pub(super) fn old_copy_kept(destination: &str, had_file: bool) -> String {
    let had = if had_file {
        "this file"
    } else {
        "one of its encoded versions"
    };
    format!("The file was moved. The old copy was kept, because {destination} already had {had}.")
}

/// The sentence that says all there is to say about `error`, if there is one.
/// `reading` is whether the error is about the file at the source.
fn own_sentence(error: &anyhow::Error, reading: bool) -> Option<&'static str> {
    if sakka_media::is_unanswered(error) {
        return Some(UNANSWERED);
    }
    if matches!(error.downcast_ref(), Some(UploadNewError::Conflict)) {
        return Some(TAKEN);
    }
    // A storage that answered says more than the kind of the error.
    if sakka_media::http_status(error).is_some() {
        return None;
    }
    match io_kind(error)? {
        ErrorKind::NotFound => Some(MISSING),
        ErrorKind::PermissionDenied if reading => Some(DENIED),
        ErrorKind::StorageFull => Some(DISK),
        _ => None,
    }
}

/// `error` with every cause. [`UploadNewError`] shows only the outermost text
/// of the error it holds.
fn whole(error: &anyhow::Error) -> String {
    match error.downcast_ref() {
        Some(UploadNewError::Rejected(inner)) => format!("upload rejected: {}", whole(inner)),
        Some(UploadNewError::Unknown(inner)) => {
            format!("upload outcome is unknown: {}", whole(inner))
        }
        _ => format!("{error:#}"),
    }
}

fn io_kind(error: &anyhow::Error) -> Option<ErrorKind> {
    match error.downcast_ref() {
        Some(UploadNewError::Rejected(error) | UploadNewError::Unknown(error)) => io_kind(error),
        _ => error
            .downcast_ref::<std::io::Error>()
            .map(std::io::Error::kind),
    }
}

fn detail(error: &anyhow::Error) -> String {
    match sakka_media::http_status(error) {
        Some(status) => format!("The storage answered with HTTP {status}."),
        None => IN_LOG.to_owned(),
    }
}
