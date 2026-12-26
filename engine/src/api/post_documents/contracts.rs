//! Narrow request and preview contracts; actor and space authority come from the route.
use sakka_content::content::source_envelope::DocumentDraft;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum SaveKindJson {
    Automatic,
    #[default]
    Explicit,
}
impl From<SaveKindJson> for sakka_db::post_documents::SaveKind {
    fn from(kind: SaveKindJson) -> Self {
        match kind {
            SaveKindJson::Automatic => Self::Automatic,
            SaveKindJson::Explicit => Self::Explicit,
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CreateRequest {
    #[serde(default)]
    pub kind: SaveKindJson,
    pub edit_session: Option<String>,
    pub request_id: String,
    pub draft_session_id: String,
    pub category: String,
    /// Absent when the author chose none; the server derives it from the title.
    #[serde(default)]
    pub slug: Option<String>,
    pub document: DocumentDraft,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SaveRequest {
    #[serde(default)]
    pub kind: SaveKindJson,
    pub edit_session: Option<String>,
    pub request_id: String,
    pub expected_revision: String,
    /// The schedule the writer saw. An explicit save moves only that one to the
    /// new text; without the field it leaves any schedule on its text.
    #[serde(default)]
    pub expected_schedule_version: Option<String>,
    pub document: DocumentDraft,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RestoreRequest {
    pub expected_revision: String,
    /// As for [`SaveRequest`]. Not allowed with `revision`.
    #[serde(default)]
    pub expected_schedule_version: Option<String>,
    #[serde(default)]
    pub revision: Option<String>,
    #[serde(default)]
    pub published_version: Option<i64>,
    #[serde(default)]
    pub draft_slot: Option<i64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PageQuery {
    pub after: Option<String>,
    pub limit: Option<u32>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PreviewRequest {
    pub document: DocumentDraft,
    pub local_revision: u64,
    pub dependency_key: String,
    #[serde(default)]
    pub page: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct DraftPreviewRequest {
    pub draft_session_id: String,
    pub document: DocumentDraft,
    pub local_revision: u64,
    pub dependency_key: String,
    #[serde(default)]
    pub page: bool,
    #[serde(default)]
    pub category: Option<String>,
}
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PreviewDiagnostic {
    pub message: String,
}
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DocumentPreview {
    pub dependency_fingerprint: String,
    pub local_revision: u64,
    pub dependency_key: String,
    pub html: Option<String>,
    pub page_url: Option<String>,
    /// The page was left out because no preview slot was free.
    pub page_busy: bool,
    pub diagnostics: Vec<PreviewDiagnostic>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct HistoryQuery {
    pub after: Option<String>,
    pub before: Option<String>,
    pub limit: Option<u32>,
}
