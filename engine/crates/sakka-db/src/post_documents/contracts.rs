//! Database authoring contracts; only actor identity comes from trusted authentication.
use sakka_content::content::source_envelope::DocumentDraft;
use serde::{Deserialize, Serialize};
/// Who a read acts for. Reads check the current grant and owner and need no
/// credential, so this type does not reach a managed write.
#[derive(Clone, Copy, Debug)]
pub struct DocumentReader {
    pub user_id: i64,
}
impl DocumentReader {
    pub fn new(user_id: i64) -> Self {
        Self { user_id }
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
    pub status: crate::post_documents::PostStatus,
    pub live_version: Option<i64>,
    pub address_follows_title: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateDocumentRequest {
    pub mode: SaveMode,
    pub space: String,
    pub request_id: String,
    pub draft_session_id: String,
    pub category: String,
    pub slug: Option<String>,
    pub title_slug: Option<String>,
    pub document: DocumentDraft,
}
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum SaveKind {
    Automatic,
    #[default]
    Explicit,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveMode {
    pub kind: SaveKind,
    pub edit_session: Option<String>,
    /// The version of the schedule the writer saw. An explicit save moves only that
    /// schedule to the new revision, so text never joins a schedule its writer does not know.
    /// Left out of the serialized mode when absent, because save receipts hash that form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_version: Option<String>,
}
#[derive(Debug)]
pub enum DocumentError {
    CredentialRevoked,
    Denied,
    Missing,
    Expired,
    SourceChanged,
    Conflict,
    FileChanged,
    LiveChanged,
    NotPublished,
    PublishingInProgress,
    /// As many publications of any post wait as the queue takes.
    QueueFull,
    /// A file that the post names is getting a new name, so its texts still have the old one.
    FileBeingRenamed,
    /// The post has left the site, but its live copy still says that it is public.
    Withdrawn,
    /// A publication started or ended after the request had read the post.
    PublicationChanged,
    CrossSpaceMove,
    UnsupportedSource(String),
    /// A first save names an address another post already uses. Unlike
    /// `Conflict`, the request can succeed once the author picks another slug.
    AddressInUse,
    /// Pages or menus still link to this post, so it cannot be deleted.
    InUse,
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
            Self::QueueFull => "Too many posts are waiting to be published",
            Self::FileChanged => "File changed",
            Self::LiveChanged => "Live copy changed",
            Self::NotPublished => "Post is not published",
            Self::PublishingInProgress => "Publication is in progress",
            Self::FileBeingRenamed => "A file in this post is being renamed",
            Self::Withdrawn => "Post was taken off the site",
            Self::PublicationChanged => "Publication changed",
            Self::CrossSpaceMove => "Cannot move a post across spaces",
            Self::UnsupportedSource(message) => message,
            Self::AddressInUse => "Address already in use",
            Self::InUse => "Other pages or menus link to this post. Remove those links first.",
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
impl From<crate::grant_authority::GrantError> for DocumentError {
    fn from(e: crate::grant_authority::GrantError) -> Self {
        use crate::grant_authority::GrantError;
        match e {
            GrantError::CredentialRevoked => Self::CredentialRevoked,
            GrantError::Hidden => Self::Missing,
            GrantError::Denied => Self::Denied,
            GrantError::Storage(e) => Self::Storage(e),
        }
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
