//! Portable reference metadata for database-free builds; never an access grant.
use crate::{
    navigation::{ContentKey, NavigationSnapshot},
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
    /// Whether the slug, and a post's category, pass the identifier rule.
    pub fn names_are_identifiers(&self) -> bool {
        valid_identifier(&self.slug)
            && (self.kind != ContentKind::Post || valid_identifier(&self.category))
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
        .filter(|r| !r.names_are_identifiers())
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
