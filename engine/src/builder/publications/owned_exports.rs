//! Fixed-path exports from generation-pinned snapshots. Existing unrecognized
//! files are conflicts, and a retry never consults mutable authoring drafts.
//! A document that links to content the build left out keeps its previous
//! file: its export could not carry that content's reference, which breaks
//! the identifier rule the export readers check.
use anyhow::{Context, Result, ensure};
use sakka_content::navigation::{
    ContentKey, Destination, LinkDestination, SpaceSelector,
    identity::{
        ContentKind, NavigationExport, OwnedSnapshots, PortalExport, ReferenceAddress,
        SpacePageExport, read_portal_export,
    },
};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

#[cfg(test)]
pub(in crate::builder) fn finalize_snapshot(
    project: &Path,
    snapshots: &OwnedSnapshots,
    left_out: &HashSet<ContentKey>,
) -> Result<()> {
    let prepared = prepare(project, snapshots, left_out)?;
    for (path, bytes) in prepared.writes {
        write(&path, &bytes)?;
    }
    for path in prepared.removals {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// Write the exports and remove stale ones. Returns the export files kept at
/// their previous version, relative to the content directory.
pub(in crate::builder) async fn apply_snapshot(
    operation: &crate::mutation_store::operation::Operation,
    project: &Path,
    snapshots: OwnedSnapshots,
    left_out: HashSet<ContentKey>,
) -> Result<Vec<String>> {
    let project = project.to_owned();
    let kept = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = kept.clone();
    operation
        .change(move |journal| {
            let project = project.canonicalize()?;
            let prepared = prepare(&project, &snapshots, &left_out)?;
            for (path, bytes) in prepared.writes {
                journal.write(path.strip_prefix(&project)?, &bytes)?;
            }
            for path in prepared.removals {
                journal.remove(path.strip_prefix(&project)?)?;
            }
            *record.lock().expect("kept exports lock") = prepared.kept;
            Ok(())
        })
        .await
        .map_err(super::mutation_error)?;
    let kept = std::mem::take(&mut *kept.lock().expect("kept exports lock"));
    Ok(kept)
}

pub(in crate::builder) fn validate(
    project: &Path,
    snapshots: &OwnedSnapshots,
    left_out: &HashSet<ContentKey>,
) -> Result<()> {
    prepare(project, snapshots, left_out).map(|_| ())
}

struct Prepared {
    writes: Vec<(PathBuf, Vec<u8>)>,
    removals: Vec<PathBuf>,
    /// Existing export files left at their previous version, relative to the
    /// content directory with forward slashes.
    kept: Vec<String>,
}
fn prepare(
    project: &Path,
    snapshots: &OwnedSnapshots,
    left_out: &HashSet<ContentKey>,
) -> Result<Prepared> {
    if snapshots.references.is_empty()
        && snapshots.portals.is_empty()
        && snapshots.pages.is_empty()
        && snapshots.navigation.is_empty()
    {
        return Ok(Prepared {
            writes: vec![],
            removals: vec![],
            kept: vec![],
        });
    }
    let content = project.join("content").canonicalize()?;
    let references: HashMap<_, _> = snapshots.references.iter().map(|r| (&r.key, r)).collect();
    ensure!(
        references.len() == snapshots.references.len(),
        "Duplicate exported identity"
    );
    let owners: HashMap<_, _> = snapshots
        .references
        .iter()
        .filter(|r| r.kind == ContentKind::Space)
        .map(|r| (r.slug.as_str(), &r.key))
        .collect();
    let mut prepared = Prepared {
        writes: vec![],
        removals: vec![],
        kept: vec![],
    };
    let mut wanted = HashSet::new();
    let mut total = 0usize;
    for portal in &snapshots.portals {
        portal.draft.validate(&portal.space)?;
        let owner = owner_path(&content, &portal.space)?;
        let owner_key = owners
            .get(portal.space.as_str())
            .context("Export owner identity is missing")?;
        let links = sakka_db::content_dependencies::document_links(&portal.draft.document)?;
        let path = owner.join("_portal.json");
        if keep_previous(&content, &path, owner_key, &links, left_out, &mut prepared)? {
            wanted.insert(path);
            continue;
        }
        let export = PortalExport {
            version: 4,
            portal: portal.clone(),
            references: select_references(&references, owner_key, None, &links)?,
        };
        let bytes = serde_json::to_vec(&export)?;
        bounded(&bytes, &mut total)?;
        wanted.insert(path.clone());
        prepared.writes.push((path, bytes));
    }
    for page in &snapshots.pages {
        page.draft.validate(&page.space)?;
        let owner = owner_path(&content, &page.space)?;
        let pages = owner.join("_pages");
        if let Some(meta) = metadata(&pages)? {
            ensure!(
                meta.is_dir() && !meta.file_type().is_symlink(),
                "Page export directory is not a regular directory"
            );
        }
        let path = pages.join(format!("{}.json", page.key.as_str()));
        let owner_key = owners
            .get(page.space.as_str())
            .context("Export owner identity is missing")?;
        let links = sakka_db::content_dependencies::document_links(&page.draft.document)?;
        if keep_previous(&content, &path, owner_key, &links, left_out, &mut prepared)? {
            wanted.insert(path);
            continue;
        }
        let export = SpacePageExport {
            version: 1,
            page: page.clone(),
            references: select_references(&references, owner_key, Some(&page.key), &links)?,
        };
        let bytes = serde_json::to_vec(&export)?;
        bounded(&bytes, &mut total)?;
        wanted.insert(path.clone());
        prepared.writes.push((path, bytes));
    }
    for navigation in &snapshots.navigation {
        navigation.draft.validate()?;
        let owner = owner_path(&content, &navigation.space)?;
        let owner_key = owners
            .get(navigation.space.as_str())
            .context("Export owner identity is missing")?;
        let links = navigation
            .draft
            .menus
            .values()
            .flatten()
            .map(|i| LinkDestination {
                target: i.target.clone(),
                section_id: i.section_id.clone(),
            })
            .collect::<Vec<_>>();
        let path = owner.join("_navigation.json");
        if keep_previous(&content, &path, owner_key, &links, left_out, &mut prepared)? {
            wanted.insert(path);
            continue;
        }
        let export = NavigationExport {
            version: 1,
            navigation: navigation.clone(),
            references: select_references(&references, owner_key, None, &links)?,
        };
        let bytes = serde_json::to_vec(&export)?;
        bounded(&bytes, &mut total)?;
        wanted.insert(path.clone());
        prepared.writes.push((path, bytes));
    }
    // Validate every existing file before writing or removing any of them.
    let mut existing_total = 0usize;
    let mut existing_files = 0usize;
    for space in owners.keys() {
        let owner = owner_path(&content, space)?;
        let portal = owner.join("_portal.json");
        if metadata(&portal)?.is_some() {
            let bytes = read_existing(&portal, &mut existing_total, &mut existing_files)?;
            let value: serde_json::Value = serde_json::from_slice(&bytes)?;
            if value.get("portal").is_some() {
                let export: PortalExport = serde_json::from_value(value)?;
                existing_owner(&export.references, &export.portal.space, owners[space])?;
                read_portal_export(&bytes, &export.portal.space)?;
            } else {
                read_portal_export(&bytes, space)?;
            }
            // Legacy filesystem Portals are retained when they have no DB row.
        }
        let navigation = owner.join("_navigation.json");
        if metadata(&navigation)?.is_some() {
            let export: NavigationExport = serde_json::from_slice(&read_existing(
                &navigation,
                &mut existing_total,
                &mut existing_files,
            )?)?;
            ensure!(export.version == 1, "Conflicting navigation export");
            existing_owner(&export.references, &export.navigation.space, owners[space])?;
            export.navigation.draft.validate()?;
            if !wanted.contains(&navigation) {
                prepared.removals.push(navigation);
            }
        }
        let pages = owner.join("_pages");
        if let Some(meta) = metadata(&pages)? {
            ensure!(
                meta.is_dir() && !meta.file_type().is_symlink(),
                "Page export directory is not a regular directory"
            );
            for entry in fs::read_dir(&pages)? {
                let path = entry?.path();
                let export: SpacePageExport = serde_json::from_slice(&read_existing(
                    &path,
                    &mut existing_total,
                    &mut existing_files,
                )?)?;
                let expected = format!("{}.json", export.page.key.as_str());
                ensure!(
                    export.version == 1
                        && path.file_name().and_then(|v| v.to_str()) == Some(expected.as_str()),
                    "Conflicting page export"
                );
                existing_owner(&export.references, &export.page.space, owners[space])?;
                export.page.draft.validate(&export.page.space)?;
                if !wanted.contains(&path) {
                    prepared.removals.push(path);
                }
            }
        }
    }
    Ok(prepared)
}

/// Whether a document's export keeps its previous file because one of its
/// links reaches content the build left out, as its target or its space. An
/// existing file is recorded as kept; with none, the document is not exported
/// this build.
fn keep_previous(
    content: &Path,
    path: &Path,
    owner: &ContentKey,
    links: &[LinkDestination],
    left_out: &HashSet<ContentKey>,
    prepared: &mut Prepared,
) -> Result<bool> {
    let reaches_left_out = links.iter().any(|link| {
        let (scope, key) = match &link.target {
            Destination::Url { .. } => return false,
            Destination::Portal { scope } => (scope, None),
            Destination::Page { scope, key }
            | Destination::Post { scope, key }
            | Destination::Category { scope, key } => (scope, Some(key)),
        };
        let space = match scope {
            SpaceSelector::ThisSpace {} => owner,
            SpaceSelector::Space { key } => key,
        };
        left_out.contains(space) || key.is_some_and(|key| left_out.contains(key))
    });
    if !reaches_left_out {
        return Ok(false);
    }
    if metadata(path)?.is_some() {
        prepared.kept.push(
            path.strip_prefix(content)?
                .to_string_lossy()
                .replace('\\', "/"),
        );
    }
    Ok(true)
}

// Directory renames leave the previous export's slug intact until activation.
// Only the same stable owner identity may replace those files.
fn existing_owner(references: &[ReferenceAddress], space: &str, key: &ContentKey) -> Result<()> {
    let owner = references
        .iter()
        .find(|r| &r.key == key)
        .context("Conflicting export owner identity")?;
    owner.validate()?;
    ensure!(
        owner.kind == ContentKind::Space && owner.slug == space,
        "Conflicting export owner"
    );
    Ok(())
}

fn select_references(
    all: &HashMap<&ContentKey, &ReferenceAddress>,
    owner: &ContentKey,
    page: Option<&ContentKey>,
    links: &[LinkDestination],
) -> Result<Vec<ReferenceAddress>> {
    let mut keys = std::collections::BTreeSet::new();
    keys.insert(owner.clone());
    if let Some(page) = page {
        keys.insert(page.clone());
    }
    for link in links {
        let (scope, key) = match &link.target {
            Destination::Url { .. } => continue,
            Destination::Portal { scope } => (scope, None),
            Destination::Page { scope, key }
            | Destination::Post { scope, key }
            | Destination::Category { scope, key } => (scope, Some(key)),
        };
        keys.insert(match scope {
            SpaceSelector::ThisSpace {} => owner.clone(),
            SpaceSelector::Space { key } => key.clone(),
        });
        if let Some(key) = key {
            keys.insert(key.clone());
        }
    }
    keys.iter()
        .map(|key| {
            all.get(key)
                .map(|r| (**r).clone())
                .context("Exported destination is unavailable")
        })
        .collect()
}

fn metadata(path: &Path) -> std::io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}
fn owner_path(content: &Path, space: &str) -> Result<PathBuf> {
    ensure!(
        sakka_content::page_document::valid_identifier(space),
        "Invalid export owner"
    );
    let owner = content.join(space);
    let meta = fs::symlink_metadata(&owner)?;
    ensure!(
        meta.is_dir()
            && !meta.file_type().is_symlink()
            && owner.canonicalize()?.parent() == Some(content),
        "Export owner escaped its content directory"
    );
    Ok(owner)
}
fn read(path: &Path) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && !meta.file_type().is_symlink(),
        "Export must be a regular file"
    );
    let mut bytes = vec![];
    fs::File::open(path)?
        .take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 1024 * 1024, "Export exceeds 1 MiB");
    Ok(bytes)
}
fn bounded(bytes: &[u8], total: &mut usize) -> Result<()> {
    *total += bytes.len();
    ensure!(
        bytes.len() <= 1024 * 1024 && *total <= 64 * 1024 * 1024,
        "Owned exports exceed build limits"
    );
    Ok(())
}
fn read_existing(path: &Path, total: &mut usize, files: &mut usize) -> Result<Vec<u8>> {
    *files += 1;
    ensure!(*files <= 10000, "Too many existing owned exports");
    let bytes = read(path)?;
    bounded(&bytes, total)?;
    Ok(bytes)
}
#[cfg(test)]
fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let parent = path.parent().context("Export path needs a parent")?;
    fs::create_dir_all(parent)?;
    let temporary = parent
        .parent()
        .context("Export owner needs a parent")?
        .join(format!("_export-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| -> Result<()> {
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}
