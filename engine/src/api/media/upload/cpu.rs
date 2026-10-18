//! Runs admitted upload CPU work off async workers and retains admission on cancellation.
//! The permit follows the data until storage and optional follow-up work finish.

use axum::body::Bytes;
use sha2::{Digest, Sha256};
use tokio::sync::OwnedSemaphorePermit;

use crate::api::ApiError;
use crate::api::media::validation::{validate_magic_bytes, validate_svg_safe};

#[cfg(test)]
mod tests;

pub(super) async fn run<T: Send + 'static>(
    permit: OwnedSemaphorePermit,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<(T, OwnedSemaphorePermit), tokio::task::JoinError> {
    tokio::task::spawn_blocking(move || {
        let result = work();
        (result, permit)
    })
    .await
}

pub(super) async fn prepare(
    permit: OwnedSemaphorePermit,
    data: Bytes,
    filename: String,
) -> Result<(Bytes, String, OwnedSemaphorePermit), ApiError> {
    let (result, permit) = run(permit, move || {
        validate_magic_bytes(&data, &filename)?;
        if filename.to_lowercase().ends_with(".svg") {
            validate_svg_safe(&data, &filename)?;
        }
        let data = match sakka_media::convert::sanitize_image(&data, &filename) {
            Ok(Some(clean)) => {
                tracing::debug!(
                    "sanitized image: {} ({} → {} bytes)",
                    filename,
                    data.len(),
                    clean.len()
                );
                Bytes::from(clean)
            }
            Ok(None) => data,
            Err(error) => {
                return Err(ApiError::bad_request(format!(
                    "image sanitization failed for '{filename}': {error}"
                )));
            }
        };
        let sha256 = Sha256::digest(&data)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        Ok((data, sha256))
    })
    .await
    .map_err(|error| ApiError::internal(format!("Media validation worker failed: {error}")))?;
    let (data, sha256) = result?;
    Ok((data, sha256, permit))
}
