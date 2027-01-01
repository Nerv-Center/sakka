//! Stable authoring errors preserve HTTP status without disclosing storage details.
use crate::builder::BuildQueue;
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use sakka_db::post_documents::DocumentError;
use std::sync::Arc;
/// Only the document editor can go on with the post.
pub(crate) const OPEN_IN_EDITOR: &str = "Open this post in the editor to publish or schedule it.";
/// A publication of the post waits for its build or is built.
pub(crate) const PUBLISHING: &str = "This post is being published. Try again in a moment.";

#[derive(Debug)]
pub(crate) struct AuthoringError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}
impl AuthoringError {
    pub(crate) fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }
    pub(crate) fn credential_revoked() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "credential_revoked",
            "Session is no longer valid. Sign in again.",
        )
    }
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid", message)
    }
}
impl IntoResponse for AuthoringError {
    fn into_response(self) -> Response {
        let mut response = (
            self.status,
            Json(serde_json::json!({"code":self.code,"error":self.message})),
        )
            .into_response();
        response.headers_mut().insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("no-store"),
        );
        response
    }
}
impl From<DocumentError> for AuthoringError {
    fn from(error: DocumentError) -> Self {
        match error {
            DocumentError::CredentialRevoked => Self::credential_revoked(),
            DocumentError::Denied => {
                Self::new(StatusCode::FORBIDDEN, "denied", "Document access denied")
            }
            DocumentError::Missing => {
                Self::new(StatusCode::NOT_FOUND, "missing", "Document not found")
            }
            DocumentError::Conflict | DocumentError::PublicationChanged => Self::new(
                StatusCode::CONFLICT,
                "conflict",
                "Document changed. Reload before saving.",
            ),
            DocumentError::QueueFull => Self::new(
                StatusCode::CONFLICT,
                "publication_queue_full",
                "Too many posts are waiting to be published. Try again in a moment.",
            ),
            DocumentError::AddressInUse => Self::new(
                StatusCode::CONFLICT,
                "address_in_use",
                "This address is already in use. Change the slug in Settings.",
            ),
            DocumentError::InUse => Self::new(
                StatusCode::CONFLICT,
                "in_use",
                "Other pages or menus link to this post. Remove those links first.",
            ),
            DocumentError::Expired => Self::new(
                StatusCode::CONFLICT,
                "expired",
                "Table snapshot expired. Refresh the table or import it once.",
            ),
            DocumentError::SourceChanged => Self::new(
                StatusCode::CONFLICT,
                "source_changed",
                "Table source changed. Refresh the table.",
            ),
            DocumentError::Limit => Self::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "limit",
                "Document limit exceeded",
            ),
            DocumentError::InvalidLegacy => {
                Self::invalid("Invalid legacy source. Download the source to repair it.")
            }
            DocumentError::Invalid(message) => Self::invalid(message),
            DocumentError::FileChanged => Self::new(
                StatusCode::CONFLICT,
                "file_changed",
                "File changed. Reload before saving.",
            ),
            DocumentError::LiveChanged => {
                Self::new(StatusCode::CONFLICT, "live_changed", "Live copy changed")
            }
            DocumentError::NotPublished => Self::new(
                StatusCode::CONFLICT,
                "not_published",
                "Post is not published",
            ),
            DocumentError::PublishingInProgress => {
                Self::new(StatusCode::CONFLICT, "publishing_in_progress", PUBLISHING)
            }
            DocumentError::FileBeingRenamed => Self::new(
                StatusCode::CONFLICT,
                "file_being_renamed",
                "A file in this post is being renamed. Try again in a moment.",
            ),
            DocumentError::Withdrawn => {
                Self::new(StatusCode::CONFLICT, "withdrawn", OPEN_IN_EDITOR)
            }
            DocumentError::CrossSpaceMove => Self::new(
                StatusCode::CONFLICT,
                "cross_space_move",
                "Cannot move a post across spaces",
            ),
            DocumentError::UnsupportedSource(message) => Self::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "unsupported_source",
                message,
            ),
            DocumentError::Storage(error) if sakka_db::is_unstorable_text(&error) => {
                Self::invalid("The post contains a NUL character, which cannot be stored.")
            }
            DocumentError::Storage(_) => Self::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "Document storage failed. Try again.",
            ),
        }
    }
}

/// Request the build of the publications that a write was refused for, and say
/// whether it was refused for any. They can wait without a build: the worker
/// stops when it cannot open the output, and the refused write requests none.
/// A build that runs goes on to what waits, so none is requested then.
/// Pass only a refusal that somebody who may write the post gets.
pub(crate) fn request_awaited_build(queue: &Arc<BuildQueue>, refusal: &DocumentError) -> bool {
    let awaited = matches!(
        refusal,
        DocumentError::PublishingInProgress | DocumentError::QueueFull
    );
    if awaited && !queue.is_running() {
        queue.build_background();
    }
    awaited
}

/// The answer to a refused write of the document editor, see
/// [`request_awaited_build`].
pub(crate) fn refuse_action(queue: &Arc<BuildQueue>, error: DocumentError) -> AuthoringError {
    request_awaited_build(queue, &error);
    error.into()
}

impl From<crate::api::ApiError> for AuthoringError {
    fn from(error: crate::api::ApiError) -> Self {
        let mut mapped = match error.status() {
            StatusCode::UNAUTHORIZED => Self::credential_revoked(),
            StatusCode::FORBIDDEN => Self::new(StatusCode::FORBIDDEN, "denied", ""),
            StatusCode::NOT_FOUND => Self::new(StatusCode::NOT_FOUND, "missing", ""),
            StatusCode::CONFLICT => Self::new(StatusCode::CONFLICT, "conflict", ""),
            StatusCode::BAD_REQUEST => Self::invalid(""),
            StatusCode::PAYLOAD_TOO_LARGE => Self::new(StatusCode::PAYLOAD_TOO_LARGE, "limit", ""),
            _ => Self::new(StatusCode::SERVICE_UNAVAILABLE, "unavailable", ""),
        };
        mapped.message = error.1;
        mapped
    }
}
