//! Keep storage failures private while returning actionable authoring conflicts.
use crate::api::ApiError;

pub(crate) fn mutation(error: anyhow::Error) -> ApiError {
    if let Some(storage) = sakka_db::classify_storage_failure(&error) {
        return match storage {
            sakka_db::StorageFailure::Conflict(message) => ApiError::conflict(message),
            sakka_db::StorageFailure::Internal => ApiError::from(error),
        };
    }
    // These functions return explicit domain validation failures separately
    // from SQLx errors. JSON decoding and serialization errors remain internal.
    if error.is::<serde_json::Error>() || error.is::<sakka_content::dates::ParseError>() {
        return ApiError::from(error);
    }
    ApiError::conflict(error)
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;

    #[test]
    fn parse_errors_stay_internal() {
        let error = super::mutation(anyhow::Error::new(sakka_content::dates::ParseError));
        assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }
}
