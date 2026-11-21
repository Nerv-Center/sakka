//! Read routes for published versions, draft slots and the draft-against-live comparison.
//! Each read needs the same access as opening the post; nothing here writes.
use crate::api::auth::AuthUser;
use crate::api::post_documents::{PrivateJson, errors::AuthoringError, reader};
use crate::serve::AppState;
use axum::{
    Extension,
    extract::{Path, Query, State},
};
use sakka_db::post_documents::{self as store, LiveComparison, VersionList, VersionSource};
use std::sync::Arc;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct VersionsQuery {
    pub before: Option<i64>,
    pub limit: Option<i64>,
}

pub(crate) async fn list_versions(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
    Query(query): Query<VersionsQuery>,
) -> Result<PrivateJson<VersionList>, AuthoringError> {
    Ok(PrivateJson(
        store::list_versions(
            &state.pool,
            &reader(&user),
            &post,
            query.before,
            query.limit.unwrap_or(50),
        )
        .await?,
    ))
}

pub(crate) async fn published_version_source(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path((post, version)): Path<(String, String)>,
) -> Result<PrivateJson<VersionSource>, AuthoringError> {
    let version = positive(&version, "Invalid version")?;
    Ok(PrivateJson(
        store::published_source(&state.pool, &reader(&user), &post, version).await?,
    ))
}

pub(crate) async fn draft_slot_source(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path((post, slot)): Path<(String, String)>,
) -> Result<PrivateJson<VersionSource>, AuthoringError> {
    let slot = positive(&slot, "Invalid draft slot")?;
    Ok(PrivateJson(
        store::slot_source(&state.pool, &reader(&user), &post, slot).await?,
    ))
}

pub(crate) async fn live_comparison(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
) -> Result<PrivateJson<LiveComparison>, AuthoringError> {
    Ok(PrivateJson(
        store::live_comparison(&state.pool, &reader(&user), &post).await?,
    ))
}

fn positive(value: &str, message: &'static str) -> Result<i64, AuthoringError> {
    value
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == value)
        .ok_or_else(|| AuthoringError::invalid(message))
}
