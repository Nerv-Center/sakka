//! Space-owned supporting page contracts; ownership and theme are inherited.

use crate::{
    navigation::ContentKey,
    page_document::{PageDocument, valid_identifier},
    publication_operation::PublicationOperation,
};
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpacePageSidebar {
    #[default]
    Inherit,
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpacePageDraft {
    pub title: String,
    pub slug: String,
    pub document: PageDocument,
    #[serde(default)]
    pub sidebar: SpacePageSidebar,
}
impl SpacePageDraft {
    pub fn blank(title: &str, slug: &str) -> Self {
        Self {
            title: title.into(),
            slug: slug.into(),
            document: PageDocument::default(),
            sidebar: SpacePageSidebar::Inherit,
        }
    }
    pub fn validate(&self, space: &str) -> Result<()> {
        ensure!(
            valid_identifier(space) && valid_identifier(&self.slug),
            "Use a single page URL segment"
        );
        ensure!(
            !crate::identifier::is_device_name(&self.slug),
            crate::identifier::RESERVED_NAME
        );
        crate::navigation::routes::output_file(&format!("/blogs/{space}/{}/", self.slug))?;
        ensure!(
            !self.title.trim().is_empty()
                && self.title.len() <= 256
                && !self.title.chars().any(char::is_control),
            "Page title must contain 1–256 bytes"
        );
        ensure!(
            self.document.theme.is_none()
                && self.document.space.as_deref().is_none_or(|s| s == space),
            "Page ownership and theme are inherited from its space"
        );
        self.document.validate(&self.slug)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SpacePageSnapshot {
    pub key: ContentKey,
    pub space: String,
    pub draft: SpacePageDraft,
    pub revision: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SpacePageEditorState {
    pub key: ContentKey,
    pub space: String,
    pub public_url: String,
    pub draft: SpacePageDraft,
    pub revision: i64,
    pub published_revision: Option<i64>,
    pub publication: Option<PublicationOperation>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SpacePageStatus {
    Draft,
    Published,
    Changes,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SpacePageSummary {
    pub key: ContentKey,
    pub title: String,
    pub slug: String,
    pub published_slug: Option<String>,
    pub revision: i64,
    pub published_revision: Option<i64>,
    pub status: SpacePageStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SpacePageList {
    pub items: Vec<SpacePageSummary>,
    pub total: i64,
}

#[cfg(test)]
mod tests;
