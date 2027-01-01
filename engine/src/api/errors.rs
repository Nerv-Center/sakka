//! Preserve the public API error envelope while keeping internal diagnostics private.
use crate::api::auth_core;
use axum::{http::StatusCode, response::IntoResponse};

#[derive(Debug)]
pub struct ApiError(pub(super) StatusCode, pub(super) String);

impl ApiError {
    /// Expose the response code without exposing its diagnostic context.
    pub fn status(&self) -> StatusCode {
        self.0
    }

    pub fn not_found(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::NOT_FOUND, msg.to_string())
    }

    pub fn conflict(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::CONFLICT, msg.to_string())
    }

    pub fn forbidden(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::FORBIDDEN, msg.to_string())
    }

    pub fn bad_request(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::BAD_REQUEST, msg.to_string())
    }

    pub fn internal(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, msg.to_string())
    }

    /// A 500 whose cause stays in the server log. `message` is what the person
    /// sees; `detail` names internal tables, files and errors they cannot act on.
    pub fn internal_logged(message: &str, detail: impl std::fmt::Display) -> Self {
        tracing::error!(%detail, "{}", message);
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, message.to_string())
    }

    /// A 500 for a failure inside the server. The cause goes to the server log.
    pub fn internal_fault(detail: impl std::fmt::Display) -> Self {
        Self::internal_logged(
            "Something went wrong on the server. Try again; if it repeats, check the server log.",
            detail,
        )
    }

    /// [`ApiError::internal_fault`] for a failed database statement. `error` stays
    /// typed, so a statement refused for a text of the request is a 400.
    pub fn database_fault(what: &'static str, error: impl Into<anyhow::Error>) -> Self {
        let error = error.into().context(what);
        if sakka_db::is_unstorable_text(&error) {
            return Self::from(error);
        }
        Self::internal_fault(format!("{error:#}"))
    }

    /// A 503 for a credential the database could not check; the cause goes
    /// to the server log. Not a 401: clients read 401 as signed out, and a
    /// failed lookup says nothing about the credential.
    pub fn credential_check_unavailable(detail: impl std::fmt::Display) -> Self {
        tracing::error!(%detail, "Cannot check the presented credential");
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "credential check unavailable".to_string(),
        )
    }

    pub fn gateway_timeout(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::GATEWAY_TIMEOUT, msg.to_string())
    }

    pub fn too_many_requests() -> Self {
        ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            "too many requests, try again later".to_string(),
        )
    }

    pub fn service_unavailable(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::SERVICE_UNAVAILABLE, msg.to_string())
    }

    /// Convert a portable `AuthError` to the framework-specific `ApiError`
    /// with the appropriate HTTP status code.
    pub fn from_auth(e: auth_core::AuthError) -> Self {
        match e {
            auth_core::AuthError::InvalidCredentials => {
                ApiError(StatusCode::UNAUTHORIZED, e.to_string())
            }
            auth_core::AuthError::InsufficientRole(_) => {
                ApiError(StatusCode::FORBIDDEN, e.to_string())
            }
            auth_core::AuthError::Validation(_) => ApiError(StatusCode::BAD_REQUEST, e.to_string()),
            auth_core::AuthError::Internal(_) => {
                ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
            }
        }
    }

    pub fn payload_too_large(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::PAYLOAD_TOO_LARGE, msg.to_string())
    }

    pub fn insufficient_storage(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::INSUFFICIENT_STORAGE, msg.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        (self.0, serde_json::json!({ "error": self.1 }).to_string()).into_response()
    }
}

impl<E: Into<anyhow::Error>> From<E> for ApiError {
    fn from(err: E) -> Self {
        let err = err.into();
        // The text came with the request, in its query or its body.
        if sakka_db::is_unstorable_text(&err) {
            tracing::warn!("Refused a text with a NUL character: {err:#}");
            return Self::bad_request(
                "The request contains a NUL character, which cannot be stored.",
            );
        }
        // Log full error (with paths) server-side for debugging
        tracing::error!("API error: {:#}", err);
        // Return generic message — never leak internal paths to clients
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Internal server error".to_string(),
        )
    }
}

/// Preserve the authentication error envelope used by API clients.
pub(super) fn unauthorized_response() -> axum::response::Response {
    (
        StatusCode::UNAUTHORIZED,
        serde_json::json!({ "error": "invalid or missing token" }).to_string(),
    )
        .into_response()
}

/// The credential is valid but belongs to another user than the one the
/// request names in `X-Sakka-Expected-User`.
pub(super) fn user_changed_response() -> axum::response::Response {
    (
        StatusCode::UNAUTHORIZED,
        serde_json::json!({ "error": "A different user is signed in.", "code": "user_changed" })
            .to_string(),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_fault_hides_the_detail_from_the_client() {
        let error = ApiError::internal_fault("space_permissions lookup failed: no such table");
        assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            error.1,
            "Something went wrong on the server. Try again; if it repeats, check the server log."
        );
        assert!(!error.1.contains("space_permissions"));
    }
}
