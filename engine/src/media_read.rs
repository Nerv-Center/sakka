//! Whether `/media` serves a file, and what a reader needs for it.
//! `/media`, the cover check on save and the social card build all
//! decide through these functions, so a card never draws a file that
//! `/media` refuses to an anonymous reader. Callers load the facts;
//! this module reads no database and no files.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use sakka_content::content::space_visibility::SpaceVisibility;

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
    for candidate in sakka_content::media_scope::canonical_filename_for_variant(name) {
        if facts.read_blocked(&candidate) {
            return Err(Refused);
        }
        if let Some(row) = facts.row(&candidate) {
            if !row.on_this_disk {
                return Err(Refused);
            }
            return Ok(row.is_private.then_some(candidate));
        }
    }
    Ok(None)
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

/// Rows and upload blocks loaded for a set of names, for the card build.
#[derive(Debug, Default)]
pub(crate) struct LoadedRows {
    pub rows: HashMap<String, RowFacts>,
    pub blocked: HashSet<String>,
}

/// Loads `LoadedRows` for a set of names.
pub(crate) trait LoadMediaRows {
    fn load(&self, names: &[String]) -> anyhow::Result<LoadedRows>;
}

/// Loads rows from the database, blocking the calling thread; for the
/// build thread, which is not a runtime worker.
#[cfg(feature = "serve")]
pub(crate) struct DbMediaRows {
    pub handle: tokio::runtime::Handle,
    pub pool: sakka_db::Pool,
    pub local_backends: HashSet<String>,
}

#[cfg(feature = "serve")]
impl LoadMediaRows for DbMediaRows {
    fn load(&self, names: &[String]) -> anyhow::Result<LoadedRows> {
        let rows = self
            .handle
            .block_on(sakka_db::media::find_many(&self.pool, names))?;
        let blocked = self
            .handle
            .block_on(sakka_db::media::uploads::read_blocked_many(
                &self.pool, names,
            ))?;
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
        })
    }
}

/// No media rows: for builds without a database.
pub(crate) struct NoMediaRows;

impl LoadMediaRows for NoMediaRows {
    fn load(&self, _names: &[String]) -> anyhow::Result<LoadedRows> {
        Ok(LoadedRows::default())
    }
}

#[cfg(feature = "serve")]
mod load;
#[cfg(feature = "serve")]
pub(crate) use load::NameFacts;

#[cfg(test)]
mod tests;
