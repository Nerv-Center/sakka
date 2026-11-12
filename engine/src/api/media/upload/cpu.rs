//! Runs admitted upload CPU work off async workers and retains admission on cancellation.
//! The permit follows the data until storage and optional follow-up work finish.
//! An SVG is checked in a confined worker, and only a static verdict lets it continue.

use axum::body::Bytes;
use sha2::{Digest, Sha256};
use tokio::sync::OwnedSemaphorePermit;

use crate::api::ApiError;
use crate::api::media::validation::validate_magic_bytes;
use crate::compiler_process::CompileError;
use crate::compiler_process::supervisor::{CancelSignal, CompilerService};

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
    svg: CompilerService,
) -> Result<(Bytes, String, OwnedSemaphorePermit), ApiError> {
    let (result, permit) = run(permit, move || {
        validate_magic_bytes(&data, &filename)?;
        if filename.to_lowercase().ends_with(".svg") {
            match svg.validate_svg(data.clone(), CancelSignal::default()) {
                Ok(true) => {}
                Ok(false) => {
                    return Err(ApiError::bad_request(format!(
                        "SVG file '{filename}' contains unsupported or active content"
                    )));
                }
                Err(error) => return Err(svg_refusal(&filename, data.len(), error)),
            }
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

/// What the uploader gets when the worker gave no verdict. Each case stops the
/// upload: a file the worker could not finish is refused, and a pool that cannot
/// take the file answers 503 so the upload can be repeated.
fn svg_refusal(filename: &str, size: usize, error: CompileError) -> ApiError {
    match error {
        CompileError::ResourceLimit
        | CompileError::OutputLimit
        | CompileError::WorkerFailed(_)
        | CompileError::Protocol(_)
        | CompileError::InvalidInput(_)
        | CompileError::InputLimit => {
            tracing::warn!(reason = %error, size, "SVG validation failed");
            ApiError::bad_request(format!("SVG file '{filename}' could not be validated"))
        }
        CompileError::Deadline | CompileError::Busy => {
            tracing::warn!(reason = %error, size, "SVG validation is busy");
            ApiError::service_unavailable("SVG validation is busy. Try again.")
        }
        CompileError::Source(_)
        | CompileError::Cancelled
        | CompileError::IsolationUnavailable(_) => {
            tracing::error!(reason = %error, size, "SVG validation is unavailable");
            ApiError::service_unavailable("SVG validation is unavailable.")
        }
    }
}
