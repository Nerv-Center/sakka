//! Space-owned Portal drafts and lossless legacy-layout conversion. Reading a
//! draft does not publish it or create a global custom page.

use crate::page_document::PageDocument;
use crate::publication_operation::PublicationOperation;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

mod legacy;
pub use legacy::legacy_portal_document;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpacePortalDraft {
    pub document: PageDocument,
}

impl SpacePortalDraft {
    pub fn validate(&self, space: &str) -> anyhow::Result<()> {
        self.document.validate(space)?;
        anyhow::ensure!(
            self.document.theme.is_none()
                && self.document.space.as_deref().is_none_or(|s| s == space),
            "Portal theme and ownership are inherited from its space"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SpacePortalEditorState {
    pub space: String,
    pub public_url: String,
    pub draft: SpacePortalDraft,
    pub revision: i64,
    pub published_revision: Option<i64>,
    pub publication: Option<PublicationOperation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortalSnapshot {
    pub space: String,
    pub draft: SpacePortalDraft,
    pub revision: i64,
}

#[cfg(test)]
mod tests;
