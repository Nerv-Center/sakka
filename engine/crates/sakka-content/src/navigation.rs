//! Portable destinations and bounded menus; keys never grant authorization.

use crate::page_document::valid_identifier;
use crate::publication_operation::PublicationOperation;
use anyhow::{Result, bail, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
pub mod identity;
pub mod private_links;
pub mod private_spaces;
pub mod resolve;
pub mod routes;
pub mod tags;

pub const MAX_MENU_SLOTS: usize = 12;
pub const MAX_MENU_ITEMS: usize = 100;

/// Map keys also cross the JSON boundary into ordinary JavaScript objects.
pub(crate) fn valid_map_key(key: &str) -> bool {
    valid_identifier(key) && !matches!(key, "__proto__" | "constructor" | "prototype")
}

/// An opaque identity, independent of a mutable content path.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(try_from = "String", into = "String")]
pub struct ContentKey(String);

impl ContentKey {
    pub fn new() -> Self {
        Self(uuid::Uuid::new_v4().to_string())
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl Default for ContentKey {
    fn default() -> Self {
        Self::new()
    }
}
impl TryFrom<String> for ContentKey {
    type Error = anyhow::Error;
    fn try_from(value: String) -> Result<Self> {
        let id = uuid::Uuid::parse_str(&value)?;
        ensure!(!id.is_nil(), "Content identity cannot be nil");
        Ok(Self(id.hyphenated().to_string()))
    }
}
impl From<ContentKey> for String {
    fn from(key: ContentKey) -> Self {
        key.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SpaceSelector {
    ThisSpace {},
    Space { key: ContentKey },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Destination {
    Portal {
        scope: SpaceSelector,
    },
    Page {
        scope: SpaceSelector,
        key: ContentKey,
    },
    Category {
        scope: SpaceSelector,
        key: ContentKey,
    },
    Post {
        scope: SpaceSelector,
        key: ContentKey,
    },
    Url {
        url: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LinkDestination {
    pub target: Destination,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_id: Option<String>,
}
impl LinkDestination {
    pub fn validate(&self) -> Result<()> {
        self.target.validate(self.section_id.as_deref())
    }
}

impl Destination {
    pub fn validate(&self, section: Option<&str>) -> Result<()> {
        if let Some(section) = section {
            ensure!(valid_identifier(section), "Invalid destination section");
            ensure!(
                matches!(self, Self::Portal { .. } | Self::Page { .. }),
                "This destination has no sections"
            );
        }
        if let Self::Url { url } = self {
            validate_external_url(url)?;
        }
        Ok(())
    }
}

/// External links have a deliberate scheme; owner-local routes use typed targets.
pub fn validate_external_url(value: &str) -> Result<()> {
    ensure!(
        !value.is_empty() && value.len() <= 4096 && value.trim() == value,
        "Enter a valid URL"
    );
    ensure!(
        !value.chars().any(|c| c.is_control() || c == '\\'),
        "Invalid URL character"
    );
    let url = url::Url::parse(value)?;
    ensure!(
        matches!(url.scheme(), "https" | "http" | "mailto" | "tel"),
        "Unsupported URL scheme"
    );
    ensure!(
        url.username().is_empty() && url.password().is_none(),
        "URL credentials are not supported"
    );
    if matches!(url.scheme(), "https" | "http") {
        ensure!(url.host_str().is_some(), "URL needs a host");
    } else {
        ensure!(!url.path().is_empty(), "URL needs a destination");
    }
    Ok(())
}

/// Reject ambiguous legacy and typed values rather than choosing one silently.
pub fn validate_authored_link(
    url: &str,
    target: Option<&Destination>,
    section: Option<&str>,
) -> Result<()> {
    if let Some(target) = target {
        ensure!(
            url.is_empty(),
            "Choose a destination or enter a URL, not both"
        );
        target.validate(section)
    } else {
        ensure!(section.is_none(), "Choose a destination for the section");
        crate::page_document::validate_url(url, false)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NavigationItem {
    pub id: String,
    pub label: String,
    pub target: Destination,
    #[serde(default)]
    pub section_id: Option<String>,
    #[serde(default)]
    pub new_tab: bool,
    #[serde(default)]
    pub icon: Option<String>,
}
impl NavigationItem {
    pub fn validate(&self) -> Result<()> {
        ensure!(valid_identifier(&self.id), "Invalid link identity");
        ensure!(
            !self.label.trim().is_empty()
                && self.label.len() <= 256
                && !self.label.chars().any(char::is_control),
            "Link label must contain 1–256 bytes"
        );
        if let Some(icon) = &self.icon {
            ensure!(
                icon.len() <= 96
                    && icon
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':')),
                "Invalid link icon"
            );
        }
        self.target.validate(self.section_id.as_deref())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NavigationDraft {
    pub version: u32,
    pub menus: BTreeMap<String, Vec<NavigationItem>>,
}
impl Default for NavigationDraft {
    fn default() -> Self {
        Self {
            version: 1,
            menus: BTreeMap::new(),
        }
    }
}
impl NavigationDraft {
    pub fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "Unsupported navigation version");
        ensure!(
            self.menus.len() <= MAX_MENU_SLOTS,
            "Navigation supports at most 12 menus"
        );
        let mut ids = HashSet::new();
        for (slot, links) in &self.menus {
            ensure!(valid_map_key(slot), "Invalid menu slot");
            for link in links {
                link.validate()?;
                ensure!(ids.insert(&link.id), "Link identities must be unique");
                ensure!(
                    ids.len() <= MAX_MENU_ITEMS,
                    "Navigation supports at most 100 links"
                );
            }
        }
        Ok(())
    }
    pub fn validate_slots(&self, slots: &[MenuSlot]) -> Result<()> {
        self.validate()?;
        validate_menu_slots(slots)?;
        for slot in self.menus.keys() {
            if !slots.iter().any(|s| &s.id == slot) {
                bail!("Menu location {slot} is unavailable in this theme");
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MenuSlot {
    pub id: String,
    pub label: String,
}
pub fn validate_menu_slots(slots: &[MenuSlot]) -> Result<()> {
    ensure!(
        slots.len() <= MAX_MENU_SLOTS,
        "Themes support at most 12 menu locations"
    );
    let mut ids = HashSet::new();
    for slot in slots {
        ensure!(
            valid_map_key(&slot.id) && ids.insert(&slot.id),
            "Menu location IDs must be valid and unique"
        );
        ensure!(
            !slot.label.trim().is_empty()
                && slot.label.len() <= 128
                && !slot.label.chars().any(char::is_control),
            "Invalid menu location label"
        );
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DestinationSummary {
    pub target: Destination,
    pub title: String,
    pub public_url: Option<String>,
    pub published: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DestinationPage {
    pub items: Vec<DestinationSummary>,
    pub next_cursor: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NavigationSnapshot {
    pub space: String,
    pub draft: NavigationDraft,
    pub revision: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NavigationEditorState {
    pub space: String,
    pub draft: NavigationDraft,
    pub revision: i64,
    pub published_revision: Option<i64>,
    pub publication: Option<PublicationOperation>,
}

#[cfg(test)]
mod tests;
