//! Shared sidebar documents reuse bounded page sections without creating routes
//! or recursive references. Assignment ownership is enforced by persistence.

use crate::page_document::{PageDocument, PageSectionProps};
use crate::publication_operation::PublicationOperation;
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SidebarTarget {
    Space { slug: String },
    Page { slug: String },
}

impl SidebarTarget {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Space { .. } => "space",
            Self::Page { .. } => "page",
        }
    }
    pub fn slug(&self) -> &str {
        match self {
            Self::Space { slug } | Self::Page { slug } => slug,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SectionAudience {
    All,
    Articles,
    Pages,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SidebarDraft {
    pub title: String,
    pub document: PageDocument,
    #[serde(default)]
    pub targets: Vec<SidebarTarget>,
}

impl SidebarDraft {
    pub fn validate(&self, slug: &str) -> Result<()> {
        ensure!(
            !self.title.trim().is_empty() && self.title.len() <= 512,
            "Sidebar title must contain 1–512 bytes"
        );
        self.document.validate(slug)?;
        ensure!(self.document.theme.is_some(), "Choose a sidebar theme");
        ensure!(
            self.document.space.is_none(),
            "A shared sidebar cannot inherit one space"
        );
        ensure!(
            self.targets.len() <= 64,
            "A sidebar can be assigned to at most 64 targets"
        );
        let mut targets = std::collections::HashSet::new();
        for target in &self.targets {
            let slug = target.slug();
            ensure!(
                !slug.is_empty()
                    && slug.len() <= 128
                    && slug
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
                "Invalid sidebar target"
            );
            ensure!(targets.insert(target), "Duplicate sidebar target");
        }
        ensure!(
            !self.document.all_sections()?.iter().any(|s| matches!(
                s.props,
                PageSectionProps::Posts {
                    pagination: true,
                    ..
                }
            )),
            "Sidebar feeds cannot create archive pages"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SidebarEditorState {
    pub slug: String,
    pub draft: SidebarDraft,
    pub revision: i64,
    pub published_revision: Option<i64>,
    pub publication: Option<PublicationOperation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SidebarSummary {
    pub slug: String,
    pub title: String,
    pub targets: Vec<SidebarTarget>,
    pub revision: i64,
    pub published_revision: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct SidebarSnapshot {
    pub slug: String,
    pub draft: SidebarDraft,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_sections_retain_document_validation_and_bounded_assignments() {
        let mut draft = SidebarDraft {
            title: "Links".into(),
            document: PageDocument {
                theme: Some("news".into()),
                ..Default::default()
            },
            targets: vec![],
        };
        assert!(draft.validate("links").is_ok());
        draft.targets.push(SidebarTarget::Page {
            slug: "../private".into(),
        });
        assert!(draft.validate("links").is_err());
        draft.targets = vec![
            SidebarTarget::Space {
                slug: "news".into()
            };
            65
        ];
        assert!(draft.validate("links").is_err());
        draft.targets.clear();
        draft.document.sections = serde_json::from_value(
            serde_json::json!([{"id":"news","name":"News","type":"posts","pagination":true}]),
        )
        .unwrap();
        assert!(draft.validate("links").is_err());
        draft.document.sections.clear();
        draft.document.css_enabled = true;
        draft.document.css = "@import url(https://example.com/tracker.css);".into();
        assert!(draft.validate("links").is_err());
    }
}
