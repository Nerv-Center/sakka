//! Database authoring contracts; only actor identity comes from trusted authentication.
use sakka_content::content::source_envelope::DocumentDraft;
use serde::{Deserialize, Serialize};
/// Who a store operation acts for. `Debug` leaves out the credential fingerprint.
#[derive(Clone)]
pub struct DocumentActor {
    pub user_id: i64,
    presenting_hash: Option<String>,
}
impl DocumentActor {
    /// A request's actor. Writes recheck this credential in their transaction.
    pub fn with_credential(user_id: i64, presenting_hash: String) -> Self {
        Self {
            user_id,
            presenting_hash: Some(presenting_hash),
        }
    }
    /// A read, the global token, or background work for a stored requester.
    /// Nothing was presented, so only the space grant and ownership are checked.
    pub fn without_credential(user_id: i64) -> Self {
        Self {
            user_id,
            presenting_hash: None,
        }
    }
    /// Lock the user row and recheck the presented credential. Run this first in
    /// a write: lock order is publication queue, user, space, post.
    pub(crate) async fn holds_credential(
        &self,
        tx: &mut sqlx::Transaction<'_, crate::Db>,
    ) -> anyhow::Result<bool> {
        match &self.presenting_hash {
            Some(hash) => crate::users::lock_active_credential(tx, self.user_id, hash).await,
            None => Ok(true),
        }
    }
}
impl std::fmt::Debug for DocumentActor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocumentActor")
            .field("user_id", &self.user_id)
            .finish_non_exhaustive()
    }
}
pub use sakka_content::content::published_inputs::PostLocation;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PostScheduleState {
    Waiting,
    Blocked,
    Cancelled,
    Admitted,
}
impl TryFrom<&str> for PostScheduleState {
    type Error = DocumentError;
    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "waiting" => Ok(Self::Waiting),
            "blocked" => Ok(Self::Blocked),
            "cancelled" => Ok(Self::Cancelled),
            "admitted" => Ok(Self::Admitted),
            _ => Err(DocumentError::Storage(anyhow::anyhow!(
                "Invalid stored schedule state"
            ))),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostSchedule {
    pub version: String,
    pub saved_revision: String,
    pub due_at: String,
    pub state: PostScheduleState,
    pub operation_id: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostDocumentState {
    pub post_id: String,
    pub location: PostLocation,
    pub draft_revision: String,
    pub published_revision: Option<String>,
    pub document: DocumentDraft,
    pub schedule: Option<PostSchedule>,
}
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateDocumentRequest {
    pub space: String,
    pub request_id: String,
    pub draft_session_id: String,
    pub category: String,
    pub slug: String,
    pub document: DocumentDraft,
}
#[derive(Debug)]
pub enum DocumentError {
    CredentialRevoked,
    Denied,
    Missing,
    Expired,
    SourceChanged,
    Conflict,
    Invalid(String),
    InvalidLegacy,
    Limit,
    Storage(anyhow::Error),
}
impl DocumentError {
    /// The full reason for a log line, which `Display` keeps generic for API responses.
    pub fn cause(&self) -> String {
        match self {
            Self::Storage(error) => format!("{error:#}"),
            other => other.to_string(),
        }
    }
    /// True when the database itself failed. Every other error belongs to one post or
    /// one file, so a batch may log it and carry on. `Protocol` is how guards in this
    /// crate refuse one row, so it counts as a refusal.
    pub fn is_database_failure(&self) -> bool {
        match self {
            Self::Storage(error) => error
                .downcast_ref::<sqlx::Error>()
                .is_some_and(|error| !matches!(error, sqlx::Error::Protocol(_))),
            _ => false,
        }
    }
}
impl std::fmt::Display for DocumentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::CredentialRevoked => "Credential is no longer valid",
            Self::Denied => "Document access denied",
            Self::Missing => "Document not found",
            Self::Expired => "Source snapshot expired",
            Self::SourceChanged => "Source configuration changed",
            Self::Conflict => "Document changed",
            Self::Invalid(s) => s,
            Self::InvalidLegacy => "Invalid legacy source",
            Self::Limit => "Document limit exceeded",
            Self::Storage(_) => "Document storage failed",
        })
    }
}
impl std::error::Error for DocumentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Storage(e) => Some(e.as_ref()),
            _ => None,
        }
    }
}
impl From<sqlx::Error> for DocumentError {
    fn from(e: sqlx::Error) -> Self {
        Self::Storage(e.into())
    }
}
impl From<sakka_content::source_error::SourceError> for DocumentError {
    fn from(e: sakka_content::source_error::SourceError) -> Self {
        use sakka_content::source_error::SourceError;
        match e {
            SourceError::Limit => Self::Limit,
            SourceError::Missing(s) => Self::Invalid(s),
            SourceError::Invalid(s) => Self::Invalid(s),
        }
    }
}

/// One immutable source revision, safe only behind document authorization.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RevisionRecord {
    pub revision: String,
    pub location: PostLocation,
    pub raw_post: String,
    pub source_hash: String,
    pub created_by: i64,
    pub created_at: i64,
}
