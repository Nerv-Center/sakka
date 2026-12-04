//! The instance home Portal draft: a section-page document with no theme,
//! no owning space and no pagination. Converting the legacy `home.sections`
//! setting never fails; dropped values come back as log lines.

use crate::page_document::{PageDocument, PageSectionProps};
use crate::publication_operation::PublicationOperation;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

mod legacy;
pub use legacy::legacy_home_document;

/// Validation slug of the home document; it scopes page CSS as `page-home`.
const VALIDATION_SLUG: &str = "home";

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HomePortalDraft {
    pub document: PageDocument,
}

impl HomePortalDraft {
    pub fn validate(&self) -> anyhow::Result<()> {
        self.document.validate(VALIDATION_SLUG)?;
        anyhow::ensure!(
            self.document.theme.is_none() && self.document.space.is_none(),
            "The home Portal cannot set a theme or a space"
        );
        for section in self.document.all_sections()? {
            if matches!(
                section.props,
                PageSectionProps::Posts {
                    pagination: true,
                    ..
                }
            ) {
                anyhow::bail!("Posts sections on the home Portal cannot paginate");
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomePortalEditorState {
    pub public_url: String,
    pub draft: HomePortalDraft,
    pub revision: i64,
    pub published_revision: Option<i64>,
    pub publication: Option<PublicationOperation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HomePortalSnapshot {
    pub draft: HomePortalDraft,
    pub revision: i64,
}

#[cfg(test)]
mod tests;
