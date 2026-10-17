use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::api::pagination::clamp_page;
use crate::api::responses::RemovedResponse;
use crate::serve::AppState;

use super::ApiError;

#[derive(Deserialize)]
pub struct PaginationQuery {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct HoneypotListResponse {
    pub entries: Vec<sakka_db::honeypot::HoneypotEntry>,
    pub total: i64,
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    Query(query): Query<PaginationQuery>,
) -> Result<Json<HoneypotListResponse>, ApiError> {
    let (limit, offset) = clamp_page(query.limit, query.offset, 100, 500);
    let entries = sakka_db::honeypot::list_blocked_paginated(&state.pool, limit, offset).await?;
    let total = sakka_db::honeypot::count(&state.pool).await?;

    Ok(Json(HoneypotListResponse { entries, total }))
}

pub async fn unblock(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(ip): Path<String>,
) -> Result<Json<RemovedResponse>, ApiError> {
    let removed = sakka_db::honeypot::unblock(&state.pool, &ip).await?;
    state.crawler_cache.write().await.honeypot_ips.remove(&ip);

    if removed {
        let detail = format!("unblocked ip={ip}");
        let _ = sakka_db::audit::log(
            &state.pool,
            Some(auth_user.id).filter(|&id| id != 0),
            "crawler.honeypot_unblock",
            None,
            None,
            Some(&detail),
            None,
        )
        .await;
    }

    Ok(Json(RemovedResponse { removed }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    /// Regression: same cap-bypass class as the firewall allow/blocklist
    /// handlers — `unwrap_or(100).min(500)` only bounds `limit` from
    /// above, so a negative `limit` sails through unclamped and SQLite's
    /// `LIMIT -1` returns the whole table instead of a bounded page.
    #[tokio::test]
    async fn list_clamps_negative_limit() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        for i in 0..5u8 {
            sakka_db::honeypot::record_hit(&state.pool, &format!("10.0.0.{i}"), "bot")
                .await
                .unwrap();
        }

        let query = Query(PaginationQuery {
            limit: Some(-1),
            offset: Some(-1),
        });
        let Json(page) = list(State(state), query).await.unwrap();
        assert_eq!(
            page.entries.len(),
            1,
            "negative limit must clamp to the floor (1), not disable the cap"
        );
        assert_eq!(page.total, 5, "total must still report the true count");
    }
}
