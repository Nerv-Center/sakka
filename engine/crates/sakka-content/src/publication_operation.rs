//! Private publication status shared by the editor and server. Snapshots and
//! filesystem generation identities are deliberately absent from this response.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PublicationStatus {
    Queued,
    Building,
    Succeeded,
    Failed,
    Interrupted,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PublicationOperation {
    pub id: String,
    pub revision: i64,
    pub status: PublicationStatus,
    pub details: Option<String>,
}
