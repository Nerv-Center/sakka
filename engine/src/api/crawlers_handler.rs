use std::sync::Arc;

use axum::extract::State;
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use sakka_security::crawlers::{self, CrawlerPolicy};
use crate::serve::AppState;

use sakka_content::config::SiteConfig;

use super::{require_admin, ApiError};

// ── robots.txt preview ──────────────────────────────────────────────

#[derive(Serialize)]
pub struct RobotsPreviewResponse {
    pub policy: String,
    pub robots_txt: String,
}

pub async fn robots_preview(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<RobotsPreviewResponse>, ApiError> {
    require_admin(&auth_user)?;

    let policy_str = sakka_db::settings::crawler_policy(&state.pool).await;
    let policy = CrawlerPolicy::from_str_lossy(&policy_str);
    let flags = if policy == CrawlerPolicy::Custom {
        let settings = sakka_db::settings::crawler_custom_flags(&state.pool).await;
        crawlers::CrawlerFlags::from_db_settings(&settings)
    } else {
        crawlers::CrawlerFlags::from_policy(policy)
    };

    let base_url = SiteConfig::load(&state.project_dir)
        .map(|c| c.base_url)
        .unwrap_or_default();
    let base_url = base_url.trim_end_matches('/');

    let robots_txt = crawlers::generate_robots_txt(&flags, base_url);

    Ok(Json(RobotsPreviewResponse {
        policy: policy.as_str().to_string(),
        robots_txt,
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

#[derive(Serialize)]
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
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<CanaryVerifyRequest>,
) -> Result<Json<CanaryVerifyResponse>, ApiError> {
    require_admin(&auth_user)?;

    let extracted = crawlers::extract_canary(&payload.text);

    let (found, fingerprint) = match extracted {
        Some(bytes) => {
            let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            (true, Some(hex))
        }
        None => (false, None),
    };

    let verified = match (&payload.page_path, found) {
        (Some(path), true) => {
            let secret = sakka_db::settings::canary_secret(&state.pool).await;
            Some(crawlers::verify_canary(&payload.text, &secret, path))
        }
        _ => None,
    };

    Ok(Json(CanaryVerifyResponse {
        found,
        verified,
        fingerprint,
    }))
}
