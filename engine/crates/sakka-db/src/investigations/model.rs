//! Exact references and persistent audit records. Content bytes are never stored here.
use serde::{Deserialize, Serialize};

/// A single canonical post or original media file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ContentReference {
    Post {
        space: String,
        category: String,
        slug: String,
    },
    Media {
        filename: String,
    },
}

impl ContentReference {
    /// Key used by the persistent address-revision triggers.
    pub fn subject_key(&self) -> String {
        match self {
            Self::Post {
                space,
                category,
                slug,
            } => format!("post:{space}/{category}/{slug}"),
            Self::Media { filename } => format!("media:{filename}"),
        }
    }

    /// Space of a validated, canonical reference; flat uploads have no space.
    pub fn space(&self) -> Option<&str> {
        match self {
            Self::Post { space, .. } => Some(space),
            Self::Media { filename } => filename.split_once('/').map(|(space, _)| space),
        }
    }
}

/// Resolved snapshot admitted by the HTTP content boundary.
pub struct NewGrant {
    pub actor_user_id: i64,
    pub actor_name: String,
    pub reference: ContentReference,
    pub canonical_reference: String,
    /// Stable space incarnation, so a replacement space cannot read old activity.
    pub owner_space_key: Option<String>,
    pub identity: String,
    pub reason: String,
    pub expires_at: i64,
}

/// Internal persisted grant. The browser receives a separate minimal response.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct InvestigationGrant {
    pub id: String,
    pub actor_user_id: Option<i64>,
    pub actor_name: String,
    pub reference_json: String,
    pub canonical_reference: String,
    pub subject_key: String,
    pub scope_key: Option<String>,
    pub owner_space_key: Option<String>,
    pub identity: String,
    pub reason: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub ended_at: Option<i64>,
    pub end_reason: Option<String>,
}

/// An immutable successful request, delivery or end event.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct InvestigationEvent {
    pub id: i64,
    pub grant_id: String,
    pub actor_user_id: Option<i64>,
    pub actor_name: Option<String>,
    pub action: String,
    pub created_at: i64,
}
