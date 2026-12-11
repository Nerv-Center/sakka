//! Portable reference metadata for database-free builds; never an access grant.
use crate::{
    navigation::{ContentKey, NavigationSnapshot},
    page_document::valid_identifier,
    space_page::SpacePageSnapshot,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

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
