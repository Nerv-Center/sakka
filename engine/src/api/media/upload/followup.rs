//! Runs local variants and video probes under the upload's existing admission.
//! One task owns one shared source buffer; no unbounded conversion queue is created.

use axum::body::Bytes;
use sakka_media::{MediaBackend, UploadNewError};
use std::sync::Arc;
use tokio::sync::OwnedSemaphorePermit;

use super::cpu;
use crate::api::ApiError;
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
    permit: OwnedSemaphorePermit,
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
        let source_name = name.clone();
        let result = cpu::run(permit, move || {
            let webp = options.webp.as_ref().and_then(|config| {
                match raster.webp_variant(
                    source.clone(),
                    config.webp_quality,
                    CancelSignal::default(),
                ) {
                    Ok(webp) => webp,
                    Err(error) => {
                        tracing::warn!(reason = %error, name = %source_name, "WebP variant failed");
                        None
                    }
                }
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
            if let Err(error) = claim.uncertain().await {
                tracing::error!("Failed to retain uncertain media authority for '{name}': {error}");
            }
            return;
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
        match backend.upload_new(&path, &data, content_type).await {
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
