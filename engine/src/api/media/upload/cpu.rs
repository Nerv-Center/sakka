//! Runs admitted upload CPU work off async workers and retains admission on cancellation.
//! The permit follows the data until storage and optional follow-up work finish.
//! An SVG is checked in a confined worker, and only a static verdict lets it continue.
//! A raster image is decoded and cleaned in a confined worker as well, so a
//! hostile image can end only that worker, never the server. Other files are
//! stored as they came.

use axum::body::Bytes;
use sha2::{Digest, Sha256};
use tokio::sync::OwnedSemaphorePermit;

use crate::api::ApiError;
use crate::api::media::validation::validate_magic_bytes;
use crate::compiler_process::CompileError;
use crate::compiler_process::raster::CleanOutcome;
use crate::compiler_process::supervisor::{CancelSignal, CompilerService};

/// The extensions `baitai_media::sanitize_image` decodes. Any other name it
/// returns unchanged, so only these names go to a worker.
const RASTER_EXTENSIONS: [&str; 10] = [
    "jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff", "ico", "avif",
];

/// Whether `sanitize_image` would decode `filename`: it takes the text after
/// the last `.`, lower-cased.
fn is_raster_name(filename: &str) -> bool {
    let extension = filename.rsplit('.').next().unwrap_or("").to_lowercase();
    RASTER_EXTENSIONS.contains(&extension.as_str())
}

#[cfg(test)]
mod raster_tests;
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
    raster: CompilerService,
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
        let data = if is_raster_name(&filename) {
            match raster.clean_image(data.clone(), &filename, CancelSignal::default()) {
                Ok(CleanOutcome::Cleaned(clean)) => {
                    tracing::debug!(
                        "sanitized image: {} ({} → {} bytes)",
                        filename,
                        data.len(),
                        clean.len()
                    );
                    Bytes::from(clean)
                }
                Ok(CleanOutcome::Unchanged) => data,
                Ok(CleanOutcome::Refused(reason)) => {
                    return Err(ApiError::bad_request(format!(
                        "image sanitization failed for '{filename}': {reason}"
                    )));
                }
                Err(error) => return Err(raster_refusal(&filename, data.len(), error)),
            }
        } else {
            data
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

/// What the uploader gets when the worker did not finish cleaning an image.
/// A file the worker could not finish is refused. A full or slow pool answers
/// 503 so the upload can be repeated; a pool that cannot start workers or has
/// been stopped answers 503 as unavailable.
fn raster_refusal(filename: &str, size: usize, error: CompileError) -> ApiError {
    match error {
        CompileError::ResourceLimit
        | CompileError::OutputLimit
        | CompileError::WorkerFailed(_)
        | CompileError::Protocol(_)
        | CompileError::InvalidInput(_)
        | CompileError::InputLimit => {
            tracing::warn!(reason = %error, size, "image cleaning failed");
            ApiError::bad_request(format!("Image file '{filename}' could not be processed"))
        }
        CompileError::Deadline | CompileError::Busy => {
            tracing::warn!(reason = %error, size, "image processing is busy");
            ApiError::service_unavailable("Image processing is busy. Try again.")
        }
        CompileError::Source(_)
        | CompileError::Cancelled
        | CompileError::IsolationUnavailable(_) => {
            tracing::error!(reason = %error, size, "image processing is unavailable");
            ApiError::service_unavailable("Image processing is unavailable.")
        }
    }
}
