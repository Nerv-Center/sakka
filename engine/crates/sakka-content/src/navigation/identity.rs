//! Portable reference metadata for database-free builds; never an access grant.
use crate::{
    identifier::valid_address_part,
    navigation::{ContentKey, Destination, NavigationSnapshot, SpaceSelector},
    page_document::valid_identifier,
    space_page::SpacePageSnapshot,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentKind {
    Space,
    Category,
    Post,
    Page,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReferenceAddress {
    pub key: ContentKey,
    pub kind: ContentKind,
    pub owner_key: Option<ContentKey>,
    pub category: String,
    pub slug: String,
}
impl ReferenceAddress {
    /// Whether the slug, and a post's category, are names the site build
    /// loads.
    pub fn names_are_valid(&self) -> bool {
        valid_address_part(&self.slug)
            && (self.kind != ContentKind::Post || valid_address_part(&self.category))
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(valid_identifier(&self.slug), "Invalid reference slug");
        ensure!(
            (self.kind == ContentKind::Space) == self.owner_key.is_none(),
            "Invalid reference owner"
        );
        ensure!(
            if self.kind == ContentKind::Post {
                valid_identifier(&self.category)
            } else {
                self.category.is_empty()
            },
            "Invalid reference category"
        );
        Ok(())
    }

    /// [`Self::validate`] for a reference read from an export. An export
    /// also carries the references of content the build left out because
    /// its stored names break the identifier rule (see [`left_out`]); those
    /// are checked for shape only: a non-empty slug, an owner exactly when
    /// the kind needs one, and a category on a post and on nothing else.
    pub fn validate_exported(&self) -> Result<()> {
        if self.names_are_valid() {
            return self.validate();
        }
        ensure!(!self.slug.is_empty(), "Invalid reference slug");
        ensure!(
            (self.kind == ContentKind::Space) == self.owner_key.is_none(),
            "Invalid reference owner"
        );
        ensure!(
            if self.kind == ContentKind::Post {
                !self.category.is_empty()
            } else {
                self.category.is_empty()
            },
            "Invalid reference category"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpacePageExport {
    pub version: u32,
    pub page: SpacePageSnapshot,
    pub references: Vec<ReferenceAddress>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NavigationExport {
    pub version: u32,
    pub navigation: NavigationSnapshot,
    pub references: Vec<ReferenceAddress>,
}

// Version four is intentionally outside the legacy PageDocument versions.
// Older readers must reject the wrapper instead of silently loading no sections.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortalExport {
    pub version: u32,
    pub portal: crate::space_portal::PortalSnapshot,
    pub references: Vec<ReferenceAddress>,
}

pub fn read_portal_export(
    bytes: &[u8],
    space: &str,
) -> Result<(crate::page_document::PageDocument, Option<PortalExport>)> {
    let value: serde_json::Value = serde_json::from_slice(bytes)?;
    if value.get("portal").is_some() {
        let export: PortalExport = serde_json::from_value(value)?;
        ensure!(
            export.version == 4 && export.portal.space == space && export.portal.revision > 0,
            "Invalid Portal export owner or version"
        );
        export.portal.draft.validate(space)?;
        Ok((export.portal.draft.document.clone(), Some(export)))
    } else {
        let document: crate::page_document::PageDocument = serde_json::from_value(value)?;
        crate::space_portal::SpacePortalDraft {
            document: document.clone(),
        }
        .validate(space)?;
        Ok((document, None))
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct OwnedSnapshots {
    #[serde(default)]
    pub portals: Vec<crate::space_portal::PortalSnapshot>,
    pub pages: Vec<SpacePageSnapshot>,
    pub navigation: Vec<NavigationSnapshot>,
    pub references: Vec<ReferenceAddress>,
}

/// The references a build leaves out, by key, with their stored address:
/// those whose names break the identifier rule, and the categories, posts and
/// pages of a space left out that way. Content loading leaves the same content
/// out, so these references match nothing in a build.
pub fn left_out(references: &[ReferenceAddress]) -> HashMap<ContentKey, String> {
    let dropped: HashSet<&ContentKey> = references
        .iter()
        .filter(|r| !r.names_are_valid())
        .map(|r| &r.key)
        .collect();
    let space_slugs: HashMap<&ContentKey, &str> = references
        .iter()
        .filter(|r| r.kind == ContentKind::Space)
        .map(|r| (&r.key, r.slug.as_str()))
        .collect();
    references
        .iter()
        .filter(|r| {
            dropped.contains(&r.key)
                || r.owner_key
                    .as_ref()
                    .is_some_and(|owner| dropped.contains(owner))
        })
        .map(|r| (r.key.clone(), left_out_address(r, &space_slugs)))
        .collect()
}

/// The space a link leads into, and its target there unless that is the
/// space itself. Nothing for a URL.
pub(super) fn reached<'a>(
    target: &'a Destination,
    current: Option<&'a ContentKey>,
) -> (Option<&'a ContentKey>, Option<&'a ContentKey>) {
    let (scope, key) = match target {
        Destination::Url { .. } => return (None, None),
        Destination::Portal { scope } => (scope, None),
        Destination::Page { scope, key }
        | Destination::Category { scope, key }
        | Destination::Post { scope, key } => (scope, Some(key)),
    };
    let space = match scope {
        SpaceSelector::ThisSpace {} => current,
        SpaceSelector::Space { key } => Some(key),
    };
    (space, key)
}

/// The stored address of the left-out content a link reaches: the
/// link's space when that space was left out, otherwise its target when
/// the target was. `current` is the key of the space whose document
/// holds the link, for links to "this space". `None` for a URL and for
/// a link that reaches no left-out content.
pub fn left_out_target<'a>(
    left_out: &'a HashMap<ContentKey, String>,
    target: &Destination,
    current: Option<&ContentKey>,
) -> Option<&'a str> {
    let (space, key) = reached(target, current);
    space
        .and_then(|space| left_out.get(space))
        .or_else(|| key.and_then(|key| left_out.get(key)))
        .map(String::as_str)
}

/// The stored address of a left-out reference: `space`, `space/category` or
/// `space/category/slug`, with the space slug taken from its owner reference.
fn left_out_address(
    reference: &ReferenceAddress,
    space_slugs: &HashMap<&ContentKey, &str>,
) -> String {
    let space = reference
        .owner_key
        .as_ref()
        .and_then(|owner| space_slugs.get(owner).copied())
        .unwrap_or("");
    match reference.kind {
        ContentKind::Space => reference.slug.clone(),
        ContentKind::Post => format!("{space}/{}/{}", reference.category, reference.slug),
        ContentKind::Category | ContentKind::Page => format!("{space}/{}", reference.slug),
    }
}

#[cfg(test)]
mod tests;
