//! Select immutable managed sources before reading exports, without storage access.
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, ensure};

use crate::content::graph::{ContentGraph, ContentId, PreloadedConfig};
use crate::content::published_inputs::{PublishedInputOverlay, PublishedPostInput};

pub(super) struct InputSelection {
    pub overlay: Option<Arc<PublishedInputOverlay>>,
    categories: BTreeMap<String, BTreeSet<String>>,
    posts: HashMap<(String, String), Vec<usize>>,
    suppressed: HashSet<PathBuf>,
    canonical_suppressed: HashSet<PathBuf>,
}

pub(super) struct DirectoryInput {
    pub path: PathBuf,
    physical: bool,
}

pub(super) struct PostInput {
    pub path: PathBuf,
    pub captured: Option<usize>,
}

impl InputSelection {
    pub fn new(content: &Path, preloaded: Option<&PreloadedConfig>) -> Result<Self> {
        let overlay = preloaded.and_then(|pre| pre.post_inputs.clone());
        let mut selection = Self {
            overlay,
            categories: BTreeMap::new(),
            posts: HashMap::new(),
            suppressed: HashSet::new(),
            canonical_suppressed: HashSet::new(),
        };
        if let Some(overlay) = &selection.overlay {
            overlay.validate()?;
            for location in &overlay.suppressed {
                let path = content
                    .join(&location.space)
                    .join(&location.category)
                    .join(format!("{}.typ", location.slug));
                if let Some(canonical) = canonical_if_present(&path)? {
                    selection.canonical_suppressed.insert(canonical);
                }
                selection.suppressed.insert(path);
            }
            for (index, post) in overlay.posts.iter().enumerate() {
                let location = &post.location;
                // One stored name the renderer refuses costs that post, not the build.
                if let Err(error) = location.route_key() {
                    eprintln!(
                        "WARNING: managed post {} left out of the site: {}/{}/{}: {error:#}",
                        post.post_id, location.space, location.category, location.slug
                    );
                    continue;
                }
                selection
                    .categories
                    .entry(location.space.clone())
                    .or_default()
                    .insert(location.category.clone());
                selection
                    .posts
                    .entry((location.space.clone(), location.category.clone()))
                    .or_default()
                    .push(index);
            }
        }
        Ok(selection)
    }

    pub fn has_posts(&self) -> bool {
        !self.posts.is_empty()
    }

    pub fn spaces(&self, content: &Path) -> Result<Vec<DirectoryInput>> {
        directories(content, self.categories.keys().map(String::as_str), true)
    }

    pub fn categories(&self, space: &DirectoryInput, slug: &str) -> Result<Vec<DirectoryInput>> {
        let virtual_names = self
            .categories
            .get(slug)
            .into_iter()
            .flatten()
            .map(String::as_str);
        directories(&space.path, virtual_names, !space.physical)
    }

    pub fn posts(
        &self,
        category: &DirectoryInput,
        space: &str,
        slug: &str,
    ) -> Result<Vec<PostInput>> {
        let mut posts = Vec::new();
        for entry in read_directory(&category.path, !category.physical)? {
            let path = entry.path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("typ")
                || self.suppressed.contains(&path)
            {
                continue;
            }
            // Canonicalization follows case and symlink aliases, but never reads source bytes.
            // Ordinary filesystem loads do not need this additional per-post operation.
            if !self.canonical_suppressed.is_empty() {
                let canonical = path
                    .canonicalize()
                    .with_context(|| format!("Failed to identify post: {}", path.display()))?;
                if self.canonical_suppressed.contains(&canonical) {
                    continue;
                }
            }
            posts.push(PostInput {
                path,
                captured: None,
            });
        }
        if let Some(indices) = self.posts.get(&(space.to_owned(), slug.to_owned())) {
            let overlay = self
                .overlay
                .as_ref()
                .expect("captured posts have an overlay");
            posts.extend(indices.iter().map(|&index| {
                PostInput {
                    path: category
                        .path
                        .join(format!("{}.typ", overlay.posts[index].location.slug)),
                    captured: Some(index),
                }
            }));
        }
        posts.sort_by(|left, right| left.path.file_name().cmp(&right.path.file_name()));
        Ok(posts)
    }

    pub fn captured(&self, index: usize) -> &PublishedPostInput {
        &self
            .overlay
            .as_ref()
            .expect("captured posts have an overlay")
            .posts[index]
    }
}

impl PostInput {
    pub fn raw<'a>(&self, selection: &'a InputSelection) -> Result<Cow<'a, str>> {
        match self.captured {
            Some(index) => Ok(Cow::Borrowed(selection.captured(index).envelope.raw())),
            None => std::fs::read_to_string(&self.path)
                .map(Cow::Owned)
                .with_context(|| format!("Failed to read post: {}", self.path.display())),
        }
    }
}

/// A stored name can be impossible on this filesystem, or have a file for a parent.
fn no_file_there(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::InvalidFilename
    )
}

fn canonical_if_present(path: &Path) -> Result<Option<PathBuf>> {
    match path.canonicalize() {
        Ok(canonical) => Ok(Some(canonical)),
        Err(error) if no_file_there(error.kind()) => Ok(None),
        Err(error) => {
            Err(error).with_context(|| format!("Failed to identify path: {}", path.display()))
        }
    }
}

fn read_directory(path: &Path, allow_missing: bool) -> Result<Vec<std::fs::DirEntry>> {
    match std::fs::read_dir(path) {
        Ok(entries) => entries
            .collect::<std::io::Result<Vec<_>>>()
            .map_err(Into::into),
        Err(error) if allow_missing && no_file_there(error.kind()) => Ok(Vec::new()),
        Err(error) => {
            Err(error).with_context(|| format!("Failed to read directory: {}", path.display()))
        }
    }
}

fn directories<'a>(
    path: &Path,
    names: impl Iterator<Item = &'a str>,
    allow_missing: bool,
) -> Result<Vec<DirectoryInput>> {
    let names: Vec<_> = names.collect();
    let mut entries = BTreeMap::new();
    let mut canonical_names: HashMap<PathBuf, Vec<OsString>> = HashMap::new();
    for entry in read_directory(path, allow_missing)? {
        let entry_path = entry.path();
        if !std::fs::metadata(&entry_path)
            .with_context(|| format!("Failed to inspect directory: {}", entry_path.display()))?
            .is_dir()
        {
            continue;
        }
        let name = entry.file_name();
        if !names.is_empty() {
            let canonical = entry_path.canonicalize()?;
            canonical_names
                .entry(canonical)
                .or_default()
                .push(name.clone());
        }
        entries.insert(
            name,
            DirectoryInput {
                path: entry_path,
                physical: true,
            },
        );
    }
    for name in names {
        let virtual_path = path.join(name);
        if let Some(canonical) = canonical_if_present(&virtual_path)?
            && let Some(physical_names) = canonical_names.get(&canonical)
        {
            ensure!(
                physical_names.iter().all(|physical| physical == name),
                "Managed namespace aliases a differently named filesystem directory: {}",
                virtual_path.display()
            );
        }
        entries
            .entry(OsString::from(name))
            .or_insert(DirectoryInput {
                path: virtual_path,
                physical: false,
            });
    }
    Ok(entries.into_values().collect())
}

impl ContentGraph {
    /// Return the exact frozen input selected for a managed content node.
    pub fn captured_input(&self, id: ContentId) -> Option<&PublishedPostInput> {
        let index = *self.captured_sources.get(&id)?;
        self.post_inputs.as_ref()?.posts.get(index)
    }
}
