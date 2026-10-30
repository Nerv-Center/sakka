//! Minimal browser contracts; internal snapshot identities stay on the server.
use sakka_db::investigations::{ContentReference, InvestigationGrant};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrepareRequest {
    pub url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateRequest {
    pub url: String,
    pub reason: String,
    pub expires_at: i64,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct PreparedInvestigation {
    pub reference: ContentReference,
    pub canonical_reference: String,
    pub expires_at: i64,
    pub server_now: i64,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InvestigationStatus {
    Active,
    Expired,
    Revoked,
    Changed,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct InvestigationRecord {
    pub id: String,
    pub actor_user_id: Option<i64>,
    pub actor_name: String,
    pub reference: ContentReference,
    pub canonical_reference: String,
    pub reason: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub ended_at: Option<i64>,
    pub status: InvestigationStatus,
    pub views: i64,
    pub server_now: i64,
}

impl InvestigationRecord {
    pub(super) fn from_grant(
        grant: InvestigationGrant,
        views: i64,
        now: i64,
    ) -> Result<Self, crate::api::ApiError> {
        let status = match grant.end_reason.as_deref() {
            Some("revoked") => InvestigationStatus::Revoked,
            Some("changed") => InvestigationStatus::Changed,
            Some("expired") => InvestigationStatus::Expired,
            _ if now >= grant.expires_at => InvestigationStatus::Expired,
            _ => InvestigationStatus::Active,
        };
        let ended_at = grant
            .ended_at
            .or_else(|| (now >= grant.expires_at).then_some(grant.expires_at));
        Ok(Self {
            id: grant.id,
            actor_user_id: grant.actor_user_id,
            actor_name: grant.actor_name,
            reference: serde_json::from_str(&grant.reference_json)?,
            canonical_reference: grant.canonical_reference,
            reason: grant.reason,
            created_at: grant.created_at,
            expires_at: grant.expires_at,
            ended_at,
            status,
            views,
            server_now: now,
        })
    }
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct InvestigationList {
    pub grants: Vec<InvestigationRecord>,
    pub server_now: i64,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct InvestigationPostContent {
    pub title: String,
    pub date: String,
    pub body: String,
    pub reference: ContentReference,
}

#[derive(Default, Deserialize)]
pub struct Page {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}
