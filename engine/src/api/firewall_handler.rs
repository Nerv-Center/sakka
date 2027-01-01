//! Firewall dashboard API — stats, recent blocks, allow/blocklist CRUD.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

use crate::api::pagination::{clamp_limit, clamp_page};
use crate::api::responses::RemovedResponse;
use crate::api::{ApiError, auth::AuthUser};
use crate::serve::AppState;
use mamori::ip_reputation::{BlockCounters, BlockEvent, HourlyBucket, ProviderStatus};

#[cfg(test)]
mod inflight_remove_tests;
#[cfg(test)]
mod inflight_write_tests;

#[derive(Serialize, schemars::JsonSchema)]
pub struct FirewallStatus {
    /// Whether any firewall protection is active
    pub enabled: bool,
    /// Which layers are active
    pub reputation_enabled: bool,
    /// Live state of each configured reputation provider. `reputation_enabled`
    /// only says a provider is *configured*; an entry here can still be
    /// `paused` (circuit breaker) or `quota-spent` (at the provider's
    /// published call allowance), which is the difference between the layer
    /// judging visitors and merely being switched on. Empty when no
    /// provider is configured.
    pub providers: Vec<ProviderStatus>,
    pub tor_enabled: bool,
    /// Tor exit IPs currently loaded. `None` when Tor blocking is off;
    /// `Some(0)` means the layer is on but the list hasn't loaded any
    /// entries — distinct from `None`, and worth surfacing separately
    /// from `tor_enabled` since a dead/broken list URL still reads as
    /// "enabled" while enforcing nothing.
    pub tor_list_len: Option<usize>,
    pub vpn_enabled: bool,
    /// VPN/datacenter CIDR ranges currently loaded. Same `None`/`Some(0)`
    /// distinction as `tor_list_len`.
    pub vpn_list_len: Option<usize>,
    pub geoip_enabled: bool,
    /// Current threshold (reputation only)
    pub threshold: u8,
    /// Block counters since last restart
    pub counters: BlockCounters,
    /// Cache hit rate as percentage (0–100)
    pub cache_hit_rate: f64,
    /// Recent block events, sorted by severity
    pub recent_blocks: Vec<BlockEvent>,
    /// Block counts bucketed by hour, oldest first, most recent 24 hours
    pub hourly_blocks: Vec<HourlyBucket>,
    /// The single most recently blocked occurrence
    pub last_block: Option<BlockEvent>,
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
                providers: checker.provider_statuses(),
                tor_enabled: checker.tor_enabled(),
                tor_list_len: checker.tor_list_len(),
                vpn_enabled: checker.vpn_enabled(),
                vpn_list_len: checker.vpn_list_len(),
                geoip_enabled: checker.geoip_enabled(),
                threshold: checker.threshold(),
                counters,
                cache_hit_rate,
                recent_blocks: checker.block_log.recent_blocks(),
                hourly_blocks: checker.block_log.hourly_blocks(),
                last_block: checker.block_log.last_block(),
            })
        }
        None => Json(FirewallStatus {
            enabled: false,
            reputation_enabled: false,
            providers: Vec::new(),
            tor_enabled: false,
            tor_list_len: None,
            vpn_enabled: false,
            vpn_list_len: None,
            geoip_enabled: false,
            threshold: 80,
            counters: BlockCounters::default(),
            cache_hit_rate: 0.0,
            recent_blocks: vec![],
            hourly_blocks: vec![],
            last_block: None,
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

fn default_page() -> i64 {
    1
}
fn default_limit() -> i64 {
    50
}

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
    // `LogQuery.limit` is a bare `i64` (serde-defaulted, not `Option`), so
    // only the limit half of the shared helper applies here; `offset` is
    // derived from `page`, not caller-supplied directly, and stays safe
    // because `page.max(1)` keeps `page - 1` non-negative once `limit` is
    // floored to a positive value.
    let limit = clamp_limit(Some(query.limit), default_limit(), 200);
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
    Extension(actor): Extension<AuthUser>,
    headers: HeaderMap,
    Json(payload): Json<AddIpPayload>,
) -> Result<impl IntoResponse, ApiError> {
    check_address(&payload.ip)?;
    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &actor, &headers, false)
            .await?;
    let entry =
        sakka_db::firewall::move_block_to_allow(&mut writer, &state.firewall_pool, &payload.ip)
            .await?;
    refresh_firewall_snapshot(&state).await?;
    writer.commit().await?;
    Ok((StatusCode::OK, Json(entry)))
}

// ── Allow/Blocklist CRUD ────────────────────────────────────────────────────

/// Apply a successful rule write before its API response returns and before
/// the writer releases the admission policy lock.
async fn refresh_firewall_snapshot(state: &AppState) -> Result<(), ApiError> {
    state.firewall_gate().reload().await?;
    Ok(())
}

/// Refuse a rule for something that is not an address, with the reason.
fn check_address(ip: &str) -> Result<(), ApiError> {
    sakka_db::firewall::validate_ip_or_cidr(ip).map_err(ApiError::bad_request)
}

#[derive(Deserialize)]
pub struct AddIpPayload {
    pub ip: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Deserialize)]
pub struct PaginationQuery {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct AllowlistResponse {
    pub entries: Vec<sakka_db::firewall::AllowEntry>,
    pub total: i64,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct BlocklistResponse {
    pub entries: Vec<sakka_db::firewall::BlocklistEntry>,
    pub total: i64,
}

/// `GET /api/admin/firewall/allowlist?limit=100&offset=0`
pub async fn list_allowlist(
    State(state): State<Arc<AppState>>,
    Query(query): Query<PaginationQuery>,
) -> Result<Json<AllowlistResponse>, ApiError> {
    let (limit, offset) = clamp_page(query.limit, query.offset, 100, 500);

    let (entries, total) = tokio::try_join!(
        sakka_db::firewall::allow_list_paginated(&state.firewall_pool, limit, offset),
        sakka_db::firewall::allow_count(&state.firewall_pool),
    )
    .map_err(ApiError::from)?;

    Ok(Json(AllowlistResponse { entries, total }))
}

/// `POST /api/admin/firewall/allowlist`
pub async fn add_allowlist(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<AuthUser>,
    headers: HeaderMap,
    Json(payload): Json<AddIpPayload>,
) -> Result<impl IntoResponse, ApiError> {
    check_address(&payload.ip)?;
    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &actor, &headers, false)
            .await?;
    let entry = sakka_db::firewall::allow_add(
        &mut writer,
        &state.firewall_pool,
        &payload.ip,
        &payload.note,
    )
    .await?;
    refresh_firewall_snapshot(&state).await?;
    writer.commit().await?;
    Ok((StatusCode::CREATED, Json(entry)))
}

/// `DELETE /api/admin/firewall/allowlist/{ip}`
pub async fn remove_allowlist(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<AuthUser>,
    headers: HeaderMap,
    Path(ip): Path<String>,
) -> Result<Json<RemovedResponse>, ApiError> {
    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &actor, &headers, false)
            .await?;
    let removed = sakka_db::firewall::allow_remove(&mut writer, &state.firewall_pool, &ip).await?;
    if removed {
        refresh_firewall_snapshot(&state).await?;
    }
    writer.commit().await?;
    Ok(Json(RemovedResponse { removed }))
}

/// `GET /api/admin/firewall/blocklist?limit=100&offset=0`
pub async fn list_blocklist(
    State(state): State<Arc<AppState>>,
    Query(query): Query<PaginationQuery>,
) -> Result<Json<BlocklistResponse>, ApiError> {
    let (limit, offset) = clamp_page(query.limit, query.offset, 100, 500);

    let (entries, total) = tokio::try_join!(
        sakka_db::firewall::block_list_paginated(&state.firewall_pool, limit, offset),
        sakka_db::firewall::block_count(&state.firewall_pool),
    )
    .map_err(ApiError::from)?;

    Ok(Json(BlocklistResponse { entries, total }))
}

/// `POST /api/admin/firewall/blocklist`
pub async fn add_blocklist(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<AuthUser>,
    headers: HeaderMap,
    Json(payload): Json<AddIpPayload>,
) -> Result<impl IntoResponse, ApiError> {
    check_address(&payload.ip)?;
    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &actor, &headers, false)
            .await?;
    let entry = sakka_db::firewall::block_add(
        &mut writer,
        &state.firewall_pool,
        &payload.ip,
        &payload.note,
    )
    .await?;
    refresh_firewall_snapshot(&state).await?;
    writer.commit().await?;
    Ok((StatusCode::CREATED, Json(entry)))
}

/// `DELETE /api/admin/firewall/blocklist/{ip}`
pub async fn remove_blocklist(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<AuthUser>,
    headers: HeaderMap,
    Path(ip): Path<String>,
) -> Result<Json<RemovedResponse>, ApiError> {
    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &actor, &headers, false)
            .await?;
    let removed = sakka_db::firewall::block_remove(&mut writer, &state.firewall_pool, &ip).await?;
    if removed {
        refresh_firewall_snapshot(&state).await?;
    }
    writer.commit().await?;
    Ok(Json(RemovedResponse { removed }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn global_admin() -> Extension<AuthUser> {
        Extension(AuthUser {
            id: 0,
            username: "test-global-token".into(),
            role: "admin".into(),
        })
    }

    async fn add_allowlist(
        state: State<Arc<AppState>>,
        payload: Json<AddIpPayload>,
    ) -> Result<impl IntoResponse, ApiError> {
        super::add_allowlist(state, global_admin(), HeaderMap::new(), payload).await
    }

    async fn add_blocklist(
        state: State<Arc<AppState>>,
        payload: Json<AddIpPayload>,
    ) -> Result<impl IntoResponse, ApiError> {
        super::add_blocklist(state, global_admin(), HeaderMap::new(), payload).await
    }

    async fn move_to_allow(
        state: State<Arc<AppState>>,
        payload: Json<AddIpPayload>,
    ) -> Result<impl IntoResponse, ApiError> {
        super::move_to_allow(state, global_admin(), HeaderMap::new(), payload).await
    }

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    /// Default `limit`/`offset` (100, 0) — every existing allow/blocklist
    /// test exercises the un-paginated common case.
    fn no_pagination() -> Query<PaginationQuery> {
        Query(PaginationQuery {
            limit: None,
            offset: None,
        })
    }

    #[tokio::test]
    async fn new_block_is_active_when_admin_request_returns() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let ip = "203.0.113.78";

        let result = add_blocklist(
            State(state.clone()),
            Json(AddIpPayload {
                ip: ip.into(),
                note: "synthetic immediate block proof".into(),
            }),
        )
        .await
        .unwrap()
        .into_response();
        assert_eq!(result.status(), StatusCode::CREATED);
        assert!(
            state.firewall_cache.read().await.is_blocked(ip),
            "a successful admin block must apply to the next request"
        );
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
        assert_eq!(
            status.tor_list_len, None,
            "layer off must read None, not Some(0)"
        );
        assert!(!status.vpn_enabled);
        assert_eq!(
            status.vpn_list_len, None,
            "layer off must read None, not Some(0)"
        );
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
        assert!(status.hourly_blocks.is_empty());
        assert!(status.last_block.is_none());
    }

    /// Proves swap visibility: writing a checker into `state.ip_reputation`
    /// is seen by a handler reading through the SAME `Arc<AppState>` handle,
    /// with no rebuild or replacement of `state` itself.
    ///
    /// Uses a provider-backed config (`abuseipdb_key`) rather than
    /// `block_tor`/`block_vpn`: `IpReputationChecker::new` runs a
    /// synchronous network fetch when either of those layers is enabled
    /// (`TorExitList`/`VpnList::refresh()`), which `mamori`'s own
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

        let config = mamori::ip_reputation::IpReputationConfig {
            enabled: true,
            abuseipdb_key: Some("test-key".to_string()),
            ..Default::default()
        };
        let checker = mamori::ip_reputation::IpReputationChecker::new(&config)
            .expect("checker must build with a provider configured");
        *state.ip_reputation.write().await = Some(Arc::new(checker));

        let Json(after) = get_status(State(state)).await.unwrap();
        assert!(after.enabled);
        assert!(after.reputation_enabled);
    }

    /// `FirewallStatus.hourly_blocks`/`last_block` must reflect the checker's
    /// `BlockLog`, not just carry empty defaults forever — proves the wiring,
    /// not just the struct shape.
    #[tokio::test]
    async fn test_get_status_reports_hourly_blocks_and_last_block() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let config = mamori::ip_reputation::IpReputationConfig {
            enabled: true,
            abuseipdb_key: Some("test-key".to_string()),
            ..Default::default()
        };
        let checker = mamori::ip_reputation::IpReputationChecker::new(&config)
            .expect("checker must build with a provider configured");
        let ip: std::net::IpAddr = "203.0.113.9".parse().unwrap();
        checker.block_log.record_block(
            ip,
            mamori::ip_reputation::BlockReason::Reputation {
                score: 90,
                provider: "abuseipdb",
            },
        );
        *state.ip_reputation.write().await = Some(Arc::new(checker));

        let Json(status) = get_status(State(state)).await.unwrap();

        assert_eq!(
            status.hourly_blocks.len(),
            1,
            "one block must open one hourly bucket"
        );
        assert_eq!(status.hourly_blocks[0].reputation, 1);

        let last = status
            .last_block
            .expect("last_block must be populated after a block");
        assert_eq!(last.ip, "203.0.113.9");
        assert_eq!(last.score, Some(90));
    }

    /// A layer that's on but whose list never loaded (or a dead/broken
    /// list URL kept the fetch permanently failing) must report
    /// `Some(0)`, not `None` — `None` means the layer is off, which is a
    /// different admin-facing situation entirely. Builds the checker via
    /// `new_with_carried` with an already-constructed (empty) `VpnList`
    /// so this stays network-free: `IpReputationChecker::new` would
    /// perform a real blocking fetch the moment `block_vpn` is set,
    /// same reason the other tests in this module avoid it.
    #[tokio::test]
    async fn test_get_status_reports_zero_for_active_but_empty_vpn_list() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let config = mamori::ip_reputation::IpReputationConfig {
            enabled: true,
            block_vpn: true,
            ..Default::default()
        };
        let carried = mamori::ip_reputation::CarriedState {
            vpn_list: Some(Arc::new(mamori::ip_reputation::VpnList::new())),
            ..Default::default()
        };
        let checker =
            mamori::ip_reputation::IpReputationChecker::new_with_carried(&config, carried)
                .expect("vpn blocking alone activates the checker");
        *state.ip_reputation.write().await = Some(Arc::new(checker));

        let Json(status) = get_status(State(state)).await.unwrap();

        assert!(
            status.vpn_enabled,
            "the toggle itself must still read enabled"
        );
        assert_eq!(
            status.vpn_list_len,
            Some(0),
            "on but empty must be Some(0), not None"
        );
        assert_eq!(
            status.tor_list_len, None,
            "tor was never enabled on this checker"
        );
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
        let query = axum::extract::Query(LogQuery {
            page: 1,
            limit: 999,
        });
        let Json(resp) = get_connection_log(State(state.clone()), query)
            .await
            .unwrap();
        assert_eq!(resp.limit, 200);

        // Limit below 1 should be clamped
        let query = axum::extract::Query(LogQuery { page: 1, limit: 0 });
        let Json(resp) = get_connection_log(State(state.clone()), query)
            .await
            .unwrap();
        assert_eq!(resp.limit, 1);

        // Page below 1 should be clamped
        let query = axum::extract::Query(LogQuery {
            page: -5,
            limit: 50,
        });
        let Json(resp) = get_connection_log(State(state), query).await.unwrap();
        assert_eq!(resp.page, 1);
    }

    // ── allowlist CRUD ─────────────────────────────────────────────────

    #[tokio::test]
    async fn test_list_allowlist_empty() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let Json(list) = list_allowlist(State(state), no_pagination()).await.unwrap();
        assert!(list.entries.is_empty());
        assert_eq!(list.total, 0);
    }

    #[tokio::test]
    async fn test_add_and_list_allowlist() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let payload = AddIpPayload {
            ip: "10.0.0.1".to_string(),
            note: String::new(),
        };
        add_allowlist(State(state.clone()), Json(payload))
            .await
            .unwrap();

        let Json(list) = list_allowlist(State(state), no_pagination()).await.unwrap();
        assert_eq!(list.entries.len(), 1);
        assert_eq!(list.total, 1);
        assert_eq!(list.entries[0].ip, "10.0.0.1");
    }

    #[tokio::test]
    async fn test_remove_allowlist() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let payload = AddIpPayload {
            ip: "10.0.0.2".to_string(),
            note: String::new(),
        };
        add_allowlist(State(state.clone()), Json(payload))
            .await
            .unwrap();

        let Json(result) = remove_allowlist(
            State(state.clone()),
            global_admin(),
            HeaderMap::new(),
            Path("10.0.0.2".to_string()),
        )
        .await
        .unwrap();
        assert!(result.removed);

        let Json(list) = list_allowlist(State(state), no_pagination()).await.unwrap();
        assert!(list.entries.is_empty());
    }

    #[tokio::test]
    async fn test_add_allowlist_with_note() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let payload = AddIpPayload {
            ip: "192.168.1.100".to_string(),
            note: "Office gateway".to_string(),
        };
        add_allowlist(State(state.clone()), Json(payload))
            .await
            .unwrap();

        let Json(list) = list_allowlist(State(state), no_pagination()).await.unwrap();
        assert_eq!(list.entries.len(), 1);
        assert_eq!(list.entries[0].ip, "192.168.1.100");
        assert_eq!(list.entries[0].note, "Office gateway");
    }

    /// Proves the handler actually forwards `limit`/`offset` to the DB layer
    /// (not just accepting and ignoring the query) and reports the true
    /// total independent of the page size — the DB-layer cap itself is
    /// covered by `sakka-db`'s own regression test.
    #[tokio::test]
    async fn test_list_allowlist_respects_limit_and_offset() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        for i in 0..5u8 {
            let payload = AddIpPayload {
                ip: format!("10.0.0.{i}"),
                note: String::new(),
            };
            add_allowlist(State(state.clone()), Json(payload))
                .await
                .unwrap();
        }

        let query = Query(PaginationQuery {
            limit: Some(2),
            offset: Some(0),
        });
        let Json(page1) = list_allowlist(State(state.clone()), query).await.unwrap();
        assert_eq!(page1.entries.len(), 2);
        assert_eq!(
            page1.total, 5,
            "total must reflect the whole table, not the page"
        );

        let query = Query(PaginationQuery {
            limit: Some(2),
            offset: Some(4),
        });
        let Json(page3) = list_allowlist(State(state), query).await.unwrap();
        assert_eq!(
            page3.entries.len(),
            1,
            "offset 4 with 5 rows leaves exactly one"
        );
    }

    /// Regression: a negative `limit` must not disable the cap. SQLite
    /// treats `LIMIT -1` as "no limit" — `unwrap_or(100).min(500)` only
    /// bounds the value from above, so `limit=-1` sailed through unclamped
    /// and the whole table came back instead of a bounded page.
    #[tokio::test]
    async fn test_list_allowlist_clamps_negative_limit() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        for i in 0..5u8 {
            let payload = AddIpPayload {
                ip: format!("10.0.0.{i}"),
                note: String::new(),
            };
            add_allowlist(State(state.clone()), Json(payload))
                .await
                .unwrap();
        }

        let query = Query(PaginationQuery {
            limit: Some(-1),
            offset: Some(-1),
        });
        let Json(page) = list_allowlist(State(state), query).await.unwrap();
        assert_eq!(
            page.entries.len(),
            1,
            "negative limit must clamp to the floor (1), not disable the cap"
        );
        assert_eq!(page.total, 5, "total must still report the true count");
    }

    // ── blocklist CRUD ─────────────────────────────────────────────────

    #[tokio::test]
    async fn test_list_blocklist_empty() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let Json(list) = list_blocklist(State(state), no_pagination()).await.unwrap();
        assert!(list.entries.is_empty());
        assert_eq!(list.total, 0);
    }

    #[tokio::test]
    async fn test_add_and_list_blocklist() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let payload = AddIpPayload {
            ip: "203.0.113.50".to_string(),
            note: "Spam source".to_string(),
        };
        add_blocklist(State(state.clone()), Json(payload))
            .await
            .unwrap();

        let Json(list) = list_blocklist(State(state), no_pagination()).await.unwrap();
        assert_eq!(list.entries.len(), 1);
        assert_eq!(list.total, 1);
        assert_eq!(list.entries[0].ip, "203.0.113.50");
        assert_eq!(list.entries[0].reason, "Spam source");
    }

    #[tokio::test]
    async fn test_remove_blocklist() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let payload = AddIpPayload {
            ip: "203.0.113.51".to_string(),
            note: String::new(),
        };
        add_blocklist(State(state.clone()), Json(payload))
            .await
            .unwrap();

        let Json(result) = remove_blocklist(
            State(state.clone()),
            global_admin(),
            HeaderMap::new(),
            Path("203.0.113.51".to_string()),
        )
        .await
        .unwrap();
        assert!(result.removed);

        let Json(list) = list_blocklist(State(state), no_pagination()).await.unwrap();
        assert!(list.entries.is_empty());
    }

    /// Blocklist counterpart of `test_list_allowlist_respects_limit_and_offset`
    /// — same handler shape, separate table.
    #[tokio::test]
    async fn test_list_blocklist_respects_limit_and_offset() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        for i in 0..5u8 {
            let payload = AddIpPayload {
                ip: format!("203.0.113.{i}"),
                note: String::new(),
            };
            add_blocklist(State(state.clone()), Json(payload))
                .await
                .unwrap();
        }

        let query = Query(PaginationQuery {
            limit: Some(2),
            offset: Some(0),
        });
        let Json(page1) = list_blocklist(State(state.clone()), query).await.unwrap();
        assert_eq!(page1.entries.len(), 2);
        assert_eq!(
            page1.total, 5,
            "total must reflect the whole table, not the page"
        );

        let query = Query(PaginationQuery {
            limit: Some(2),
            offset: Some(4),
        });
        let Json(page3) = list_blocklist(State(state), query).await.unwrap();
        assert_eq!(
            page3.entries.len(),
            1,
            "offset 4 with 5 rows leaves exactly one"
        );
    }

    /// Blocklist counterpart of `test_list_allowlist_clamps_negative_limit`.
    #[tokio::test]
    async fn test_list_blocklist_clamps_negative_limit() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        for i in 0..5u8 {
            let payload = AddIpPayload {
                ip: format!("203.0.113.{i}"),
                note: String::new(),
            };
            add_blocklist(State(state.clone()), Json(payload))
                .await
                .unwrap();
        }

        let query = Query(PaginationQuery {
            limit: Some(-1),
            offset: Some(-1),
        });
        let Json(page) = list_blocklist(State(state), query).await.unwrap();
        assert_eq!(
            page.entries.len(),
            1,
            "negative limit must clamp to the floor (1), not disable the cap"
        );
        assert_eq!(page.total, 5, "total must still report the true count");
    }

    // ── move_to_allow ──────────────────────────────────────────────────

    #[tokio::test]
    async fn test_move_to_allow() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // First add to blocklist
        let payload = AddIpPayload {
            ip: "198.51.100.1".to_string(),
            note: "False positive".to_string(),
        };
        add_blocklist(State(state.clone()), Json(payload))
            .await
            .unwrap();

        // Move to allowlist
        let payload = AddIpPayload {
            ip: "198.51.100.1".to_string(),
            note: String::new(),
        };
        move_to_allow(State(state.clone()), Json(payload))
            .await
            .unwrap();

        // Blocklist should be empty
        let Json(blocks) = list_blocklist(State(state.clone()), no_pagination())
            .await
            .unwrap();
        assert!(blocks.entries.is_empty());

        // Allowlist should contain the moved IP
        let Json(allows) = list_allowlist(State(state), no_pagination()).await.unwrap();
        assert_eq!(allows.entries.len(), 1);
        assert_eq!(allows.entries[0].ip, "198.51.100.1");
        assert_eq!(allows.entries[0].note, "Moved from blocklist");
    }
}
