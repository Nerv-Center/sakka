//! Runs local variants and video probes under the upload's existing admission.
//! One task owns one shared source buffer; no unbounded conversion queue is created.

use axum::body::Bytes;
use sakka_media::{MediaBackend, UploadNewError};
use std::sync::Arc;

use super::{UploadAdmission, cpu};
use crate::api::ApiError;
use crate::compiler_process::CompileError;
use crate::compiler_process::raster::WebpOutcome;
use crate::compiler_process::supervisor::{CancelSignal, CompilerService};
use sakka_db::media::uploads::Claim;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Options {
    pub webp: Option<baitai_media::ConvertConfig>,
    pub thumbnail: bool,
    pub probe: bool,
}

pub(super) async fn schedule(
    admission: UploadAdmission,
    source: Bytes,
    backend: Arc<dyn MediaBackend>,
    name: String,
    options: Options,
    mut claim: Claim,
    raster: CompilerService,
) -> Result<(), ApiError> {
    if options.webp.is_none() && !options.thumbnail && !options.probe {
        claim.finish().await?;
        return Ok(());
    }
    tokio::spawn(async move {
        let UploadAdmission {
            permit,
            destination: _destination,
        } = admission;
        let source_name = name.clone();
        let result = cpu::run(permit, move || {
            let webp = options.webp.as_ref().and_then(|config| {
                webp_variant(
                    raster.webp_variant(
                        source.clone(),
                        config.webp_quality,
                        CancelSignal::default(),
                    ),
                    &source_name,
                )
            });
            let thumbnail = options
                .thumbnail
                .then(|| {
                    baitai_media::video::extract_thumbnail(&source, 1.0)
                        .ok()
                        .flatten()
                })
                .flatten();
            let probe_json = options
                .probe
                .then(|| {
                    baitai_media::video::probe(&source, &source_name)
                        .and_then(|probe| serde_json::to_string(&probe).ok())
                })
                .flatten();
            (webp, thumbnail, probe_json)
        })
        .await;
        let Ok(((webp, thumbnail, probe_json), _permit)) = result else {
            tracing::error!("Media follow-up worker failed for '{name}'");
            return;
        };
        if let Err(error) =
            write_outputs(&mut claim, backend.as_ref(), &name, webp, thumbnail).await
        {
            tracing::error!("Media follow-up outcome uncertain for '{name}': {error}");
            // The original is not in doubt. Whoever uses its name again must
            // expect the version that may still arrive.
            if let Err(error) = claim.record_versions().await {
                tracing::error!("Failed to record a possible variant of '{name}': {error}");
                return;
            }
        }
        let result: anyhow::Result<()> = async {
            // The active claim prevents delete/reuse during external writes.
            // The short final transaction fences metadata against its token.
            let mut transaction = claim.transaction().await?;
            if let Some(json) = probe_json {
                sakka_db::media::set_probe_json(&mut **transaction, &name, &json).await?;
            }
            claim.release(&mut transaction, true).await?;
            transaction.commit().await?;
            claim.committed();
            Ok(())
        }
        .await;
        if let Err(error) = result {
            tracing::error!("Failed to complete media follow-up for '{name}': {error}");
        }
    });
    Ok(())
}

/// The WebP variant to store, if any. Every failure is logged; a variant not
/// smaller than its source is the common case and is not.
fn webp_variant(result: Result<WebpOutcome, CompileError>, name: &str) -> Option<Vec<u8>> {
    match result {
        Ok(WebpOutcome::Variant(webp)) => Some(webp),
        Ok(WebpOutcome::NotSmaller) => None,
        Ok(WebpOutcome::Refused(reason)) => {
            tracing::warn!(reason, name, "WebP variant failed");
            None
        }
        Err(error) => {
            tracing::warn!(reason = %error, name, "WebP variant failed");
            None
        }
    }
}

/// Store a version in place of one that an earlier file of the name may have
/// left. The claim on the name keeps every other writer away. A storage in a
/// folder does not overwrite a file, so the old one is deleted first.
async fn replace(
    backend: &dyn MediaBackend,
    path: &str,
    data: &[u8],
    content_type: &str,
) -> anyhow::Result<sakka_media::MediaEntry> {
    backend.delete(path).await?;
    backend.upload(path, data, content_type).await
}

async fn write_outputs(
    claim: &mut Claim,
    backend: &dyn MediaBackend,
    name: &str,
    webp: Option<Vec<u8>>,
    thumbnail: Option<Vec<u8>>,
) -> anyhow::Result<()> {
    let variants = [
        (
            sakka_media::variants::image_variant_paths(name).webp,
            webp,
            "image/webp",
        ),
        (
            sakka_media::variants::thumbnail_path(name),
            thumbnail,
            "image/jpeg",
        ),
    ];
    for (path, data, content_type) in variants {
        let Some(data) = data else {
            continue;
        };
        claim.storage_started();
        let written = if claim.retained() {
            replace(backend, &path, &data, content_type)
                .await
                .map_err(UploadNewError::Unknown)
        } else {
            backend.upload_new(&path, &data, content_type).await
        };
        match written {
            Ok(_) | Err(UploadNewError::Conflict) => {
                claim.storage_confirmed();
            }
            Err(UploadNewError::Rejected(error)) => {
                claim.storage_confirmed();
                tracing::error!("Media variant for '{name}' rejected: {error}");
            }
            Err(UploadNewError::Unknown(error)) => return Err(error),
        }
    }
    Ok(())
}
