use std::sync::Arc;

use crate::api::auth::AuthUser;
use axum::extract::{Path, Query, State};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

use crate::api::pagination::clamp_page;
use crate::serve::AppState;

use super::ApiError;

#[derive(Deserialize)]
pub struct AuditQuery {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct AuditEntry {
    pub id: i64,
    pub user_id: Option<i64>,
    /// The username when the row was written; it stays after the account is deleted.
    pub username: Option<String>,
    /// The account's id when the row was written; it stays after the account is deleted.
    pub account_id: Option<i64>,
    pub action: String,
    pub resource_type: Option<String>,
    pub resource_id: Option<String>,
    pub detail: Option<String>,
    pub ip_addr: Option<String>,
    pub created_at: i64,
}

impl From<sakka_db::audit::AuditRow> for AuditEntry {
    fn from(r: sakka_db::audit::AuditRow) -> Self {
        AuditEntry {
            id: r.id,
            user_id: r.user_id,
            username: r.username,
            account_id: r.account_id,
            action: r.action,
            resource_type: r.resource_type,
            resource_id: r.resource_id,
            detail: r.detail,
            ip_addr: r.ip_addr,
            created_at: r.created_at,
        }
    }
}

/// `GET /api/admin/audit?limit=50&offset=0`
///
/// Returns the audit log, newest events first.  Requires admin role.
/// Max page size is 200 entries regardless of the `limit` parameter.
pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<AuthUser>,
    Query(query): Query<AuditQuery>,
) -> Result<Json<Vec<AuditEntry>>, ApiError> {
    let (limit, offset) = clamp_page(query.limit, query.offset, 50, 200);

    let rows =
        sakka_db::audit::visibility::list(&state.pool, actor.id, None, None, limit, offset).await?;
    Ok(Json(rows.into_iter().map(AuditEntry::from).collect()))
}

/// `GET /api/admin/audit/user/:id?limit=50&offset=0`
pub async fn list_for_user(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<AuthUser>,
    Path(user_id): Path<i64>,
    Query(query): Query<AuditQuery>,
) -> Result<Json<Vec<AuditEntry>>, ApiError> {
    let (limit, offset) = clamp_page(query.limit, query.offset, 50, 200);

    let rows = sakka_db::audit::visibility::list(
        &state.pool,
        actor.id,
        Some(user_id),
        None,
        limit,
        offset,
    )
    .await?;
    Ok(Json(rows.into_iter().map(AuditEntry::from).collect()))
}

#[derive(Deserialize)]
pub struct AuditResourceQuery {
    pub r#type: String,
    pub id: String,
}

/// `GET /api/admin/audit/resource?type=post&id=space/category/slug`
pub async fn list_for_resource(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<AuthUser>,
    Query(query): Query<AuditResourceQuery>,
) -> Result<Json<Vec<AuditEntry>>, ApiError> {
    let rows = sakka_db::audit::visibility::list(
        &state.pool,
        actor.id,
        None,
        Some((&query.r#type, &query.id)),
        200,
        0,
    )
    .await?;
    Ok(Json(rows.into_iter().map(AuditEntry::from).collect()))
}
