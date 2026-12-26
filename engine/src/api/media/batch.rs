//! Status and body of a batch media request whose files succeed or fail one by one.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

use super::BulkDeleteFailure;

/// A batch answer: its status, the summary sent as `error` when the
/// status is not 200, and the per-file result.
pub struct BatchReply<T> {
    pub status: StatusCode,
    pub error: Option<String>,
    pub body: T,
}

impl<T: Serialize> IntoResponse for BatchReply<T> {
    fn into_response(self) -> Response {
        #[derive(Serialize)]
        struct Body<'a, T> {
            #[serde(skip_serializing_if = "Option::is_none")]
            error: Option<&'a str>,
            #[serde(flatten)]
            body: &'a T,
        }

        (
            self.status,
            Json(Body {
                error: self.error.as_deref(),
                body: &self.body,
            }),
        )
            .into_response()
    }
}

/// The failure of a file that comes after one whose storage request was cut
/// off. Its own request would wait as long, so none is sent.
pub(super) fn not_tried(filename: &str) -> BulkDeleteFailure {
    BulkDeleteFailure::new(
        filename.to_owned(),
        StatusCode::INTERNAL_SERVER_ERROR,
        "Not tried. The storage stopped answering.",
    )
}

/// "1 file was", "2 files were".
pub(super) fn files_were(count: usize) -> String {
    match count {
        1 => "1 file was".into(),
        _ => format!("{count} files were"),
    }
}

/// Status and summary of a batch that changed `changed` files, left
/// `diverged` files changed in storage with their rows unchanged, and
/// failed the files in `failed`.
pub(super) fn status(
    changed: usize,
    diverged: usize,
    verb: &str,
    storage_error: Option<String>,
    failed: &[BulkDeleteFailure],
) -> (StatusCode, Option<String>) {
    if let Some(message) = storage_error {
        return (StatusCode::INTERNAL_SERVER_ERROR, Some(message));
    }
    if diverged > 0 {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Some(format!(
                "{} {verb} in storage but the media database could not be updated. Run a media resync to reconcile.",
                files_were(diverged)
            )),
        );
    }
    if changed > 0 || failed.is_empty() {
        return (StatusCode::OK, None);
    }

    let status = if failed.iter().any(|failure| failure.status >= 500) {
        StatusCode::INTERNAL_SERVER_ERROR
    } else {
        StatusCode::from_u16(failed[0].status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
    };
    (
        status,
        Some(format!(
            "{} file{} could not be {verb}: {}",
            failed.len(),
            if failed.len() == 1 { "" } else { "s" },
            failed[0].error
        )),
    )
}
