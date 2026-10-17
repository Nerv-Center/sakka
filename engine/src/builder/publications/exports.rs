//! Reconciles fixed Portal exports only after public generation activation.
//! Retrying is idempotent and never reads a newer private draft.

use anyhow::{Context, Result, ensure};
use sakka_db::publications::{self, Input, Operation};
use std::{fs, io::Write, path::Path};

pub(super) async fn finalize(pool: &sakka_db::Pool, op: &Operation, project: &Path) -> Result<()> {
    if op.resource_kind != "space_portal" {
        return Ok(());
    }
    let Input::SpacePortal(snapshot) = publications::input(pool, op).await? else {
        unreachable!()
    };
    if let Some(generation) = op.generation.as_deref() {
        if sakka_db::space_exports::get(pool, generation)
            .await?
            .is_some_and(|receipt| receipt.portals.iter().any(|p| p.space == snapshot.space))
        {
            // The generation receipt already finalized the versioned export,
            // including portable identities. Do not replace it with legacy JSON.
            return Ok(());
        }
    }
    let project = project.to_path_buf();
    tokio::task::spawn_blocking(move || write(&project, &snapshot)).await??;
    Ok(())
}

fn write(project: &Path, snapshot: &sakka_content::space_portal::PortalSnapshot) -> Result<()> {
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
    let temporary = owner.join(format!("_portal-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| -> Result<()> {
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, &destination)
            .context("Could not finalize the activated Portal export")?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}
