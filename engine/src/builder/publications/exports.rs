//! Reconciles fixed Portal exports only after public generation activation.
//! Retrying is idempotent and never reads a newer private draft.

use anyhow::{Result, ensure};
use sakka_db::publications::{self, Input, Operation};
use std::{fs, path::Path};

pub(super) async fn plan(
    pool: &sakka_db::Pool,
    op: &Operation,
    project: &Path,
) -> Result<Option<(std::path::PathBuf, Vec<u8>)>> {
    if op.resource_kind != "space_portal" {
        return Ok(None);
    }
    let Input::SpacePortal(snapshot) = publications::input(pool, op).await? else {
        unreachable!()
    };
    if let Some(generation) = op.generation.as_deref()
        && sakka_db::space_exports::get(pool, generation)
            .await?
            .is_some_and(|receipt| {
                receipt
                    .snapshots
                    .portals
                    .iter()
                    .any(|p| p.space == snapshot.space)
            })
    {
        // The generation receipt already finalized the versioned export,
        // including portable identities. Do not replace it with legacy JSON.
        return Ok(None);
    }
    let project = project.to_path_buf();
    let (path, bytes) = tokio::task::spawn_blocking(move || prepare(&project, &snapshot)).await??;
    Ok(Some((path, bytes)))
}

fn prepare(
    project: &Path,
    snapshot: &sakka_content::space_portal::PortalSnapshot,
) -> Result<(std::path::PathBuf, Vec<u8>)> {
    snapshot.draft.validate(&snapshot.space)?;
    let content = project.join("content").canonicalize()?;
    let owner = content.join(&snapshot.space);
    ensure!(
        !fs::symlink_metadata(&owner)?.file_type().is_symlink(),
        "Portal owner directory must not be a symbolic link"
    );
    let owner = owner.canonicalize()?;
    ensure!(
        owner.parent() == Some(content.as_path()),
        "Portal export escaped its content directory"
    );
    let destination = owner.join("_portal.json");
    if let Ok(metadata) = fs::symlink_metadata(&destination) {
        ensure!(
            metadata.is_file() && !metadata.file_type().is_symlink(),
            "Portal export must be a regular file"
        );
    }
    let bytes = serde_json::to_vec(&snapshot.draft.document)?;
    ensure!(bytes.len() <= 1024 * 1024, "Portal export exceeds 1 MiB");
    Ok((destination, bytes))
}
