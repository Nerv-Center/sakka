//! Firewall dashboard API — stats, recent blocks, allow/blocklist CRUD.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::{Deserialize, Serialize};

use sakka_security::ip_reputation::{BlockCounters, BlockEvent};
use crate::serve::AppState;

#[derive(Serialize)]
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
) -> Json<FirewallStatus> {
    match &state.ip_reputation {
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
    }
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

#[derive(Serialize)]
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
) -> Result<Json<ConnectionLogResponse>, StatusCode> {
    let limit = query.limit.clamp(1, 200);
    let offset = (query.page.max(1) - 1) * limit;

    let (entries, total) = tokio::try_join!(
        sakka_db::firewall::log_list(&state.firewall_pool, limit, offset),
        sakka_db::firewall::log_count(&state.firewall_pool),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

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
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let entry = sakka_db::firewall::move_block_to_allow(&state.firewall_pool, &payload.ip)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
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
) -> Result<Json<Vec<sakka_db::firewall::AllowEntry>>, StatusCode> {
    sakka_db::firewall::allow_list(&state.firewall_pool)
        .await
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

/// `POST /api/admin/firewall/allowlist`
pub async fn add_allowlist(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<AddIpPayload>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let entry = sakka_db::firewall::allow_add(&state.firewall_pool, &payload.ip, &payload.note)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok((StatusCode::CREATED, Json(entry)))
}

/// `DELETE /api/admin/firewall/allowlist/{ip}`
pub async fn remove_allowlist(
    State(state): State<Arc<AppState>>,
    Path(ip): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let removed = sakka_db::firewall::allow_remove(&state.firewall_pool, &ip)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(serde_json::json!({ "removed": removed })))
}

/// `GET /api/admin/firewall/blocklist`
pub async fn list_blocklist(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<sakka_db::firewall::BlockEntry>>, StatusCode> {
    sakka_db::firewall::block_list(&state.firewall_pool)
        .await
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

/// `POST /api/admin/firewall/blocklist`
pub async fn add_blocklist(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<AddIpPayload>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let entry = sakka_db::firewall::block_add(&state.firewall_pool, &payload.ip, &payload.note)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok((StatusCode::CREATED, Json(entry)))
}

/// `DELETE /api/admin/firewall/blocklist/{ip}`
pub async fn remove_blocklist(
    State(state): State<Arc<AppState>>,
    Path(ip): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let removed = sakka_db::firewall::block_remove(&state.firewall_pool, &ip)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(serde_json::json!({ "removed": removed })))
}
