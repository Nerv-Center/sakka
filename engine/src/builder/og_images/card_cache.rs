//! The social card store, `.sakka-cards/` in the project folder.
//!
//! It holds each drawn card as `<key>.png`, with `<key>.warning` beside it
//! when the card came with an icon warning. The key is the SHA-256 of the
//! card's whole input: its text and colours, the bytes of its icon and cover,
//! the engine version and [`CARD_CACHE_VERSION`]. A changed input is a new
//! key, so an entry is never stale; entries no build uses are pruned.
//!
//! The whole card step holds an exclusive lock on `.sakka-cards/lock`, from
//! the first lookup until pruning, because builds into different output
//! folders share the project folder. A cache error never fails a build: it
//! is logged, and the card is drawn as if the store had no entry for it.

use super::CardImage;
use crate::compiler_process::raster::CardText;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The version of the drawn card for one input. Bump it whenever the card
/// drawn for the same input changes: the drawing code in
/// `sakka_content::render::og` or the worker's card path, the fonts, or the
/// card size.
const CARD_CACHE_VERSION: u32 = 1;

/// The store folder in the project folder.
const STORE_DIR: &str = ".sakka-cards";
/// The lock file in the store folder.
const LOCK_FILE: &str = "lock";
const PNG_EXTENSION: &str = "png";
const WARNING_EXTENSION: &str = "warning";

/// A card image as its key sees it.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum ImageHash {
    /// No image: the card is drawn without it.
    Missing,
    /// The lowercase hex SHA-256 of the image bytes.
    Sha256(String),
    /// The image is over the limit: the card has no key and is drawn, so it
    /// fails as it would without a store.
    TooLarge,
}

impl ImageHash {
    pub(super) fn of(image: &CardImage) -> Self {
        match image {
            CardImage::Missing => Self::Missing,
            CardImage::Read(bytes) => Self::Sha256(hex_sha256(bytes)),
            CardImage::TooLarge => Self::TooLarge,
        }
    }

    /// `Some(None)` for no image, `None` for an image with no key.
    fn key_part(&self) -> Option<Option<&str>> {
        match self {
            Self::Missing => Some(None),
            Self::Sha256(hash) => Some(Some(hash)),
            Self::TooLarge => None,
        }
    }
}

/// Everything that goes into a card, as its key hashes it.
#[derive(Serialize)]
struct KeyInput<'a> {
    version: u32,
    package: &'static str,
    text: &'a CardText,
    icon: Option<&'a str>,
    cover: Option<&'a str>,
}

/// The store key of the card drawn from `text`, `icon` and `cover`, or `None`
/// when an image is over the limit.
pub(super) fn card_key(text: &CardText, icon: &ImageHash, cover: &ImageHash) -> Option<String> {
    let input = KeyInput {
        version: CARD_CACHE_VERSION,
        package: env!("CARGO_PKG_VERSION"),
        text,
        icon: icon.key_part()?,
        cover: cover.key_part()?,
    };
    let json = serde_json::to_vec(&input).ok()?;
    Some(hex_sha256(&json))
}

fn hex_sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Whether `name` is a store entry: 64 lowercase hex characters, then
/// `.png` or `.warning`. Gives the key.
fn entry_key(name: &str) -> Option<&str> {
    let (key, extension) = name.split_once('.')?;
    let well_formed = key.len() == 64
        && key
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        && (extension == PNG_EXTENSION || extension == WARNING_EXTENSION);
    well_formed.then_some(key)
}

/// The open store, locked for one card step.
pub(super) struct CardStore {
    dir: PathBuf,
    /// Held for the life of the store; closing it releases the lock.
    _lock: File,
    /// The keys this step copied or wrote.
    used: HashSet<String>,
}

impl CardStore {
    /// Opens and locks the store in `project_dir`, waiting while another card
    /// step holds it, and removes every file that is not an entry. `None`,
    /// with a warning logged, when the folder or the lock cannot be opened.
    pub(super) fn open(project_dir: &Path) -> Option<Self> {
        let dir = project_dir.join(STORE_DIR);
        let lock = std::fs::create_dir_all(&dir)
            .and_then(|()| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(dir.join(LOCK_FILE))
            })
            .and_then(|file| fs2::FileExt::lock_exclusive(&file).map(|()| file));
        let lock = match lock {
            Ok(lock) => lock,
            Err(error) => {
                tracing::warn!(
                    "social card store {} cannot be opened, drawing every card: {error}",
                    dir.display()
                );
                return None;
            }
        };
        let store = Self {
            dir,
            _lock: lock,
            used: HashSet::new(),
        };
        store.remove_files(|name| entry_key(name).is_none());
        Some(store)
    }

    /// Copies the card `key` to `destination`. `Some` with the card's icon
    /// warning when the store has it, `None` when the card must be drawn.
    pub(super) fn copy(&mut self, key: &str, destination: &Path) -> Option<Option<String>> {
        let png = self.entry(key, PNG_EXTENSION);
        if !png.is_file() {
            return None;
        }
        let warning = match std::fs::read_to_string(self.entry(key, WARNING_EXTENSION)) {
            Ok(warning) => Some(warning),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                tracing::warn!("social card {key} warning cannot be read, drawing it: {error}");
                return None;
            }
        };
        // A copy, never a link: post-build hooks run on the output and could
        // rewrite a linked card, and with it the entry, in place.
        let copied = destination
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::copy(&png, destination));
        if let Err(error) = copied {
            tracing::warn!("social card {key} cannot be copied, drawing it: {error}");
            return None;
        }
        self.used.insert(key.to_owned());
        Some(warning)
    }

    /// Stores the card `key`, drawn as `png` with `warning`. A card that
    /// cannot be stored is logged and drawn again by the next build.
    pub(super) fn store(&mut self, key: &str, png: &[u8], warning: Option<&str>) {
        // The warning goes first, so a `.png` is never there without it.
        let stored = match warning {
            Some(warning) => self.write_entry(key, WARNING_EXTENSION, warning.as_bytes()),
            None => match std::fs::remove_file(self.entry(key, WARNING_EXTENSION)) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            },
        }
        .and_then(|()| self.write_entry(key, PNG_EXTENSION, png));
        match stored {
            Ok(()) => {
                self.used.insert(key.to_owned());
            }
            Err(error) => tracing::warn!("social card {key} cannot be stored: {error}"),
        }
    }

    /// Removes every entry this step neither copied nor wrote; call it only
    /// after a card step that succeeded.
    pub(super) fn prune(self) {
        self.remove_files(|name| {
            name != LOCK_FILE && entry_key(name).is_none_or(|key| !self.used.contains(key))
        });
    }

    fn entry(&self, key: &str, extension: &str) -> PathBuf {
        self.dir.join(format!("{key}.{extension}"))
    }

    /// Writes the entry through a temporary file in the store, renamed into
    /// place.
    fn write_entry(&self, key: &str, extension: &str, bytes: &[u8]) -> std::io::Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(&self.dir)?;
        file.write_all(bytes)?;
        file.persist(self.entry(key, extension))
            .map(drop)
            .map_err(|error| error.error)
    }

    /// Removes the files of the store, other than the lock, whose names
    /// `remove` accepts.
    fn remove_files(&self, remove: impl Fn(&str) -> bool) {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) => {
                tracing::warn!(
                    "social card store {} cannot be listed: {error}",
                    self.dir.display()
                );
                return;
            }
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                self.remove_file(&entry.path());
                continue;
            };
            if name == LOCK_FILE || !remove(name) {
                continue;
            }
            if entry.file_type().is_ok_and(|kind| kind.is_file()) {
                self.remove_file(&entry.path());
            }
        }
    }

    fn remove_file(&self, path: &Path) {
        if let Err(error) = std::fs::remove_file(path) {
            tracing::warn!("{} cannot be removed: {error}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn text() -> CardText {
        CardText {
            site_card: false,
            site_title: "Site".into(),
            title: "Title".into(),
            summary: "Summary".into(),
            space_name: "Space".into(),
            category_name: "Category".into(),
            date: "2026-01-01".into(),
            tags: vec!["a".into(), "b".into()],
            bg: "#000000".into(),
            fg: "#ffffff".into(),
            accent: "#ff0000".into(),
        }
    }

    fn image(bytes: &[u8]) -> ImageHash {
        ImageHash::of(&CardImage::Read(Arc::new(bytes.to_vec())))
    }

    #[test]
    fn a_key_covers_every_input_of_the_card() {
        let icon = image(b"icon");
        let cover = image(b"cover");
        let key = card_key(&text(), &icon, &cover).unwrap();
        assert_eq!(key.len(), 64);
        assert!(entry_key(&format!("{key}.png")).is_some(), "{key}");
        assert_eq!(
            card_key(&text(), &image(b"icon"), &image(b"cover")),
            Some(key.clone())
        );

        let changes: [fn(&mut CardText); 11] = [
            |text| text.site_card = true,
            |text| text.site_title.push('!'),
            |text| text.title.push('!'),
            |text| text.summary.push('!'),
            |text| text.space_name.push('!'),
            |text| text.category_name.push('!'),
            |text| text.date.push('!'),
            |text| text.tags.push("c".into()),
            |text| text.bg.push('0'),
            |text| text.fg.push('0'),
            |text| text.accent.push('0'),
        ];
        for (field, change) in changes.iter().enumerate() {
            let mut changed = text();
            change(&mut changed);
            assert_ne!(
                card_key(&changed, &icon, &cover),
                Some(key.clone()),
                "field {field}"
            );
        }
        for (icon, cover) in [
            (image(b"icon2"), image(b"cover")),
            (image(b"icon"), image(b"cover2")),
            (ImageHash::Missing, image(b"cover")),
            (image(b"icon"), ImageHash::Missing),
        ] {
            assert_ne!(card_key(&text(), &icon, &cover), Some(key.clone()));
        }

        assert_eq!(
            card_key(&text(), &ImageHash::of(&CardImage::TooLarge), &cover),
            None
        );
        assert_eq!(card_key(&text(), &icon, &ImageHash::TooLarge), None);
    }

    #[test]
    fn only_keys_with_a_known_extension_are_entries() {
        let key = "0123456789abcdef".repeat(4);
        assert_eq!(entry_key(&format!("{key}.png")), Some(key.as_str()));
        assert_eq!(entry_key(&format!("{key}.warning")), Some(key.as_str()));
        for name in [
            format!("{key}.tmp"),
            format!("{key}.png.tmp"),
            format!("{}.png", key.to_uppercase()),
            format!("{}.png", &key[1..]),
            format!("{key}0.png"),
            ".tmpA1b2C3".into(),
            "leftover.tmp".into(),
            "lock".into(),
        ] {
            assert_eq!(entry_key(&name), None, "{name}");
        }
    }
}
