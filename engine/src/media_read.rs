//! Whether `/media` serves a file, and what a reader needs for it.
//! `/media`, the cover check on save and the social card build all
//! decide through these functions, so a card never draws a file that
//! `/media` refuses to an anonymous reader. The read decision consumes facts;
//! the resolver and loaders supply the canonical path and stored facts.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

use sakka_content::content::space_visibility::SpaceVisibility;
use sakka_content::render::library_media::LibraryFacts;
#[cfg(feature = "serve")]
use sakka_content::render::library_media::MediaAddresses;

/// A media row as the read decision sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RowFacts {
    pub is_private: bool,
    /// The row's backend keeps its bytes in this project's `media/` folder.
    pub on_this_disk: bool,
}

/// What the read decision looks up about a name.
pub(crate) trait MediaFacts {
    /// The visibility of space `slug`; `None` when there is no such space.
    fn space_visibility(&self, slug: &str) -> Option<SpaceVisibility>;
    /// Whether an unfinished upload of `name` blocks reads.
    fn read_blocked(&self, name: &str) -> bool;
    /// The media row stored under `name`.
    fn row(&self, name: &str) -> Option<RowFacts>;
}

/// `/media` serves the name to no one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Refused;

/// The outcome of a read decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MediaRead {
    Refused,
    /// Served to a reader who meets each requirement given.
    Readable {
        /// The file is in this space, which needs a role to read.
        space_role: Option<String>,
        /// This candidate's private row decides: the reader must pass
        /// `can_view_private_media` for it.
        private_row: Option<String>,
    },
}

impl MediaRead {
    /// Whether anyone, signed in or not, may read the file.
    pub(crate) fn is_public(&self) -> bool {
        matches!(
            self,
            Self::Readable {
                space_role: None,
                private_row: None
            }
        )
    }
}

/// Why a canonicalized path has no media name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameRefused {
    /// The path resolves outside the media folder (a symlink or junction).
    OutsideMedia,
    /// Not valid UTF-8, or a part starts with `.` (the local backend's
    /// checksum manifest and image variants).
    Hidden,
}

/// The media name of `file`, a canonicalized path, under `root`, the
/// canonicalized media folder: its spelling on disk with `/` separators.
/// The spelling on disk resolves Windows case and short-name aliases, so row
/// lookups see the name the row was stored under.
pub(crate) fn name_on_disk(root: &Path, file: &Path) -> Result<String, NameRefused> {
    let relative = file
        .strip_prefix(root)
        .map_err(|_| NameRefused::OutsideMedia)?;
    let name = relative
        .to_str()
        .ok_or(NameRefused::Hidden)?
        .replace('\\', "/");
    if name.split('/').any(|part| part.starts_with('.')) {
        return Err(NameRefused::Hidden);
    }
    Ok(name)
}

/// The validated name and path of the same file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedMedia {
    pub name: String,
    pub path: PathBuf,
}

/// A failed media lookup. An absent or hidden name is not a readable file.
#[derive(Debug)]
pub(crate) enum ResolveError {
    InvalidName,
    NotFound,
    Io(io::Error),
}

/// Check a media name before accessing the filesystem. URL paths use forward
/// slashes on every host and hidden names are not served.
pub(crate) fn validate_name(name: &str) -> Result<(), ResolveError> {
    if name.contains(['\\', ':', '\0'])
        || name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(ResolveError::InvalidName);
    }
    if name.split('/').any(|part| part.starts_with('.')) {
        return Err(ResolveError::NotFound);
    }
    Ok(())
}

fn lookup_error(error: io::Error) -> ResolveError {
    if matches!(
        error.kind(),
        io::ErrorKind::NotFound
            | io::ErrorKind::NotADirectory
            | io::ErrorKind::InvalidFilename
            | io::ErrorKind::InvalidInput
    ) {
        return ResolveError::NotFound;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{
            ERROR_BAD_PATHNAME, ERROR_FILENAME_EXCED_RANGE, ERROR_INVALID_NAME,
        };
        if error.raw_os_error().is_some_and(|code| {
            matches!(
                code as u32,
                ERROR_BAD_PATHNAME | ERROR_FILENAME_EXCED_RANGE | ERROR_INVALID_NAME
            )
        }) {
            return ResolveError::NotFound;
        }
    }
    ResolveError::Io(error)
}

/// Resolve a valid media name, keeping the canonical path with its spelling
/// so the read decision and the file read use the same resolved location.
#[cfg(any(feature = "serve", test))]
pub(crate) fn resolve(root: &Path, name: &str) -> Result<ResolvedMedia, ResolveError> {
    resolve_with(root, name, |path| path.canonicalize())
}

/// [`resolve`] under `canonical_root`, the media folder already
/// canonicalized, for a caller that resolves many names under one folder.
pub(crate) fn resolve_in(canonical_root: &Path, name: &str) -> Result<ResolvedMedia, ResolveError> {
    resolve_in_with(canonical_root, name, |path| path.canonicalize())
}

/// The canonical media folder for [`resolve_in`].
pub(crate) fn canonical_root(root: &Path) -> Result<PathBuf, ResolveError> {
    root.canonicalize().map_err(lookup_error)
}

#[cfg(any(feature = "serve", test))]
fn resolve_with(
    root: &Path,
    name: &str,
    mut canonicalize: impl FnMut(&Path) -> io::Result<PathBuf>,
) -> Result<ResolvedMedia, ResolveError> {
    validate_name(name)?;
    let root = canonicalize(root).map_err(lookup_error)?;
    resolve_in_with(&root, name, canonicalize)
}

fn resolve_in_with(
    canonical_root: &Path,
    name: &str,
    mut canonicalize: impl FnMut(&Path) -> io::Result<PathBuf>,
) -> Result<ResolvedMedia, ResolveError> {
    validate_name(name)?;
    let path = canonicalize(&canonical_root.join(name)).map_err(lookup_error)?;
    let name = name_on_disk(canonical_root, &path).map_err(|error| match error {
        NameRefused::OutsideMedia => ResolveError::InvalidName,
        NameRefused::Hidden => ResolveError::NotFound,
    })?;
    Ok(ResolvedMedia { name, path })
}

#[cfg(feature = "serve")]
pub(crate) async fn resolve_async(
    root: PathBuf,
    name: String,
) -> Result<ResolvedMedia, ResolveError> {
    tokio::task::spawn_blocking(move || resolve(&root, &name))
        .await
        .map_err(|error| ResolveError::Io(io::Error::other(error)))?
}

/// The path of `name`, a file in a `.variants` folder that the caller chose to
/// serve. `None` unless the file is stored under exactly that name: a link to
/// another file and a Windows alias are refused.
#[cfg(feature = "serve")]
pub(crate) async fn resolve_variant(root: PathBuf, name: String) -> Option<PathBuf> {
    tokio::task::spawn_blocking(move || {
        let root = root.canonicalize().ok()?;
        let path = root.join(&name).canonicalize().ok()?;
        let stored = path.strip_prefix(&root).ok()?.to_str()?.replace('\\', "/");
        (stored == name).then_some(path)
    })
    .await
    .ok()?
}

/// The space part of the decision for `name`, a spelling on disk: the
/// space whose role a reader needs, if any.
pub(crate) fn space_requirement(
    name: &str,
    facts: &impl MediaFacts,
) -> Result<Option<String>, Refused> {
    let Some(slug) = sakka_content::media_scope::scoped_prefix(name) else {
        return Ok(None);
    };
    match facts.space_visibility(slug) {
        None => Err(Refused),
        Some(visibility) if visibility.is_readable_without_role() => Ok(None),
        Some(_) => Ok(Some(slug.to_owned())),
    }
}

/// The row part of the decision for `name`, a spelling on disk. A variant
/// name is also looked up as its original; the first candidate with a
/// row decides.
pub(crate) fn row_requirement(
    name: &str,
    facts: &impl MediaFacts,
) -> Result<Option<String>, Refused> {
    row_requirement_at(name, facts, true, Ok(None))
}

/// The row part of the decision when the deciding row must keep its bytes
/// on this disk (`on_this_disk`) or on another backend; `no_row` decides a
/// name with no row and no blocked upload among its candidates.
fn row_requirement_at(
    name: &str,
    facts: &impl MediaFacts,
    on_this_disk: bool,
    no_row: Result<Option<String>, Refused>,
) -> Result<Option<String>, Refused> {
    for candidate in sakka_content::media_scope::canonical_filename_for_variant(name) {
        if facts.read_blocked(&candidate) {
            return Err(Refused);
        }
        if let Some(row) = facts.row(&candidate) {
            if row.on_this_disk != on_this_disk {
                return Err(Refused);
            }
            return Ok(row.is_private.then_some(candidate));
        }
    }
    no_row
}

/// The whole decision for `name`, a spelling on disk.
pub(crate) fn media_read(name: &str, facts: &impl MediaFacts) -> MediaRead {
    match (space_requirement(name, facts), row_requirement(name, facts)) {
        (Ok(space_role), Ok(private_row)) => MediaRead::Readable {
            space_role,
            private_row,
        },
        _ => MediaRead::Refused,
    }
}

/// The decision for `name` by its remote row: readable only when the row
/// that decides keeps its bytes on a backend other than this disk, whether
/// or not `media/` also holds a copy. The card build leaves such a file off,
/// so only the cover check on save uses this decision. `/media` redirects to
/// the file and decides by its two parts.
#[cfg(feature = "serve")]
pub(crate) fn remote_media_read(name: &str, facts: &impl MediaFacts) -> MediaRead {
    match (
        space_requirement(name, facts),
        remote_row_requirement(name, facts),
    ) {
        (Ok(space_role), Ok(private_row)) => MediaRead::Readable {
            space_role,
            private_row,
        },
        _ => MediaRead::Refused,
    }
}

/// [`row_requirement`] for a remote row: the first candidate with a row
/// decides, and it must be on a remote backend.
#[cfg(feature = "serve")]
pub(crate) fn remote_row_requirement(
    name: &str,
    facts: &impl MediaFacts,
) -> Result<Option<String>, Refused> {
    row_requirement_at(name, facts, false, Err(Refused))
}

/// Rows and upload blocks loaded for a set of names, and the visibility of
/// their spaces, for the card build.
#[derive(Debug, Default)]
pub(crate) struct LoadedRows {
    pub rows: HashMap<String, RowFacts>,
    pub blocked: HashSet<String>,
    /// `None` only when there is no database for this build.
    pub spaces: Option<HashMap<String, SpaceVisibility>>,
}

/// Loads `LoadedRows` for a set of names and space slugs.
pub(crate) trait LoadMediaRows {
    fn load(&self, names: &[String], spaces: &[String]) -> anyhow::Result<LoadedRows>;

    /// Library alt text, focal points and storages by media filename. Builds
    /// without a database have none.
    fn library(&self) -> anyhow::Result<HashMap<String, LibraryFacts>> {
        Ok(HashMap::new())
    }
}

/// Loads rows from the database, blocking the calling thread; for the
/// build thread, which is not a runtime worker.
#[cfg(feature = "serve")]
pub(crate) struct DbMediaRows {
    pub handle: tokio::runtime::Handle,
    pub pool: sakka_db::Pool,
    pub local_backends: HashSet<String>,
    /// Whether [`LoadMediaRows::library`] loads files with neither alt text
    /// nor a focal point: a site with a remote storage corrects their
    /// addresses.
    pub every_file: bool,
}

#[cfg(feature = "serve")]
impl LoadMediaRows for DbMediaRows {
    fn load(&self, names: &[String], spaces: &[String]) -> anyhow::Result<LoadedRows> {
        let (rows, blocked, spaces) = self.handle.block_on(async {
            Ok::<_, anyhow::Error>((
                sakka_db::media::read_facts_many(&self.pool, names).await?,
                sakka_db::media::uploads::read_blocked_many(&self.pool, names).await?,
                sakka_db::spaces::visibility_many(&self.pool, spaces).await?,
            ))
        })?;
        Ok(LoadedRows {
            rows: rows
                .into_iter()
                .map(|(name, row)| {
                    (
                        name,
                        RowFacts {
                            is_private: row.is_private,
                            on_this_disk: self.local_backends.contains(&row.backend),
                        },
                    )
                })
                .collect(),
            blocked,
            spaces: Some(spaces),
        })
    }

    fn library(&self) -> anyhow::Result<HashMap<String, LibraryFacts>> {
        let files = if self.every_file {
            LibraryFiles::Every
        } else {
            LibraryFiles::Described
        };
        self.handle.block_on(library_facts(&self.pool, files))
    }
}

/// No media rows: for builds without a database.
pub(crate) struct NoMediaRows;

impl LoadMediaRows for NoMediaRows {
    fn load(&self, _names: &[String], _spaces: &[String]) -> anyhow::Result<LoadedRows> {
        Ok(LoadedRows::default())
    }
}

/// The files [`library_facts`] loads.
#[cfg(feature = "serve")]
pub(crate) enum LibraryFiles<'a> {
    /// Files with alt text or a focal point.
    Described,
    Every,
    Named(&'a [String]),
}

/// Load what an anonymous rendered page may use of the library.
#[cfg(feature = "serve")]
pub(crate) async fn library_facts(
    pool: &sakka_db::Pool,
    files: LibraryFiles<'_>,
) -> anyhow::Result<HashMap<String, LibraryFacts>> {
    use sakka_db::media::{metadata, uploads};

    let (rendered, blocked) = match files {
        LibraryFiles::Described => {
            let rendered = metadata::for_render(pool).await?;
            let names: Vec<String> = rendered.keys().cloned().collect();
            let blocked = uploads::read_blocked_many(pool, &names).await?;
            (rendered, blocked)
        }
        LibraryFiles::Named(names) => (
            metadata::for_render_many(pool, names).await?,
            uploads::read_blocked_many(pool, names).await?,
        ),
        LibraryFiles::Every => (
            metadata::for_render_all(pool).await?,
            uploads::blocked_names(pool).await?,
        ),
    };
    let spaces: Vec<String> = rendered
        .keys()
        .filter_map(|filename| sakka_media::scoped_prefix(filename))
        .map(str::to_owned)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let visibility = sakka_db::spaces::visibility_many(pool, &spaces).await?;

    Ok(rendered
        .into_iter()
        .map(|(filename, facts)| {
            let public = !facts.is_private
                && !blocked.contains(&filename)
                && sakka_media::scoped_prefix(&filename).is_none_or(|slug| {
                    visibility
                        .get(slug)
                        .is_some_and(|visibility| visibility.is_readable_without_role())
                });
            (
                filename,
                LibraryFacts {
                    alt_text: if public { facts.alt_text } else { None },
                    focal: facts.focal.map(|focal| (focal.x, focal.y)),
                    storage: Some(facts.backend),
                    public,
                },
            )
        })
        .collect())
}

/// The media address prefixes of the site at `project_dir`.
#[cfg(feature = "serve")]
pub(crate) async fn media_addresses(project_dir: &Path) -> anyhow::Result<MediaAddresses> {
    let config = crate::site_config::load(project_dir).await?;
    Ok(MediaAddresses::new(&config.base_url, &config.media))
}

/// How many file names of one preview are looked up.
#[cfg(feature = "serve")]
pub(crate) const MAX_PREVIEW_FILES: usize = 5000;

/// Complete rendered HTML for request paths with current library media values.
/// The site build applies the same pass with a map loaded once per build in
/// `builder::render::apply_library_media`. An error means the page may still
/// hold the public address of a private file, so nothing of it is returned.
/// `permit` is the preview slot to keep until the rewrite ends, even if the
/// request is cancelled.
#[cfg(feature = "serve")]
pub(crate) async fn finish_rendered_html(
    pool: &sakka_db::Pool,
    addresses: MediaAddresses,
    html: String,
    permit: Option<std::sync::Arc<crate::serve::PreviewPermit>>,
) -> Result<String, crate::api::ApiError> {
    use sakka_content::render::library_media::{apply_to_html, media_names};

    let (html, addresses, facts) = if addresses.has_remote() {
        let held = permit.clone();
        let (html, addresses, names) = crate::blocking::run(move || {
            let _permit = held;
            let names = media_names(&html, &addresses, MAX_PREVIEW_FILES);
            (html, addresses, names)
        })
        .await;
        let names = names.ok_or_else(|| {
            crate::api::ApiError::payload_too_large(format!(
                "Too many media files in this preview. The limit is {MAX_PREVIEW_FILES}."
            ))
        })?;
        let facts = library_facts(pool, LibraryFiles::Named(&names)).await?;
        (html, addresses, facts)
    } else {
        let facts = library_facts(pool, LibraryFiles::Described).await?;
        (html, addresses, facts)
    };
    Ok(crate::blocking::run(move || {
        let _permit = permit;
        apply_to_html(&html, &addresses, &facts)
    })
    .await)
}

/// Read focal points for local space-cover values.
#[cfg(feature = "serve")]
pub(crate) async fn library_focals(
    pool: &sakka_db::Pool,
    covers: &[String],
) -> anyhow::Result<HashMap<String, String>> {
    let mut names = Vec::new();
    let mut cover_names = Vec::new();
    for cover in covers {
        let name = cover
            .strip_prefix("/media/")
            .or_else(|| cover.strip_prefix("media/"))
            .unwrap_or(cover);
        if name.is_empty()
            || cover.starts_with("http://")
            || cover.starts_with("https://")
            || name.starts_with('/')
            || name.starts_with("http://")
            || name.starts_with("https://")
        {
            continue;
        }
        names.push(name.to_owned());
        cover_names.push((cover, name.to_owned()));
    }
    let metadata = sakka_db::media::metadata::get_many(pool, &names).await?;
    Ok(cover_names
        .into_iter()
        .filter_map(|(cover, name)| {
            let focal = metadata.get(&name)?.focal?;
            Some((
                cover.clone(),
                sakka_content::render::library_media::focal_css(focal.x, focal.y),
            ))
        })
        .collect())
}

#[cfg(feature = "serve")]
mod load;
#[cfg(feature = "serve")]
pub(crate) use load::NameFacts;

#[cfg(test)]
mod tests;
