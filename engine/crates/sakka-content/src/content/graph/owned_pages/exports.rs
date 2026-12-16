//! Bounded, fixed-name exports for CLI rendering without an authoring database.
use super::*;
use crate::navigation::identity::{NavigationExport, SpacePageExport};
use std::io::Read;

impl ContentGraph {
    pub(in crate::content::graph) fn load_owned_exports(
        &mut self,
        content_dir: &Path,
    ) -> Result<()> {
        let spaces = self
            .spaces()
            .into_iter()
            .map(|(_, space)| space.slug.clone())
            .collect::<Vec<_>>();
        let snapshots = Self::read_owned_exports(content_dir, &spaces)?;
        self.set_owned_snapshots(snapshots)
    }

    /// Read bounded authoring exports for known owners without compiling or
    /// scanning articles. The caller must separately enforce database ownership.
    pub fn read_owned_exports(content_dir: &Path, spaces: &[String]) -> Result<OwnedSnapshots> {
        if !present(content_dir)? {
            return Ok(OwnedSnapshots::default());
        }
        let content = content_dir.canonicalize()?;
        let mut snapshots = OwnedSnapshots::default();
        let mut references = HashMap::new();
        let mut total = 0usize;
        let mut files = 0usize;
        for space in spaces {
            anyhow::ensure!(
                crate::page_document::valid_identifier(space),
                "Invalid export owner"
            );
            let owner = content_dir.join(space);
            let portal = owner.join("_portal.json");
            if present(&portal)? {
                check_owner(&owner, &content)?;
                let (_, export) = crate::navigation::identity::read_portal_export(
                    &read(&portal, &mut total, &mut files)?,
                    space,
                )?;
                if let Some(export) = export {
                    merge(&mut references, export.references)?;
                    snapshots.portals.push(export.portal);
                }
            }
            let nav = owner.join("_navigation.json");
            if present(&nav)? {
                check_owner(&owner, &content)?;
                let bytes = read(&nav, &mut total, &mut files)?;
                let export: NavigationExport = serde_json::from_slice(&bytes)?;
                anyhow::ensure!(
                    export.version == 1 && &export.navigation.space == space,
                    "Invalid navigation export owner or version"
                );
                merge(&mut references, export.references)?;
                snapshots.navigation.push(export.navigation);
            }
            let pages = owner.join("_pages");
            if !present(&pages)? {
                continue;
            }
            check_owner(&owner, &content)?;
            anyhow::ensure!(
                !std::fs::symlink_metadata(&pages)?.file_type().is_symlink()
                    && pages.canonicalize()?.parent() == Some(owner.canonicalize()?.as_path()),
                "Page exports escaped their owner"
            );
            for entry in std::fs::read_dir(&pages)? {
                let entry = entry?;
                let path = entry.path();
                anyhow::ensure!(
                    path.extension().and_then(|v| v.to_str()) == Some("json"),
                    "Unexpected file in page exports"
                );
                let key = ContentKey::try_from(
                    path.file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_owned(),
                )?;
                anyhow::ensure!(
                    path.file_stem().and_then(|s| s.to_str()) == Some(key.as_str()),
                    "Page export name must be a canonical identity"
                );
                let export: SpacePageExport =
                    serde_json::from_slice(&read(&path, &mut total, &mut files)?)?;
                anyhow::ensure!(
                    export.version == 1 && export.page.key == key && &export.page.space == space,
                    "Invalid page export owner, identity or version"
                );
                merge(&mut references, export.references)?;
                snapshots.pages.push(export.page);
            }
        }
        snapshots.references = references.into_values().collect();
        Ok(snapshots)
    }
}
fn present(path: &Path) -> std::io::Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}
fn merge(
    target: &mut HashMap<ContentKey, ReferenceAddress>,
    entries: Vec<ReferenceAddress>,
) -> Result<()> {
    anyhow::ensure!(entries.len() <= 10000, "Too many exported references");
    for entry in entries {
        entry.validate_exported()?;
        if let Some(previous) = target.get(&entry.key) {
            anyhow::ensure!(
                previous == &entry,
                "Conflicting exported reference mappings"
            );
        } else {
            target.insert(entry.key.clone(), entry);
        }
    }
    Ok(())
}
fn check_owner(owner: &Path, content: &Path) -> Result<()> {
    anyhow::ensure!(
        !std::fs::symlink_metadata(owner)?.file_type().is_symlink()
            && owner.canonicalize()?.parent() == Some(content),
        "Owned exports escaped their content directory"
    );
    Ok(())
}
fn read(path: &Path, total: &mut usize, files: &mut usize) -> Result<Vec<u8>> {
    let meta = std::fs::symlink_metadata(path)?;
    anyhow::ensure!(
        meta.is_file() && !meta.file_type().is_symlink(),
        "Owned exports must be regular files"
    );
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    *total += bytes.len();
    *files += 1;
    anyhow::ensure!(
        bytes.len() <= 1024 * 1024 && *total <= 64 * 1024 * 1024 && *files <= 10000,
        "Owned exports exceed build limits"
    );
    Ok(bytes)
}
