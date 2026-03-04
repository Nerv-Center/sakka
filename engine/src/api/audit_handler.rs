use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::{require_admin, ApiError};

#[derive(Deserialize)]
pub struct AuditQuery {
    pub limit:  Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Serialize)]
pub struct AuditEntry {
    pub id:            i64,
    pub user_id:       Option<i64>,
    pub action:        String,
    pub resource_type: Option<String>,
    pub resource_id:   Option<String>,
    pub detail:        Option<String>,
    pub ip_addr:       Option<String>,
    pub created_at:    i64,
}

impl From<crate::db::audit::AuditRow> for AuditEntry {
    fn from(r: crate::db::audit::AuditRow) -> Self {
        AuditEntry {
            id:            r.id,
            user_id:       r.user_id,
            action:        r.action,
            resource_type: r.resource_type,
            resource_id:   r.resource_id,
            detail:        r.detail,
            ip_addr:       r.ip_addr,
            created_at:    r.created_at,
        }
    }
}

/// `GET /api/admin/audit?limit=50&offset=0`
///
/// Returns the audit log, newest events first.  Requires admin role.
/// Max page size is 200 entries regardless of the `limit` parameter.
pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Query(query): Query<AuditQuery>,
) -> Result<Json<Vec<AuditEntry>>, ApiError> {
    require_admin(&auth_user)?;

    let limit  = query.limit.unwrap_or(50).min(200).max(1);
    let offset = query.offset.unwrap_or(0).max(0);

    let rows = crate::db::audit::list(&state.pool, limit, offset).await?;
    Ok(Json(rows.into_iter().map(AuditEntry::from).collect()))
}

/// `GET /api/admin/audit/user/:id?limit=50&offset=0`
pub async fn list_for_user(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(user_id): Path<i64>,
    Query(query): Query<AuditQuery>,
) -> Result<Json<Vec<AuditEntry>>, ApiError> {
    require_admin(&auth_user)?;

    let limit  = query.limit.unwrap_or(50).min(200).max(1);
    let offset = query.offset.unwrap_or(0).max(0);

    let rows = crate::db::audit::list_for_user(&state.pool, user_id, limit, offset).await?;
    Ok(Json(rows.into_iter().map(AuditEntry::from).collect()))
}

#[derive(Deserialize)]
pub struct AuditResourceQuery {
    pub r#type:  String,
    pub id:      String,
}

/// `GET /api/admin/audit/resource?type=post&id=space/category/slug`
pub async fn list_for_resource(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Query(query): Query<AuditResourceQuery>,
) -> Result<Json<Vec<AuditEntry>>, ApiError> {
    require_admin(&auth_user)?;

    let rows = crate::db::audit::list_for_resource(&state.pool, &query.r#type, &query.id).await?;
    Ok(Json(rows.into_iter().map(AuditEntry::from).collect()))
}
