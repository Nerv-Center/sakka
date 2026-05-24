//! Firewall dashboard API — stats, recent blocks, allow/blocklist CRUD.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use sakka_security::ip_reputation::{BlockCounters, BlockEvent};
use crate::api::auth::AuthUser;
use crate::api::{require_admin, ApiError};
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
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<FirewallStatus>, ApiError> {
    require_admin(&auth_user)?;
    Ok(match &state.ip_reputation {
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
    Extension(auth_user): Extension<AuthUser>,
    axum::extract::Query(query): axum::extract::Query<LogQuery>,
) -> Result<Json<ConnectionLogResponse>, ApiError> {
    require_admin(&auth_user)?;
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
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<AddIpPayload>,
) -> Result<impl IntoResponse, ApiError> {
    require_admin(&auth_user)?;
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
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<Vec<sakka_db::firewall::AllowEntry>>, ApiError> {
    require_admin(&auth_user)?;
    Ok(Json(sakka_db::firewall::allow_list(&state.firewall_pool).await?))
}

/// `POST /api/admin/firewall/allowlist`
pub async fn add_allowlist(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<AddIpPayload>,
) -> Result<impl IntoResponse, ApiError> {
    require_admin(&auth_user)?;
    let entry = sakka_db::firewall::allow_add(&state.firewall_pool, &payload.ip, &payload.note)
        .await?;
    Ok((StatusCode::CREATED, Json(entry)))
}

/// `DELETE /api/admin/firewall/allowlist/{ip}`
pub async fn remove_allowlist(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(ip): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;
    let removed = sakka_db::firewall::allow_remove(&state.firewall_pool, &ip).await?;
    Ok(Json(serde_json::json!({ "removed": removed })))
}

/// `GET /api/admin/firewall/blocklist`
pub async fn list_blocklist(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<Vec<sakka_db::firewall::BlockEntry>>, ApiError> {
    require_admin(&auth_user)?;
    Ok(Json(sakka_db::firewall::block_list(&state.firewall_pool).await?))
}

/// `POST /api/admin/firewall/blocklist`
pub async fn add_blocklist(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<AddIpPayload>,
) -> Result<impl IntoResponse, ApiError> {
    require_admin(&auth_user)?;
    let entry = sakka_db::firewall::block_add(&state.firewall_pool, &payload.ip, &payload.note)
        .await?;
    Ok((StatusCode::CREATED, Json(entry)))
}

/// `DELETE /api/admin/firewall/blocklist/{ip}`
pub async fn remove_blocklist(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(ip): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;
    let removed = sakka_db::firewall::block_remove(&state.firewall_pool, &ip).await?;
    Ok(Json(serde_json::json!({ "removed": removed })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sakka_security::rate_limit::RateLimiter;
    use sakka_media as media;
    use std::time::Duration;
    use tempfile::TempDir;

    fn admin() -> Extension<AuthUser> {
        Extension(AuthUser { id: 1, username: "admin".into(), role: "admin".into() })
    }

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
        let media_backends = media::create_backends(
            &sakka_content::config::MediaConfig::default(),
            tmp,
        )
        .unwrap();
        let default_backend = "local".to_string();
        Arc::new(AppState {
            project_dir:       tmp.to_path_buf(),
            output_dir:        tmp.join("public"),
            api_token_hash:    None,
            instance_host:     None,
            share_secret:      "test-share-secret".into(),
            is_https:          false,
            media_backends,
            default_backend,
            rate_limiter:      RateLimiter::new(100, Duration::from_secs(60)),
            auth_rate_limiter:  RateLimiter::new(100, Duration::from_secs(60)),
            write_rate_limiter: RateLimiter::new(100, Duration::from_secs(60)),
            login_backoff:     Arc::new(sakka_security::login_backoff::LoginBackoff::new(Duration::from_secs(60), Duration::from_secs(1800), 100)),
            package_cache:     Arc::new(crate::api::packages::PackageCache::new()),
            session_cache:     Arc::new(crate::serve::SessionCache::new()),
            pool: pool.clone(),
            lsp_semaphore:     Arc::new(tokio::sync::Semaphore::new(5)),
            conversion_semaphore: Arc::new(tokio::sync::Semaphore::new(4)),
            lsp_tickets:       Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn: {
                let origin = url::Url::parse("http://localhost:8080").unwrap();
                Arc::new(
                    webauthn_rs::prelude::WebauthnBuilder::new("localhost", &origin)
                        .unwrap()
                        .rp_name("Sakka Test")
                        .build()
                        .unwrap(),
                )
            },
            webauthn_reg_states:  Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn_auth_states: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_providers:      Vec::new(),
            oidc_states:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_exchange_codes: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            mfa_pending:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            totp_pending:        Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            preview_store:       Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            ip_reputation:       None,
            firewall_pool:       sakka_db::firewall::init_in_memory().await.unwrap(),
            crawler_cache:       Arc::new(tokio::sync::RwLock::new(crate::serve::CrawlerCache {
                flags: sakka_security::crawlers::CrawlerFlags::from_policy(sakka_security::crawlers::CrawlerPolicy::Standard),
                honeypot_ips: Default::default(),
            })),
            firewall_cache:      Arc::new(tokio::sync::RwLock::new(sakka_db::firewall::FirewallSnapshot::empty())),
            commit_queue: sakka_git::CommitQueue::spawn(tmp.to_path_buf(), std::time::Duration::from_millis(10)),
            build_queue: crate::builder::BuildQueue::new(tmp.to_path_buf(), tmp.to_path_buf(), pool.clone()),
        })
    }

    // ── get_status ─────────────────────────────────────────────────────

    #[tokio::test]
    async fn test_get_status_no_reputation() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let Json(status) = get_status(State(state), admin()).await.unwrap();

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

    // ── get_connection_log ─────────────────────────────────────────────

    #[tokio::test]
    async fn test_get_connection_log_empty() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let query = axum::extract::Query(LogQuery {
            page: default_page(),
            limit: default_limit(),
        });
        let Json(resp) = get_connection_log(State(state), admin(), query).await.unwrap();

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
        let Json(resp) = get_connection_log(State(state.clone()), admin(), query).await.unwrap();
        assert_eq!(resp.limit, 200);

        // Limit below 1 should be clamped
        let query = axum::extract::Query(LogQuery { page: 1, limit: 0 });
        let Json(resp) = get_connection_log(State(state.clone()), admin(), query).await.unwrap();
        assert_eq!(resp.limit, 1);

        // Page below 1 should be clamped
        let query = axum::extract::Query(LogQuery { page: -5, limit: 50 });
        let Json(resp) = get_connection_log(State(state), admin(), query).await.unwrap();
        assert_eq!(resp.page, 1);
    }

    // ── allowlist CRUD ─────────────────────────────────────────────────

    #[tokio::test]
    async fn test_list_allowlist_empty() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let Json(list) = list_allowlist(State(state), admin()).await.unwrap();
        assert!(list.is_empty());
    }

    #[tokio::test]
    async fn test_add_and_list_allowlist() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let payload = AddIpPayload { ip: "10.0.0.1".to_string(), note: String::new() };
        add_allowlist(State(state.clone()), admin(), Json(payload)).await.unwrap();

        let Json(list) = list_allowlist(State(state), admin()).await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].ip, "10.0.0.1");
    }

    #[tokio::test]
    async fn test_remove_allowlist() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let payload = AddIpPayload { ip: "10.0.0.2".to_string(), note: String::new() };
        add_allowlist(State(state.clone()), admin(), Json(payload)).await.unwrap();

        let Json(result) = remove_allowlist(State(state.clone()), admin(), Path("10.0.0.2".to_string()))
            .await
            .unwrap();
        assert_eq!(result["removed"], serde_json::json!(true));

        let Json(list) = list_allowlist(State(state), admin()).await.unwrap();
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
        add_allowlist(State(state.clone()), admin(), Json(payload)).await.unwrap();

        let Json(list) = list_allowlist(State(state), admin()).await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].ip, "192.168.1.100");
        assert_eq!(list[0].note, "Office gateway");
    }

    // ── blocklist CRUD ─────────────────────────────────────────────────

    #[tokio::test]
    async fn test_list_blocklist_empty() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let Json(list) = list_blocklist(State(state), admin()).await.unwrap();
        assert!(list.is_empty());
    }

    #[tokio::test]
    async fn test_add_and_list_blocklist() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let payload = AddIpPayload { ip: "203.0.113.50".to_string(), note: "Spam source".to_string() };
        add_blocklist(State(state.clone()), admin(), Json(payload)).await.unwrap();

        let Json(list) = list_blocklist(State(state), admin()).await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].ip, "203.0.113.50");
        assert_eq!(list[0].reason, "Spam source");
    }

    #[tokio::test]
    async fn test_remove_blocklist() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let payload = AddIpPayload { ip: "203.0.113.51".to_string(), note: String::new() };
        add_blocklist(State(state.clone()), admin(), Json(payload)).await.unwrap();

        let Json(result) = remove_blocklist(State(state.clone()), admin(), Path("203.0.113.51".to_string()))
            .await
            .unwrap();
        assert_eq!(result["removed"], serde_json::json!(true));

        let Json(list) = list_blocklist(State(state), admin()).await.unwrap();
        assert!(list.is_empty());
    }

    // ── move_to_allow ──────────────────────────────────────────────────

    #[tokio::test]
    async fn test_move_to_allow() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // First add to blocklist
        let payload = AddIpPayload { ip: "198.51.100.1".to_string(), note: "False positive".to_string() };
        add_blocklist(State(state.clone()), admin(), Json(payload)).await.unwrap();

        // Move to allowlist
        let payload = AddIpPayload { ip: "198.51.100.1".to_string(), note: String::new() };
        move_to_allow(State(state.clone()), admin(), Json(payload)).await.unwrap();

        // Blocklist should be empty
        let Json(blocks) = list_blocklist(State(state.clone()), admin()).await.unwrap();
        assert!(blocks.is_empty());

        // Allowlist should contain the moved IP
        let Json(allows) = list_allowlist(State(state), admin()).await.unwrap();
        assert_eq!(allows.len(), 1);
        assert_eq!(allows[0].ip, "198.51.100.1");
        assert_eq!(allows[0].note, "Moved from blocklist");
    }
}
