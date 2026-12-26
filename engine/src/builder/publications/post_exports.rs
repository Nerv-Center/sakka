//! Exact managed source mirrors from activated generation receipts. Filesystem
//! bytes never select public input; unknown edits are preserved and skipped.
use anyhow::{Context, Result, ensure};
use sakka_content::content::published_inputs::{
    PostLocation, PublishedInputOverlay, PublishedPostInput,
};
use sakka_db::post_documents::WithdrawnFile;
use sakka_db::post_exports::PostExportReceipt;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(in crate::builder) async fn exported_ids(
    pool: &sakka_db::Pool,
    overlay: &PublishedInputOverlay,
    active_post: Option<&str>,
) -> Result<BTreeSet<String>> {
    let published = sakka_db::publications::posts::published_post_ids(pool).await?;
    let removed = sakka_db::post_documents::removed_file_ids(pool).await?;
    let mut selected = BTreeSet::new();
    for input in &overlay.posts {
        let fm = input.envelope.frontmatter()?;
        if fm.deleted_at.is_none()
            && (active_post == Some(input.post_id.as_str())
                || (published.contains(&input.post_id) && !removed.contains(&input.post_id)))
        {
            selected.insert(input.post_id.clone());
        }
    }
    Ok(selected)
}
/// What the files may hold: the last finalized exports, the published sources
/// and the files of posts that were taken off the site.
async fn previous(
    pool: &sakka_db::Pool,
) -> Result<(
    Option<PostExportReceipt>,
    PublishedInputOverlay,
    Vec<WithdrawnFile>,
)> {
    let receipt = sakka_db::post_exports::active_receipt(pool).await?;
    let sources = sakka_db::publications::posts::list_published_inputs(pool, None).await?;
    let withdrawn = sakka_db::post_documents::withdrawn_files(pool).await?;
    Ok((receipt, sources, withdrawn))
}
pub(in crate::builder) async fn plan(
    pool: &sakka_db::Pool,
    project: &Path,
    overlay: Arc<PublishedInputOverlay>,
    exported: &BTreeSet<String>,
) -> Result<Prepared> {
    let (previous, sources, withdrawn) = previous(pool).await?;
    let project = project.to_owned();
    let exported = exported.clone();
    tokio::task::spawn_blocking(move || {
        prepare(
            &project,
            overlay,
            &exported,
            previous.as_ref(),
            &sources,
            &withdrawn,
        )
    })
    .await?
}
pub(super) async fn recovery_plan(
    pool: &sakka_db::Pool,
    generation: &str,
    project: &Path,
) -> Result<Option<Prepared>> {
    let Some(receipt) = sakka_db::post_exports::get(pool, generation).await? else {
        return Ok(None);
    };
    if receipt.finalized {
        return Ok(None);
    }
    let (previous, sources, withdrawn) = previous(pool).await?;
    let project_path = project.to_owned();
    let prepared = tokio::task::spawn_blocking(move || {
        prepare(
            &project_path,
            Arc::new(receipt.overlay),
            &receipt.exported_post_ids,
            previous.as_ref(),
            &sources,
            &withdrawn,
        )
    })
    .await??;
    Ok(Some(prepared))
}
pub(in crate::builder) struct Prepared {
    overlay: Arc<PublishedInputOverlay>,
    mutations: Vec<Mutation>,
}
#[cfg(test)]
pub(in crate::builder) fn finalize_plan(project: &Path, prepared: Prepared) -> Result<()> {
    for mutation in prepared.mutations {
        apply(project, mutation, &prepared.overlay)?;
    }
    Ok(())
}

pub(in crate::builder) async fn apply_plan(
    operation: &crate::mutation_store::operation::Operation,
    project: &Path,
    prepared: Prepared,
) -> Result<()> {
    let project = project.to_owned();
    operation
        .change(move |journal| {
            let project = project.canonicalize()?;
            for mutation in prepared.mutations {
                let path = checked_path(&project, &mutation.location, false)?;
                ensure!(
                    fingerprint(&path)? == mutation.expected,
                    "Published source export changed during finalization"
                );
                let relative = path.strip_prefix(&project)?;
                if let Some(index) = mutation.desired {
                    journal.write(
                        relative,
                        prepared.overlay.posts[index].envelope.raw().as_bytes(),
                    )?;
                } else if mutation.expected.is_some() {
                    journal.remove(relative)?;
                }
            }
            Ok(())
        })
        .await
        .map_err(super::mutation_error)
}
struct Mutation {
    location: PostLocation,
    expected: Option<[u8; 32]>,
    desired: Option<usize>,
}
fn prepare(
    project: &Path,
    overlay: Arc<PublishedInputOverlay>,
    exported: &BTreeSet<String>,
    previous: Option<&PostExportReceipt>,
    sources: &PublishedInputOverlay,
    withdrawn: &[WithdrawnFile],
) -> Result<Prepared> {
    overlay.validate()?;
    sources.validate()?;
    let mut desired = BTreeMap::new();
    let inputs: BTreeMap<_, _> = overlay
        .posts
        .iter()
        .enumerate()
        .map(|(index, input)| (&input.post_id, index))
        .collect();
    for id in exported {
        let index = *inputs.get(id).context("Exported post input is missing")?;
        let input = &overlay.posts[index];
        if exportable_key(&input.location).is_some() {
            desired.insert(input.location.clone(), index);
        }
    }
    let mut desired_locations = BTreeMap::new();
    for location in desired.keys() {
        ensure!(
            desired_locations
                .insert(path_key(location)?, location.clone())
                .is_none(),
            "Published source paths conflict"
        );
    }
    let mut known: BTreeMap<String, BTreeSet<[u8; 32]>> = BTreeMap::new();
    for input in &sources.posts {
        remember(&mut known, input);
    }
    let mut paths: BTreeSet<PostLocation> = desired.keys().cloned().collect();
    if let Some(previous) = previous {
        previous.overlay.validate()?;
        for input in &previous.overlay.posts {
            if previous.exported_post_ids.contains(&input.post_id) && remember(&mut known, input) {
                paths.insert(input.location.clone());
            }
        }
    }
    // Readers no longer get these posts, so their public text goes at the
    // address they have now, which the last exports need not name.
    for file in withdrawn {
        if exportable_key(&file.location).is_some() {
            paths.insert(file.location.clone());
        }
    }
    let mut mutations = vec![];
    for location in paths {
        if !parents_can_hold_files(project, &location)? {
            tracing::warn!(
                space = %location.space,
                category = %location.category,
                slug = %location.slug,
                "Managed post left out of exports: a file is in place of its folder"
            );
            continue;
        }
        let observed = checked_path(project, &location, false)
            .and_then(|path| fingerprint(&path).map(|hash| (path, hash)));
        let (path, existing) = match observed {
            Ok(observed) => observed,
            Err(error) => {
                tracing::warn!(space = %location.space, category = %location.category, slug = %location.slug,
                    "Post export skipped: {error:#}");
                continue;
            }
        };
        let target = desired.remove(&location);
        let target_hash =
            target.map(|index| source_hash(overlay.posts[index].envelope.raw().as_bytes()));
        let key = path_key(&location)?;
        // The portable route key is conservative. Only the filesystem can
        // prove two spellings currently identify the same file.
        if target.is_none()
            && existing.is_some()
            && let Some(destination) = desired_locations.get(&key)
        {
            let destination = checked_path(project, destination, false)?;
            if metadata(&destination)?.is_some()
                && fs::canonicalize(&path)? == fs::canonicalize(destination)?
            {
                continue;
            }
        }
        if let Some(hash) = &existing
            && target_hash.as_ref() != Some(hash)
            && !known.get(&key).is_some_and(|old| old.contains(hash))
            && !holds_withdrawn_text(project, &location, withdrawn)?
        {
            tracing::warn!(space = %location.space, category = %location.category, slug = %location.slug,
                "Post export skipped: its file has changes that were not recorded");
            continue;
        }
        if existing.is_some()
            && target.is_none()
            && withdrawn.iter().any(|file| file.location == location)
        {
            tracing::info!(space = %location.space, category = %location.category, slug = %location.slug,
                "Post export removes the file of a post that was taken off the site");
        }
        if existing != target_hash {
            mutations.push(Mutation {
                location,
                expected: existing,
                desired: target,
            });
        }
    }
    Ok(Prepared { overlay, mutations })
}
/// Whether the file at `location` holds recorded text of a post that was taken
/// off the site.
fn holds_withdrawn_text(
    project: &Path,
    location: &PostLocation,
    withdrawn: &[WithdrawnFile],
) -> Result<bool> {
    let Some(file) = withdrawn.iter().find(|file| file.location == *location) else {
        return Ok(false);
    };
    // Text that cannot be read as a post is nobody's recorded edit.
    Ok(super::file_edits::read_file(project, location)
        .ok()
        .flatten()
        .is_some_and(|raw| file.is_recorded(&raw)))
}
fn source_hash(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}
fn path_key(location: &PostLocation) -> Result<String> {
    location.route_key()
}
/// A stored location the renderer rejects costs only that post.
fn exportable_key(location: &PostLocation) -> Option<String> {
    match location.route_key() {
        Ok(key) => Some(key),
        Err(error) => {
            tracing::warn!(
                space = %location.space,
                category = %location.category,
                slug = %location.slug,
                %error,
                "Managed post left out of exports"
            );
            None
        }
    }
}
/// Record a source this route may replace; `false` means the route cannot be exported.
fn remember(known: &mut BTreeMap<String, BTreeSet<[u8; 32]>>, input: &PublishedPostInput) -> bool {
    let Some(key) = exportable_key(&input.location) else {
        return false;
    };
    known
        .entry(key)
        .or_default()
        .insert(source_hash(input.envelope.raw().as_bytes()));
    true
}
fn parents_can_hold_files(project: &Path, location: &PostLocation) -> Result<bool> {
    let mut path = project.to_owned();
    for segment in ["content", &location.space, &location.category] {
        path.push(segment);
        if metadata(&path)?.is_some_and(|meta| !meta.is_dir()) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn ordinary(meta: &fs::Metadata) -> Result<()> {
    ensure!(
        !meta.file_type().is_symlink(),
        "Post export path cannot be a symbolic link"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "Post export path cannot be a reparse point"
        );
    }
    Ok(())
}
pub(super) fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            ordinary(&meta)?;
            Ok(Some(meta))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
pub(crate) fn checked_path(
    project: &Path,
    location: &PostLocation,
    create: bool,
) -> Result<PathBuf> {
    path_key(location)?;
    let mut path = project.to_owned();
    for segment in ["content", &location.space, &location.category] {
        path.push(segment);
        match metadata(&path)? {
            Some(meta) => ensure!(meta.is_dir(), "Post export parent is not a directory"),
            None if create => {
                fs::create_dir(&path)?;
                let meta = fs::symlink_metadata(&path)?;
                ordinary(&meta)?;
                ensure!(meta.is_dir(), "Post export parent is not a directory");
            }
            None => {}
        }
    }
    path.push(format!("{}.typ", location.slug));
    if let Some(meta) = metadata(&path)? {
        ensure!(meta.is_file(), "Post export must be a regular file");
    }
    Ok(path)
}
fn fingerprint(path: &Path) -> Result<Option<[u8; 32]>> {
    let Some(meta) = metadata(path)? else {
        return Ok(None);
    };
    ensure!(meta.is_file(), "Post export must be a regular file");
    let mut source = fs::File::open(path)?.take(8 * 1024 * 1024 + 1);
    let mut hash = Sha256::new();
    let mut bytes = [0u8; 64 * 1024];
    let mut total = 0;
    loop {
        let count = source.read(&mut bytes)?;
        if count == 0 {
            break;
        }
        total += count;
        ensure!(
            total <= 8 * 1024 * 1024,
            "Post export exceeds document limits"
        );
        hash.update(&bytes[..count]);
    }
    Ok(Some(hash.finalize().into()))
}

#[cfg(test)]
fn apply(project: &Path, mutation: Mutation, overlay: &PublishedInputOverlay) -> Result<()> {
    use std::io::Write;
    let path = checked_path(project, &mutation.location, mutation.desired.is_some())?;
    ensure!(
        fingerprint(&path)? == mutation.expected,
        "Published source export changed during finalization"
    );
    if let Some(index) = mutation.desired {
        let bytes = overlay.posts[index].envelope.raw().as_bytes();
        let parent = path.parent().context("Post export parent is missing")?;
        let mut temporary = tempfile::Builder::new()
            .prefix("_published-")
            .suffix(".tmp")
            .tempfile_in(parent)?;
        temporary.write_all(bytes)?;
        temporary.as_file().sync_all()?;
        checked_path(project, &mutation.location, false)?;
        ensure!(
            fingerprint(&path)? == mutation.expected,
            "Published source export changed during finalization"
        );
        temporary.persist(&path).map_err(|e| e.error)?;
    } else if mutation.expected.is_some() {
        fs::remove_file(path)?;
    }
    Ok(())
}
#[cfg(test)]
mod tests;
