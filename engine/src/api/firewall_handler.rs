//! Firewall dashboard API — stats, recent blocks, allow/blocklist CRUD.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::{Deserialize, Serialize};

use sakka_security::ip_reputation::{BlockCounters, BlockEvent};
use crate::api::responses::RemovedResponse;
use crate::api::ApiError;
use crate::serve::AppState;

#[derive(Serialize, schemars::JsonSchema)]
pub struct FirewallStatus {
    /// Whether any firewall protection is active
    pub enabled: bool,
    /// Which layers are active
    pub reputation_enabled: bool,
    pub tor_enabled: bool,
    pub vpn_enabled: bool,
    pub geoip_enabled: bool,
    /// Current threshold (reputation only)
    pub threshold: u8,
    /// Block counters since last restart
    pub counters: BlockCounters,
    /// Cache hit rate as percentage (0–100)
    pub cache_hit_rate: f64,
    /// Recent block events, sorted by severity
    pub recent_blocks: Vec<BlockEvent>,
}

/// `GET /api/admin/firewall` — returns firewall status, stats, and recent blocks.
pub async fn get_status(
    State(state): State<Arc<AppState>>,
) -> Result<Json<FirewallStatus>, ApiError> {
    // Clone the checker out from behind the lock and drop the guard before
    // using it — the checker can be swapped by a settings change at any time.
    let checker = state.ip_reputation.read().await.clone();
    Ok(match checker {
        Some(checker) => {
            let counters = checker.block_log.counters();
            let total_cache = counters.cache_hits + counters.cache_misses;
            let cache_hit_rate = if total_cache > 0 {
                (counters.cache_hits as f64 / total_cache as f64) * 100.0
            } else {
                0.0
            };

            Json(FirewallStatus {
                enabled: true,
                reputation_enabled: !checker.providers_empty(),
                tor_enabled: checker.tor_enabled(),
                vpn_enabled: checker.vpn_enabled(),
                geoip_enabled: checker.geoip_enabled(),
                threshold: checker.threshold(),
                counters,
                cache_hit_rate,
                recent_blocks: checker.block_log.recent_blocks(),
            })
        }
        None => Json(FirewallStatus {
            enabled: false,
            reputation_enabled: false,
            tor_enabled: false,
            vpn_enabled: false,
            geoip_enabled: false,
            threshold: 80,
            counters: BlockCounters::default(),
            cache_hit_rate: 0.0,
            recent_blocks: vec![],
        }),
    })
}

// ── Connection log ──────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct LogQuery {
    #[serde(default = "default_page")]
    pub page: i64,
    #[serde(default = "default_limit")]
    pub limit: i64,
}

fn default_page() -> i64 { 1 }
fn default_limit() -> i64 { 50 }

#[derive(Serialize, schemars::JsonSchema)]
pub struct ConnectionLogResponse {
    pub entries: Vec<sakka_db::firewall::ConnectionLogEntry>,
    pub total: i64,
    pub page: i64,
    pub limit: i64,
}

/// `GET /api/admin/firewall/log?page=1&limit=50`
pub async fn get_connection_log(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(query): axum::extract::Query<LogQuery>,
) -> Result<Json<ConnectionLogResponse>, ApiError> {
    let limit = query.limit.clamp(1, 200);
    let offset = (query.page.max(1) - 1) * limit;

    let (entries, total) = tokio::try_join!(
        sakka_db::firewall::log_list(&state.firewall_pool, limit, offset),
        sakka_db::firewall::log_count(&state.firewall_pool),
    )
    .map_err(ApiError::from)?;

    Ok(Json(ConnectionLogResponse {
        entries,
        total,
        page: query.page.max(1),
        limit,
    }))
}

/// `POST /api/admin/firewall/move-to-allow` — move a blocked IP to the allowlist.
pub async fn move_to_allow(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<AddIpPayload>,
) -> Result<impl IntoResponse, ApiError> {
    let entry = sakka_db::firewall::move_block_to_allow(&state.firewall_pool, &payload.ip)
        .await?;
    Ok((StatusCode::OK, Json(entry)))
}

// ── Allow/Blocklist CRUD ────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct AddIpPayload {
    pub ip: String,
    #[serde(default)]
    pub note: String,
}

/// `GET /api/admin/firewall/allowlist`
pub async fn list_allowlist(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<sakka_db::firewall::AllowEntry>>, ApiError> {
    Ok(Json(sakka_db::firewall::allow_list(&state.firewall_pool).await?))
}

/// `POST /api/admin/firewall/allowlist`
pub async fn add_allowlist(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<AddIpPayload>,
) -> Result<impl IntoResponse, ApiError> {
    let entry = sakka_db::firewall::allow_add(&state.firewall_pool, &payload.ip, &payload.note)
        .await?;
    Ok((StatusCode::CREATED, Json(entry)))
}

/// `DELETE /api/admin/firewall/allowlist/{ip}`
pub async fn remove_allowlist(
    State(state): State<Arc<AppState>>,
    Path(ip): Path<String>,
) -> Result<Json<RemovedResponse>, ApiError> {
    let removed = sakka_db::firewall::allow_remove(&state.firewall_pool, &ip).await?;
    Ok(Json(RemovedResponse { removed }))
}

/// `GET /api/admin/firewall/blocklist`
pub async fn list_blocklist(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<sakka_db::firewall::BlocklistEntry>>, ApiError> {
    Ok(Json(sakka_db::firewall::block_list(&state.firewall_pool).await?))
}

/// `POST /api/admin/firewall/blocklist`
pub async fn add_blocklist(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<AddIpPayload>,
) -> Result<impl IntoResponse, ApiError> {
    let entry = sakka_db::firewall::block_add(&state.firewall_pool, &payload.ip, &payload.note)
        .await?;
    Ok((StatusCode::CREATED, Json(entry)))
}

/// `DELETE /api/admin/firewall/blocklist/{ip}`
pub async fn remove_blocklist(
    State(state): State<Arc<AppState>>,
    Path(ip): Path<String>,
) -> Result<Json<RemovedResponse>, ApiError> {
    let removed = sakka_db::firewall::block_remove(&state.firewall_pool, &ip).await?;
    Ok(Json(RemovedResponse { removed }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    // ── get_status ─────────────────────────────────────────────────────

    #[tokio::test]
    async fn test_get_status_no_reputation() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let Json(status) = get_status(State(state)).await.unwrap();

        assert!(!status.enabled);
        assert!(!status.reputation_enabled);
        assert!(!status.tor_enabled);
        assert!(!status.vpn_enabled);
        assert!(!status.geoip_enabled);
        assert_eq!(status.threshold, 80);
        assert_eq!(status.counters.reputation, 0);
        assert_eq!(status.counters.tor, 0);
        assert_eq!(status.counters.geo, 0);
        assert_eq!(status.counters.vpn, 0);
        assert_eq!(status.counters.allowed, 0);
        assert_eq!(status.counters.cache_hits, 0);
        assert_eq!(status.counters.cache_misses, 0);
        assert_eq!(status.cache_hit_rate, 0.0);
        assert!(status.recent_blocks.is_empty());
    }

    /// Proves swap visibility: writing a checker into `state.ip_reputation`
    /// is seen by a handler reading through the SAME `Arc<AppState>` handle,
    /// with no rebuild or replacement of `state` itself.
    ///
    /// Uses a provider-backed config (`abuseipdb_key`) rather than
    /// `block_tor`/`block_vpn`: `IpReputationChecker::new` runs a
    /// synchronous network fetch when either of those layers is enabled
    /// (`TorExitList`/`VpnList::refresh()`), which `sakka-security`'s own
    /// tests avoid for the same reason. A provider key alone activates the
    /// checker (`has_any_protection`) with no fetch at construction time —
    /// the provider's own network call only happens lazily inside
    /// `is_allowed`, which `get_status` never calls.
    #[tokio::test]
    async fn test_get_status_reflects_swapped_checker() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let Json(before) = get_status(State(state.clone())).await.unwrap();
        assert!(!before.enabled);

        let config = sakka_security::ip_reputation::IpReputationConfig {
            enabled: true,
            abuseipdb_key: Some("test-key".to_string()),
            ..Default::default()
        };
        let checker = sakka_security::ip_reputation::IpReputationChecker::new(&config)
            .expect("checker must build with a provider configured");
        *state.ip_reputation.write().await = Some(Arc::new(checker));

        let Json(after) = get_status(State(state)).await.unwrap();
        assert!(after.enabled);
        assert!(after.reputation_enabled);
    }

    // ── get_connection_log ─────────────────────────────────────────────

    #[tokio::test]
    async fn test_get_connection_log_empty() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let query = axum::extract::Query(LogQuery {
            page: default_page(),
            limit: default_limit(),
        });
        let Json(resp) = get_connection_log(State(state), query).await.unwrap();

        assert!(resp.entries.is_empty());
        assert_eq!(resp.total, 0);
        assert_eq!(resp.page, 1);
        assert_eq!(resp.limit, 50);
    }

    #[tokio::test]
    async fn test_get_connection_log_clamps_limit() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // Limit above 200 should be clamped
        let query = axum::extract::Query(LogQuery { page: 1, limit: 999 });
        let Json(resp) = get_connection_log(State(state.clone()), query).await.unwrap();
        assert_eq!(resp.limit, 200);

        // Limit below 1 should be clamped
        let query = axum::extract::Query(LogQuery { page: 1, limit: 0 });
        let Json(resp) = get_connection_log(State(state.clone()), query).await.unwrap();
        assert_eq!(resp.limit, 1);

        // Page below 1 should be clamped
        let query = axum::extract::Query(LogQuery { page: -5, limit: 50 });
        let Json(resp) = get_connection_log(State(state), query).await.unwrap();
        assert_eq!(resp.page, 1);
    }

    // ── allowlist CRUD ─────────────────────────────────────────────────

    #[tokio::test]
    async fn test_list_allowlist_empty() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let Json(list) = list_allowlist(State(state)).await.unwrap();
        assert!(list.is_empty());
    }

    #[tokio::test]
    async fn test_add_and_list_allowlist() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let payload = AddIpPayload { ip: "10.0.0.1".to_string(), note: String::new() };
        add_allowlist(State(state.clone()), Json(payload)).await.unwrap();

        let Json(list) = list_allowlist(State(state)).await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].ip, "10.0.0.1");
    }

    #[tokio::test]
    async fn test_remove_allowlist() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let payload = AddIpPayload { ip: "10.0.0.2".to_string(), note: String::new() };
        add_allowlist(State(state.clone()), Json(payload)).await.unwrap();

        let Json(result) = remove_allowlist(State(state.clone()), Path("10.0.0.2".to_string()))
            .await
            .unwrap();
        assert!(result.removed);

        let Json(list) = list_allowlist(State(state)).await.unwrap();
        assert!(list.is_empty());
    }

    #[tokio::test]
    async fn test_add_allowlist_with_note() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let payload = AddIpPayload {
            ip: "192.168.1.100".to_string(),
            note: "Office gateway".to_string(),
        };
        add_allowlist(State(state.clone()), Json(payload)).await.unwrap();

        let Json(list) = list_allowlist(State(state)).await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].ip, "192.168.1.100");
        assert_eq!(list[0].note, "Office gateway");
    }

    // ── blocklist CRUD ─────────────────────────────────────────────────

    #[tokio::test]
    async fn test_list_blocklist_empty() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let Json(list) = list_blocklist(State(state)).await.unwrap();
        assert!(list.is_empty());
    }

    #[tokio::test]
    async fn test_add_and_list_blocklist() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let payload = AddIpPayload { ip: "203.0.113.50".to_string(), note: "Spam source".to_string() };
        add_blocklist(State(state.clone()), Json(payload)).await.unwrap();

        let Json(list) = list_blocklist(State(state)).await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].ip, "203.0.113.50");
        assert_eq!(list[0].reason, "Spam source");
    }

    #[tokio::test]
    async fn test_remove_blocklist() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let payload = AddIpPayload { ip: "203.0.113.51".to_string(), note: String::new() };
        add_blocklist(State(state.clone()), Json(payload)).await.unwrap();

        let Json(result) = remove_blocklist(State(state.clone()), Path("203.0.113.51".to_string()))
            .await
            .unwrap();
        assert!(result.removed);

        let Json(list) = list_blocklist(State(state)).await.unwrap();
        assert!(list.is_empty());
    }

    // ── move_to_allow ──────────────────────────────────────────────────

    #[tokio::test]
    async fn test_move_to_allow() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // First add to blocklist
        let payload = AddIpPayload { ip: "198.51.100.1".to_string(), note: "False positive".to_string() };
        add_blocklist(State(state.clone()), Json(payload)).await.unwrap();

        // Move to allowlist
        let payload = AddIpPayload { ip: "198.51.100.1".to_string(), note: String::new() };
        move_to_allow(State(state.clone()), Json(payload)).await.unwrap();

        // Blocklist should be empty
        let Json(blocks) = list_blocklist(State(state.clone())).await.unwrap();
        assert!(blocks.is_empty());

        // Allowlist should contain the moved IP
        let Json(allows) = list_allowlist(State(state)).await.unwrap();
        assert_eq!(allows.len(), 1);
        assert_eq!(allows[0].ip, "198.51.100.1");
        assert_eq!(allows[0].note, "Moved from blocklist");
    }
}
