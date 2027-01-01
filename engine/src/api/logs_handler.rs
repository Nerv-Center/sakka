//! Merge admin log pages after each source has applied its visibility rules.
//! List and cursor tokens set bounds and positions only. Failed sources are
//! reported once and left out of subsequent pages of that list.

mod encode;
mod merge;
mod params;
mod sources;
#[cfg(test)]
mod tests;
mod token;

use std::sync::Arc;

use axum::{
    Extension, Json,
    extract::{Query, State},
};
use baitai_types::BaitaiJobView;
use sakka_db::firewall::ConnectionLogEntry;
use sakka_db::honeypot::HoneypotEntry;
use sakka_db::logs::{LogCategory, LogSeverity};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::api::{ApiError, audit_handler::AuditEntry, auth::AuthUser};
use crate::serve::AppState;

#[derive(Debug, Default, Deserialize)]
pub struct LogsQuery {
    pub list: Option<String>,
    pub days: Option<i64>,
    pub category: Option<String>,
    pub severity: Option<String>,
    pub q: Option<String>,
    pub order: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
    pub totals: Option<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct LogsResponse {
    pub list: String,
    pub entries: Vec<LogRow>,
    pub next_cursor: Option<String>,
    /// Rows matching every filter. Only present on the first page.
    pub total: Option<i64>,
    /// All stored, visible rows by source, requested with `totals=1` on page one.
    pub totals: Option<LogTotals>,
    pub failed: Vec<FailedSource>,
    /// A configured hub exposes only its 100 most recent jobs.
    pub encode_newest_only: bool,
}

#[derive(Serialize, JsonSchema)]
#[serde(tag = "category", rename_all = "lowercase")]
pub enum LogRow {
    Audit {
        severity: LogSeverity,
        at: i64,
        audit: AuditEntry,
    },
    Firewall {
        severity: LogSeverity,
        at: i64,
        firewall: ConnectionLogEntry,
    },
    Honeypot {
        severity: LogSeverity,
        at: i64,
        honeypot: HoneypotEntry,
    },
    Encode {
        severity: LogSeverity,
        at: i64,
        encode: BaitaiJobView,
    },
}

#[derive(Default, Serialize, JsonSchema)]
pub struct LogTotals {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audit: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub firewall: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub honeypot: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encode: Option<i64>,
}

#[derive(Serialize, JsonSchema)]
pub struct FailedSource {
    pub category: LogCategory,
    pub error: String,
}

/// `GET /api/admin/logs`
pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<AuthUser>,
    Query(query): Query<LogsQuery>,
) -> Result<Json<LogsResponse>, ApiError> {
    let now = sakka_content::dates::now().as_millisecond();
    let params = params::parse(query, now)?;
    sources::read(&state, &actor, params, now).await.map(Json)
}
