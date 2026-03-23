//! Firewall dashboard API — stats, recent blocks, config status.

use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::Serialize;

use crate::ip_reputation::{BlockCounters, BlockEvent};
use crate::serve::AppState;

#[derive(Serialize)]
pub struct FirewallStatus {
    /// Whether any firewall protection is active
    pub enabled: bool,
    /// Which layers are active
    pub reputation_enabled: bool,
    pub tor_enabled: bool,
    pub vpn_enabled: bool,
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
            threshold: 80,
            counters: BlockCounters::default(),
            cache_hit_rate: 0.0,
            recent_blocks: vec![],
        }),
    }
}
