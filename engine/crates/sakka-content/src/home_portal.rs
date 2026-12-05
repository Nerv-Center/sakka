//! The instance home Portal draft: a section-page document with no theme,
//! no owning space and no pagination. Converting the legacy `home.sections`
//! setting never fails; dropped values come back as log lines.

use crate::page_document::{PageDocument, PageSectionProps};
use crate::publication_operation::PublicationOperation;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

mod legacy;
pub use legacy::{default_document, legacy_home_document};

/// Validation slug of the home document; it scopes page CSS as `page-home`.
pub(crate) const VALIDATION_SLUG: &str = "home";

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HomePortalDraft {
    pub document: PageDocument,
}

impl HomePortalDraft {
    pub fn validate(&self) -> anyhow::Result<()> {
        validate_document(&self.document)
    }
}

/// Document validation plus the home rules: no theme, no owning space and no
/// paginated posts section. The home renderer runs the same check.
pub(crate) fn validate_document(document: &PageDocument) -> anyhow::Result<()> {
    document.validate(VALIDATION_SLUG)?;
    anyhow::ensure!(
        document.theme.is_none() && document.space.is_none(),
        "The home Portal cannot set a theme or a space"
    );
    for section in document.all_sections()? {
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
