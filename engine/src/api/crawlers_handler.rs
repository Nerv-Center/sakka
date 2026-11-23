use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};

use crate::serve::AppState;
use mamori::crawlers::{self, CrawlerPolicy};

use super::ApiError;

#[derive(Serialize, schemars::JsonSchema)]
pub struct CrawlerObservationStatus {
    pub observation: crawlers::observation::ObservationSnapshot,
    pub providers: Vec<crawlers::identity::ProviderIdentityStatus>,
}

pub async fn observation_status(
    State(state): State<Arc<AppState>>,
) -> Json<CrawlerObservationStatus> {
    Json(CrawlerObservationStatus {
        observation: state.collection_observer.snapshot(),
        providers: state.crawler_identity.statuses(std::time::Instant::now()),
    })
}

// ── robots.txt preview ──────────────────────────────────────────────

#[derive(Serialize, schemars::JsonSchema)]
pub struct RobotsPreviewResponse {
    pub policy: CrawlerPolicy,
    pub robots_txt: String,
    pub effective: crawlers::CrawlerFlags,
}

pub async fn robots_preview(
    State(state): State<Arc<AppState>>,
) -> Result<Json<RobotsPreviewResponse>, ApiError> {
    let policy_str = sakka_db::settings::crawler_policy(&state.pool).await;
    let policy = CrawlerPolicy::from_str_lossy(&policy_str);
    let flags = if policy == CrawlerPolicy::Custom {
        let settings = sakka_db::settings::crawler_custom_flags(&state.pool).await;
        crawlers::CrawlerFlags::from_db_settings(&settings)
    } else {
        crawlers::CrawlerFlags::from_policy(policy)
    };

    let base_url = crate::site_config::load(&state.project_dir)
        .await
        .map(|c| c.base_url)
        .unwrap_or_default();
    let base_url = base_url.trim_end_matches('/');

    let robots_txt = crawlers::generate_robots_txt(&flags, base_url, crate::CRAWLER_TRAP_PATH);

    Ok(Json(RobotsPreviewResponse {
        policy,
        robots_txt,
        effective: flags,
    }))
}

// ── Canary verification ─────────────────────────────────────────────

#[derive(Deserialize)]
pub struct CanaryVerifyRequest {
    /// The text (HTML or plain) potentially containing a canary token.
    pub text: String,
    /// If provided, verify against this specific page path.
    /// If omitted, just extract the canary fingerprint.
    pub page_path: Option<String>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct CanaryVerifyResponse {
    /// Whether a canary token was found in the text.
    pub found: bool,
    /// If page_path was provided, whether the canary matches that page.
    pub verified: Option<bool>,
    /// The hex-encoded fingerprint of the extracted canary (if found).
    pub fingerprint: Option<String>,
}

pub async fn canary_verify(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<CanaryVerifyRequest>,
) -> Result<Json<CanaryVerifyResponse>, ApiError> {
    let extracted = crawlers::extract_canary(&payload.text);

    let (found, fingerprint) = match extracted {
        Some(bytes) => {
            let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            (true, Some(hex))
        }
        None => (false, None),
    };

    let verified = match (&payload.page_path, found) {
        // No secret yet means no page carries a canary: not verified.
        (Some(path), true) => Some(
            match sakka_db::settings::canary_secret_if_present(&state.pool).await? {
                Some(secret) => crawlers::verify_canary(&payload.text, &secret, path),
                None => false,
            },
        ),
        _ => None,
    };

    Ok(Json(CanaryVerifyResponse {
        found,
        verified,
        fingerprint,
    }))
}
