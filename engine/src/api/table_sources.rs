//! Private space-scoped table connection configuration and captured snapshots.
//! Responses expose metadata and candidates; endpoint configuration stays private.
use crate::{
    api::{
        auth::AuthUser,
        post_documents::{PrivateJson, errors::AuthoringError, writer},
    },
    serve::AppState,
    table_sources::{
        fetch::FetchError,
        policy,
        service::{self, SourceFetchContext, SourceFetchError},
    },
};
use axum::{
    Extension, Json,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
};
use sakka_content::{content::table_sources::TableMappingV1, source_error::SourceError};
use sakka_db::table_sources::{
    self as store, ConnectionError, ConnectionSummary,
    candidates::{CandidateError, SnapshotCandidate, SnapshotRequest},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CreateConnection {
    pub label: String,
    pub endpoint: String,
    pub mapping: TableMappingV1,
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct UpdateConnection {
    pub expected_revision: String,
    pub label: String,
    pub endpoint: String,
    pub mapping: TableMappingV1,
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct DisableConnection {
    pub expected_revision: String,
}
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConnectionInfo {
    pub id: String,
    pub space: String,
    pub label: String,
    pub current_revision: String,
    pub disabled: bool,
}
impl From<ConnectionSummary> for ConnectionInfo {
    fn from(row: ConnectionSummary) -> Self {
        Self {
            id: row.id,
            space: row.space_slug,
            label: row.label,
            current_revision: row.current_revision.to_string(),
            disabled: row.disabled,
        }
    }
}
fn request<T>(body: Result<Json<T>, JsonRejection>) -> Result<T, AuthoringError> {
    body.map(|Json(value)| value).map_err(|error| {
        if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
            AuthoringError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "limit",
                "Table source request exceeds its size limit",
            )
        } else {
            AuthoringError::invalid("Invalid table source request")
        }
    })
}
fn revision(value: &str) -> Result<i64, AuthoringError> {
    let revision = value
        .parse::<i64>()
        .map_err(|_| AuthoringError::invalid("Invalid table source revision"))?;
    if revision <= 0 || revision.to_string() != value {
        return Err(AuthoringError::invalid("Invalid table source revision"));
    }
    Ok(revision)
}
fn approved_endpoint(value: &str) -> Result<(), AuthoringError> {
    policy::endpoint(value)
        .map(|_| ())
        .map_err(|_| AuthoringError::invalid("Invalid public HTTPS table source URL"))
}
pub(crate) async fn list(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(space): Path<String>,
) -> Result<PrivateJson<Vec<ConnectionInfo>>, AuthoringError> {
    Ok(PrivateJson(
        store::list(&state.pool, user.id, &space)
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
    ))
}
pub(crate) async fn create(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(space): Path<String>,
    headers: HeaderMap,
    body: Result<Json<CreateConnection>, JsonRejection>,
) -> Result<PrivateJson<ConnectionInfo>, AuthoringError> {
    let body = request(body)?;
    approved_endpoint(&body.endpoint)?;
    let config = store::create(
        &state.pool,
        writer(&state, &user, &headers)?.actor(),
        &space,
        &uuid::Uuid::new_v4().to_string(),
        &body.label,
        &body.endpoint,
        &body.mapping,
    )
    .await?;
    Ok(PrivateJson(config.connection.into()))
}
pub(crate) async fn update(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path((space, id)): Path<(String, String)>,
    headers: HeaderMap,
    body: Result<Json<UpdateConnection>, JsonRejection>,
) -> Result<PrivateJson<ConnectionInfo>, AuthoringError> {
    let body = request(body)?;
    approved_endpoint(&body.endpoint)?;
    let config = store::update(
        &state.pool,
        writer(&state, &user, &headers)?.actor(),
        &space,
        &id,
        revision(&body.expected_revision)?,
        &body.label,
        &body.endpoint,
        &body.mapping,
    )
    .await?;
    Ok(PrivateJson(config.connection.into()))
}
pub(crate) async fn disable(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path((space, id)): Path<(String, String)>,
    headers: HeaderMap,
    body: Result<Json<DisableConnection>, JsonRejection>,
) -> Result<PrivateJson<ConnectionInfo>, AuthoringError> {
    let body = request(body)?;
    let config = store::disable(
        &state.pool,
        writer(&state, &user, &headers)?.actor(),
        &space,
        &id,
        revision(&body.expected_revision)?,
    )
    .await?;
    Ok(PrivateJson(config.connection.into()))
}
pub(crate) async fn snapshot(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    context: Option<Extension<SourceFetchContext>>,
    Path((space, id)): Path<(String, String)>,
    headers: HeaderMap,
    body: Result<Json<SnapshotRequest>, JsonRejection>,
) -> Result<PrivateJson<SnapshotCandidate>, AuthoringError> {
    let body = request(body)?;
    let context = context
        .map(|Extension(context)| context)
        .unwrap_or_default();
    Ok(PrivateJson(
        service::fetch_snapshot(
            &context,
            &state.pool,
            writer(&state, &user, &headers)?.actor(),
            &space,
            &id,
            body,
        )
        .await?,
    ))
}
impl From<ConnectionError> for AuthoringError {
    fn from(error: ConnectionError) -> Self {
        match error {
            ConnectionError::CredentialRevoked => Self::credential_revoked(),
            ConnectionError::Denied => Self::new(
                StatusCode::FORBIDDEN,
                "denied",
                "Table source access denied",
            ),
            ConnectionError::Missing => {
                Self::new(StatusCode::NOT_FOUND, "missing", "Table source not found")
            }
            ConnectionError::Conflict => Self::new(
                StatusCode::CONFLICT,
                "conflict",
                "Table source changed. Reload before saving.",
            ),
            ConnectionError::Invalid(_) => Self::invalid("Invalid table source configuration"),
            ConnectionError::Limit => Self::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "limit",
                "Table source limit exceeded",
            ),
            ConnectionError::Storage(_) => Self::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "Table source storage failed. Try again.",
            ),
        }
    }
}
impl From<CandidateError> for AuthoringError {
    fn from(error: CandidateError) -> Self {
        match error {
            CandidateError::CredentialRevoked => Self::credential_revoked(),
            CandidateError::Denied => Self::new(
                StatusCode::FORBIDDEN,
                "denied",
                "Table source access denied",
            ),
            CandidateError::Missing => {
                Self::new(StatusCode::NOT_FOUND, "missing", "Table source not found")
            }
            CandidateError::Conflict => Self::new(
                StatusCode::CONFLICT,
                "conflict",
                "Table source request changed",
            ),
            CandidateError::Expired => Self::new(
                StatusCode::CONFLICT,
                "expired",
                "Table snapshot expired. Refresh the table or import it once.",
            ),
            CandidateError::SourceChanged => Self::new(
                StatusCode::CONFLICT,
                "source_changed",
                "Table source changed. Refresh the table.",
            ),
            CandidateError::Invalid(_) => Self::invalid("Invalid table source request"),
            CandidateError::Limit => Self::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "limit",
                "Table source limit exceeded",
            ),
            CandidateError::Storage(_) => Self::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "Table source storage failed. Try again.",
            ),
        }
    }
}
impl From<SourceFetchError> for AuthoringError {
    fn from(error: SourceFetchError) -> Self {
        match error {
            SourceFetchError::Candidate(error) => error.into(),
            SourceFetchError::Source(SourceError::Invalid(_)) => {
                Self::invalid("Invalid table source data")
            }
            SourceFetchError::Source(SourceError::Limit) => Self::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "limit",
                "Table source limit exceeded",
            ),
            SourceFetchError::Source(SourceError::Missing(_)) => Self::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "Table source is unavailable",
            ),
            SourceFetchError::Fetch(error) => Self::new(
                match error {
                    FetchError::Invalid => StatusCode::BAD_REQUEST,
                    FetchError::Limit => StatusCode::PAYLOAD_TOO_LARGE,
                    FetchError::Transport => StatusCode::BAD_GATEWAY,
                    FetchError::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
                },
                error.code(),
                error.to_string(),
            ),
        }
    }
}
#[cfg(test)]
mod inflight_tests;
#[cfg(test)]
mod tests;
