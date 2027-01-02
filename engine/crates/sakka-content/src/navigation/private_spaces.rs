//! Which spaces of a site need a role, and everything that belongs to them.
//! Public documents and reports are checked against this before they are
//! written. It grants nothing.

use super::{
    ContentKey, Destination,
    identity::{ContentKind, ReferenceAddress, reached},
};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Default, Clone)]
pub struct PrivateSpaces {
    /// The spaces' slugs, each with its key when the space has a reference.
    spaces: HashMap<String, Option<ContentKey>>,
    /// The keys of the spaces and of their categories, posts and pages.
    keys: HashSet<ContentKey>,
}

impl PrivateSpaces {
    /// The private spaces with these `slugs`. Their content is looked up in
    /// `references`.
    pub fn new(slugs: impl IntoIterator<Item = String>, references: &[ReferenceAddress]) -> Self {
        let mut spaces: HashMap<String, Option<ContentKey>> =
            slugs.into_iter().map(|slug| (slug, None)).collect();
        let mut keys = HashSet::new();
        for reference in references.iter().filter(|r| r.kind == ContentKind::Space) {
            if let Some(key) = spaces.get_mut(&reference.slug) {
                *key = Some(reference.key.clone());
                keys.insert(reference.key.clone());
            }
        }
        let owned: Vec<_> = references
            .iter()
            .filter(|r| r.owner_key.as_ref().is_some_and(|o| keys.contains(o)))
            .map(|r| r.key.clone())
            .collect();
        keys.extend(owned);
        Self { spaces, keys }
    }

    pub fn is_empty(&self) -> bool {
        self.spaces.is_empty()
    }

    /// Whether `slug` is a private space.
    pub fn has_space(&self, slug: &str) -> bool {
        self.spaces.contains_key(slug)
    }

    /// The key of the private space `slug`.
    pub fn space_key(&self, slug: &str) -> Option<&ContentKey> {
        self.spaces.get(slug)?.as_ref()
    }

    /// Whether `key` is a private space or belongs to one.
    pub fn has_key(&self, key: &ContentKey) -> bool {
        self.keys.contains(key)
    }

    /// Whether a link leads into a private space. `current` is the key of the
    /// space whose document holds the link, for links to "this space";
    /// without it such a link leads nowhere.
    pub fn is_reached_by(&self, target: &Destination, current: Option<&ContentKey>) -> bool {
        let (Some(space), content) = reached(target, current) else {
            return false;
        };
        self.has_key(space) || content.is_some_and(|content| self.has_key(content))
    }
}
