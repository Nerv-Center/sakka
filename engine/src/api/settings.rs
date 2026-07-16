use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::State;
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use sakka_content::config::{SiteConfig, SiteConfigPublic};
use crate::serve::AppState;

use super::ApiError;

/// Key prefixes that contain secrets and must never appear in the
/// unauthenticated `GET /settings` response.
const SECRET_KEY_PREFIXES: &[&str] = &[
    "security.abuseipdb_key",
    "security.crowdsec_key",
    "security.getipintel_email",
    "security.mac_config",
    "crawler.canary_secret",
];

/// Operational keys that are admin-only — registration policy, default
/// role assignment, and invite TTL. Returning them anonymously fingerprints
/// the deployment's auth posture (e.g. `"registration_open": "false"` saves
/// an attacker the wasted attempt). The SPA does not read these from the
/// public `/api/settings` endpoint; admin UI uses the admin-side write path.
const PRIVATE_RUNTIME_KEYS: &[&str] = &[
    "registration_open",
    "default_role",
    "invite_ttl_hours",
];

/// Strip secret keys from the runtime settings map — always — and the
/// admin-only operational keys unless the caller is an authenticated admin
/// (the admin settings UI must read the current registration policy back;
/// the anonymous-fingerprinting concern only applies to unauthed callers).
fn filter_secret_keys(mut map: HashMap<String, String>, include_private: bool) -> HashMap<String, String> {
    map.retain(|key, _| {
        !SECRET_KEY_PREFIXES.iter().any(|prefix| key == *prefix)
            && (include_private || !PRIVATE_RUNTIME_KEYS.iter().any(|k| key == *k))
    });
    map
}

#[derive(Serialize)]
pub struct SettingsResponse {
    pub config: SiteConfigPublic,
    pub themes: Vec<String>,
    /// Absolute `file://` URI for the project root, formatted correctly for
    /// the host OS (drive letter on Windows). Used by the LSP client to
    /// construct valid `documentUri` values for tinymist.
    ///
    /// Omitted from responses to unauthenticated callers — disclosing the
    /// server's filesystem layout to anonymous probes is gratuitous, and
    /// the only legitimate consumer (the editor) is always authenticated.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_root_uri: Option<String>,
    /// Runtime settings stored in the DB (e.g. `registration_open`, `default_role`).
    pub runtime_settings: std::collections::HashMap<String, String>,
}

#[derive(Deserialize, Default)]
pub struct UpdateSettings {
    // Mutable site settings (stored in DB)
    pub title: Option<String>,
    pub description: Option<String>,
    pub default_theme: Option<String>,
    pub posts_per_page: Option<usize>,
    pub locale: Option<String>,
    pub date_format: Option<String>,
    pub default_license: Option<String>,
    pub default_visibility: Option<String>,
    // Infrastructure settings (stored in sakka.toml — require restart)
    pub base_url: Option<String>,
    pub editor_tinymist_lsp: Option<bool>,
    // Runtime settings (stored in DB)
    pub registration_open: Option<bool>,
    pub default_role: Option<String>,
    pub invite_ttl_hours: Option<u64>,
    // Reader experience settings (stored in DB)
    pub admin_bar_style: Option<String>,
    pub show_license_footer: Option<bool>,
    pub show_license_badge: Option<bool>,
    pub homepage_theme: Option<String>,
    pub custom_snippets: Option<String>,
    // Custom navigation links (JSON array, stored in DB)
    pub nav_links: Option<String>,
    // Footer text (stored in DB)
    pub footer_text: Option<String>,
    // Header branding (stored in DB)
    pub logo_url: Option<String>,
    pub logo_position: Option<String>,
    pub logo_size: Option<String>,
    pub show_title: Option<bool>,
    // Crawler defense (stored in DB)
    pub crawler_policy: Option<String>,
    // Custom crawler flags (only stored when policy = "custom")
    pub crawler_seo_index: Option<bool>,
    pub crawler_ai_robots: Option<bool>,
    pub crawler_ai_403: Option<bool>,
    pub crawler_ai_xrobots: Option<bool>,
    pub crawler_honeypot: Option<bool>,
    pub crawler_tarpit: Option<bool>,
    // IP reputation
    pub ip_reputation_enabled: Option<bool>,
    pub ip_reputation_threshold: Option<u8>,
    pub abuseipdb_key: Option<String>,
    pub crowdsec_url: Option<String>,
    pub crowdsec_key: Option<String>,
    pub block_tor: Option<bool>,
    pub block_vpn: Option<bool>,
    pub getipintel_email: Option<String>,
    // GeoIP
    pub geoip_path: Option<String>,
    pub geoip_blocked_countries: Option<String>,
    pub geoip_allowed_countries: Option<String>,
    // Security — MAC config (JSON, stored in DB)
    pub mac_config: Option<String>,
    // Media conversion — image
    pub media_convert_webp: Option<bool>,
    pub media_convert_avif: Option<bool>,
    pub media_convert_jxl: Option<bool>,
    pub media_convert_quality: Option<u8>,
    pub media_convert_video_thumbnails: Option<bool>,
    // Media conversion — video transcoding
    pub media_convert_video_normalize: Option<bool>,
    pub media_convert_video_optimize: Option<bool>,
    pub media_convert_video_crf: Option<u8>,
    pub media_convert_video_av1: Option<bool>,
    pub media_convert_video_max_height: Option<u32>,
}

pub async fn get_settings(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> Result<Json<SettingsResponse>, ApiError> {
    // Infra config (base_url, editor, git, media, oidc) from TOML
    let config = SiteConfig::load(&state.project_dir)?;
    // Mutable site settings from DB (override TOML values)
    let overrides = sakka_db::settings::get_site_overrides(&state.pool).await?;

    let public_config = SiteConfigPublic {
        title:          overrides.title.unwrap_or_else(|| config.title.clone()),
        base_url:       config.base_url.clone(),
        description:    overrides.description.or_else(|| config.description.clone()),
        default_theme:  overrides.default_theme.or_else(|| config.default_theme.clone()),
        posts_per_page: overrides.posts_per_page.or(config.posts_per_page),
        locale:         overrides.locale.or_else(|| config.locale.clone()),
        date_format:    overrides.date_format.or_else(|| config.date_format.clone()),
        default_license: overrides.default_license,
        default_visibility: overrides.default_visibility,
        editor:         config.editor.clone(),
        allow_custom_js: config.security.allow_custom_js,
        show_license_footer: overrides.show_license_footer.unwrap_or(true),
        show_license_badge:  overrides.show_license_badge.unwrap_or(true),
    };

    let themes = list_themes(&state.project_dir);
    let runtime_settings = sakka_db::settings::get_all(&state.pool).await
        .unwrap_or_default();

    // Only authenticated callers receive the project root URI. The endpoint
    // is on the public router (login page reads branding/locale here), but
    // disclosing the host filesystem layout to anonymous probes adds no
    // value for unauthenticated callers and helps server-fingerprinting.
    let auth_user = crate::api::posts::try_extract_auth(&state, &headers).await;
    let project_root_uri = auth_user.as_ref().map(|_| path_to_file_uri(&state.project_dir));
    // Admins additionally read the operational keys (registration policy etc.)
    // so the settings UI can display current values; they stay hidden from
    // everyone else. In dev mode every request already acts as the __dev__
    // admin on the write paths, so the read path matches — hiding the keys
    // there would only desync the settings UI.
    let is_admin = auth_user.as_ref().is_some_and(|u| u.role == "admin") || state.dev_mode;

    Ok(Json(SettingsResponse {
        config: public_config,
        themes,
        project_root_uri,
        runtime_settings: filter_secret_keys(runtime_settings, is_admin),
    }))
}

pub async fn update_settings(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<UpdateSettings>,
) -> Result<Json<SettingsResponse>, ApiError> {
    use sakka_db::settings as s;

    // --- Mutable site settings → DB ---
    if let Some(title) = payload.title {
        s::set(&state.pool, s::SITE_TITLE, &title).await?;
    }
    if let Some(desc) = payload.description {
        s::set(&state.pool, s::SITE_DESCRIPTION, &desc).await?;
    }
    if let Some(theme) = payload.default_theme {
        s::set(&state.pool, s::SITE_DEFAULT_THEME, &theme).await?;
    }
    if let Some(per_page) = payload.posts_per_page {
        s::set(&state.pool, s::SITE_POSTS_PER_PAGE, &per_page.to_string()).await?;
    }
    if let Some(locale) = payload.locale {
        let val = if locale.is_empty() { "" } else { &locale };
        s::set(&state.pool, s::SITE_LOCALE, val).await?;
    }
    if let Some(date_format) = payload.date_format {
        let val = if date_format.is_empty() { "" } else { &date_format };
        s::set(&state.pool, s::SITE_DATE_FORMAT, val).await?;
    }
    if let Some(license) = payload.default_license {
        let val = if license.is_empty() { "" } else { &license };
        s::set(&state.pool, s::SITE_DEFAULT_LICENSE, val).await?;
    }
    if let Some(visibility) = payload.default_visibility {
        let val = if visibility.is_empty() { "" } else { &visibility };
        s::set(&state.pool, s::SITE_DEFAULT_VISIBILITY, val).await?;
    }

    // --- Infrastructure settings → TOML (require restart to take full effect) ---
    let needs_toml_save = payload.base_url.is_some()
        || payload.editor_tinymist_lsp.is_some();

    if needs_toml_save {
        let mut config = SiteConfig::load(&state.project_dir)?;
        if let Some(base_url) = payload.base_url {
            config.base_url = base_url;
        }
        if let Some(v) = payload.editor_tinymist_lsp {
            config.editor.tinymist_lsp = v;
        }
        config.save(&state.project_dir)?;
    }

    // --- Runtime settings → DB ---
    if let Some(open) = payload.registration_open {
        s::set(
            &state.pool,
            s::REGISTRATION_OPEN,
            if open { "true" } else { "false" },
        ).await?;
    }
    if let Some(role) = payload.default_role
        && matches!(role.as_str(), "admin" | "editor" | "author") {
            s::set(&state.pool, s::DEFAULT_ROLE, &role).await?;
        }
    if let Some(ttl) = payload.invite_ttl_hours {
        s::set(&state.pool, s::INVITE_TTL_HOURS, &ttl.to_string()).await?;
    }
    if let Some(style) = payload.admin_bar_style
        && matches!(style.as_str(), "floating" | "strip") {
            s::set(&state.pool, s::ADMIN_BAR_STYLE, &style).await?;
        }
    if let Some(v) = payload.show_license_footer {
        s::set(&state.pool, s::SHOW_LICENSE_FOOTER, if v { "true" } else { "false" }).await?;
    }
    if let Some(v) = payload.show_license_badge {
        s::set(&state.pool, s::SHOW_LICENSE_BADGE, if v { "true" } else { "false" }).await?;
    }
    if let Some(ref theme) = payload.homepage_theme {
        s::set(&state.pool, s::HOMEPAGE_THEME, theme).await?;
    }
    // --- Custom nav links ---
    if let Some(ref links_json) = payload.nav_links {
        let _: Vec<serde_json::Value> = serde_json::from_str(links_json)
            .map_err(|e| ApiError::bad_request(format!("invalid nav links JSON: {e}")))?;
        s::set(&state.pool, s::NAV_LINKS, links_json).await?;
    }
    // --- Footer text ---
    if let Some(ref text) = payload.footer_text {
        s::set(&state.pool, s::SITE_FOOTER_TEXT, text).await?;
    }
    // --- Header branding ---
    if let Some(ref url) = payload.logo_url {
        s::set(&state.pool, s::HEADER_LOGO_URL, url).await?;
    }
    if let Some(ref pos) = payload.logo_position
        && matches!(pos.as_str(), "left" | "right" | "") {
            s::set(&state.pool, s::HEADER_LOGO_POSITION, pos).await?;
        }
    if let Some(ref size) = payload.logo_size
        && matches!(size.as_str(), "small" | "medium" | "large" | "") {
            s::set(&state.pool, s::HEADER_LOGO_SIZE, size).await?;
        }
    if let Some(v) = payload.show_title {
        s::set(&state.pool, s::HEADER_SHOW_TITLE, if v { "true" } else { "false" }).await?;
    }
    if let Some(ref snippets_json) = payload.custom_snippets {
        // Validate JSON structure
        let parsed: Vec<serde_json::Value> = serde_json::from_str(snippets_json)
            .map_err(|e| ApiError::bad_request(format!("invalid snippets JSON: {e}")))?;
        // If custom JS is not allowed, filter out JS snippets before saving
        let config = SiteConfig::load(&state.project_dir)?;
        let filtered: Vec<&serde_json::Value> = if config.security.allow_custom_js {
            parsed.iter().collect()
        } else {
            parsed.iter().filter(|s| s["type"].as_str() != Some("js")).collect()
        };
        let json = serde_json::to_string(&filtered)
            .map_err(|e| ApiError::bad_request(format!("failed to serialize snippets: {e}")))?;
        s::set(&state.pool, s::SITE_CUSTOM_SNIPPETS, &json).await?;
    }
    if let Some(ref policy) = payload.crawler_policy
        && matches!(policy.as_str(), "open" | "standard" | "restrictive" | "lockdown" | "custom") {
            s::set(&state.pool, s::CRAWLER_POLICY, policy).await?;
        }
    // Store custom crawler flags when policy is "custom"
    let is_custom = payload.crawler_policy.as_deref() == Some("custom");
    if is_custom {
        let bool_str = |v: bool| if v { "true" } else { "false" };
        if let Some(v) = payload.crawler_seo_index {
            s::set(&state.pool, s::CRAWLER_SEO_INDEX, bool_str(v)).await?;
        }
        if let Some(v) = payload.crawler_ai_robots {
            s::set(&state.pool, s::CRAWLER_AI_ROBOTS, bool_str(v)).await?;
        }
        if let Some(v) = payload.crawler_ai_403 {
            s::set(&state.pool, s::CRAWLER_AI_403, bool_str(v)).await?;
        }
        if let Some(v) = payload.crawler_ai_xrobots {
            s::set(&state.pool, s::CRAWLER_AI_XROBOTS, bool_str(v)).await?;
        }
        if let Some(v) = payload.crawler_honeypot {
            s::set(&state.pool, s::CRAWLER_HONEYPOT, bool_str(v)).await?;
        }
        if let Some(v) = payload.crawler_tarpit {
            s::set(&state.pool, s::CRAWLER_TARPIT, bool_str(v)).await?;
        }
    }
    // IP reputation settings
    if let Some(v) = payload.ip_reputation_enabled {
        s::set(&state.pool, s::IP_REPUTATION_ENABLED, if v { "true" } else { "false" }).await?;
    }
    if let Some(v) = payload.ip_reputation_threshold {
        s::set(&state.pool, s::IP_REPUTATION_THRESHOLD, &v.to_string()).await?;
    }
    if let Some(ref v) = payload.abuseipdb_key {
        s::set(&state.pool, s::IP_REPUTATION_ABUSEIPDB_KEY, v).await?;
    }
    if let Some(ref v) = payload.crowdsec_url {
        s::set(&state.pool, s::IP_REPUTATION_CROWDSEC_URL, v).await?;
    }
    if let Some(ref v) = payload.crowdsec_key {
        s::set(&state.pool, s::IP_REPUTATION_CROWDSEC_KEY, v).await?;
    }
    if let Some(v) = payload.block_tor {
        s::set(&state.pool, s::IP_REPUTATION_BLOCK_TOR, if v { "true" } else { "false" }).await?;
    }
    if let Some(v) = payload.block_vpn {
        s::set(&state.pool, s::IP_REPUTATION_BLOCK_VPN, if v { "true" } else { "false" }).await?;
    }
    if let Some(ref v) = payload.getipintel_email {
        s::set(&state.pool, s::IP_REPUTATION_GETIPINTEL_EMAIL, v).await?;
    }
    if let Some(ref v) = payload.geoip_path {
        s::set(&state.pool, "geoip.mmdb_path", v).await?;
    }
    if let Some(ref v) = payload.geoip_blocked_countries {
        s::set(&state.pool, "geoip.blocked_countries", v).await?;
    }
    if let Some(ref v) = payload.geoip_allowed_countries {
        s::set(&state.pool, "geoip.allowed_countries", v).await?;
    }

    // --- MAC config ---
    if let Some(ref raw) = payload.mac_config {
        let _: sakka_auth::mac::MacConfig = serde_json::from_str(raw)
            .map_err(|e| ApiError::bad_request(format!("invalid mac_config JSON: {e}")))?;
        s::set(&state.pool, s::MAC_CONFIG, raw).await?;
    }

    // --- Media conversion ---
    if let Some(v) = payload.media_convert_webp {
        s::set(&state.pool, s::MEDIA_CONVERT_WEBP, if v { "true" } else { "false" }).await?;
    }
    if let Some(v) = payload.media_convert_avif {
        s::set(&state.pool, s::MEDIA_CONVERT_AVIF, if v { "true" } else { "false" }).await?;
    }
    if let Some(v) = payload.media_convert_jxl {
        s::set(&state.pool, s::MEDIA_CONVERT_JXL, if v { "true" } else { "false" }).await?;
    }
    if let Some(v) = payload.media_convert_quality {
        s::set(&state.pool, s::MEDIA_CONVERT_QUALITY, &v.to_string()).await?;
    }
    if let Some(v) = payload.media_convert_video_thumbnails {
        s::set(&state.pool, s::MEDIA_CONVERT_VIDEO_THUMBNAILS, if v { "true" } else { "false" }).await?;
    }
    if let Some(v) = payload.media_convert_video_normalize {
        s::set(&state.pool, s::MEDIA_CONVERT_VIDEO_NORMALIZE, if v { "true" } else { "false" }).await?;
    }
    if let Some(v) = payload.media_convert_video_optimize {
        s::set(&state.pool, s::MEDIA_CONVERT_VIDEO_OPTIMIZE, if v { "true" } else { "false" }).await?;
    }
    if let Some(v) = payload.media_convert_video_crf {
        s::set(&state.pool, s::MEDIA_CONVERT_VIDEO_CRF, &v.to_string()).await?;
    }
    if let Some(v) = payload.media_convert_video_av1 {
        s::set(&state.pool, s::MEDIA_CONVERT_VIDEO_AV1, if v { "true" } else { "false" }).await?;
    }
    if let Some(v) = payload.media_convert_video_max_height {
        s::set(&state.pool, s::MEDIA_CONVERT_VIDEO_MAX_HEIGHT, &v.to_string()).await?;
    }

    let _ = sakka_db::audit::log(
        &state.pool, Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::SETTINGS_UPDATE,
        None, None, None, None,
    ).await;

    // Re-read to return current state
    let config = SiteConfig::load(&state.project_dir)?;
    let overrides = s::get_site_overrides(&state.pool).await?;
    let public_config = SiteConfigPublic {
        title:          overrides.title.unwrap_or_else(|| config.title.clone()),
        base_url:       config.base_url.clone(),
        description:    overrides.description.or_else(|| config.description.clone()),
        default_theme:  overrides.default_theme.or_else(|| config.default_theme.clone()),
        posts_per_page: overrides.posts_per_page.or(config.posts_per_page),
        locale:         overrides.locale.or_else(|| config.locale.clone()),
        date_format:    overrides.date_format.or_else(|| config.date_format.clone()),
        default_license: overrides.default_license,
        default_visibility: overrides.default_visibility,
        editor:         config.editor.clone(),
        allow_custom_js: config.security.allow_custom_js,
        show_license_footer: overrides.show_license_footer.unwrap_or(true),
        show_license_badge:  overrides.show_license_badge.unwrap_or(true),
    };

    let themes = list_themes(&state.project_dir);
    let runtime_settings = s::get_all(&state.pool).await.unwrap_or_default();

    Ok(Json(SettingsResponse {
        config: public_config,
        themes,
        // update_settings is admin-gated; safe to include the URI here.
        project_root_uri: Some(path_to_file_uri(&state.project_dir)),
        runtime_settings,
    }))
}

/// Convert a filesystem path to a `file://` URI, handling Windows drive letters
/// and stripping the `\\?\` verbatim prefix. Single source of truth for the
/// path→file-URI convention; also used by the LSP proxy to build the `rootUri`.
pub(crate) fn path_to_file_uri(path: &std::path::Path) -> String {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let s = canonical.to_string_lossy();
    #[cfg(windows)]
    {
        // canonicalize() on Windows prepends `\\?\` (extended-length path prefix).
        // Strip it before building the URI — it is not valid in a file:// URL.
        let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
        format!("file:///{}", s.replace('\\', "/"))
    }
    #[cfg(not(windows))]
    return format!("file://{}", s);
}

fn list_themes(project_dir: &std::path::Path) -> Vec<String> {
    let themes_dir = project_dir.join("themes");
    let mut themes = Vec::new();

    if let Ok(entries) = std::fs::read_dir(&themes_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir()
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
                    && !name.starts_with('.') {
                        themes.push(name.to_string());
                    }
        }
    }

    themes.sort();
    themes
}

// ── Settings export / import ────────────────────────────────────────

const EXPORT_VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
pub struct SettingsExport {
    /// Schema version so future changes can migrate gracefully.
    pub version: u32,
    /// ISO-8601 timestamp of when the export was created.
    pub exported_at: String,
    /// All exportable settings as key-value pairs.
    pub settings: HashMap<String, String>,
}

pub async fn export_settings(
    State(state): State<Arc<AppState>>,
) -> Result<Json<SettingsExport>, ApiError> {
    let all = sakka_db::settings::get_all(&state.pool).await?;
    let now = chrono::Utc::now().to_rfc3339();

    Ok(Json(SettingsExport {
        version: EXPORT_VERSION,
        exported_at: now,
        settings: all,
    }))
}

#[derive(Deserialize)]
pub struct SettingsImport {
    pub version: u32,
    pub settings: HashMap<String, String>,
}

#[derive(Serialize)]
pub struct ImportResult {
    pub imported: usize,
}

pub async fn import_settings(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<SettingsImport>,
) -> Result<Json<ImportResult>, ApiError> {
    if payload.version != EXPORT_VERSION {
        return Err(ApiError::bad_request(format!(
            "unsupported export version {} (expected {})",
            payload.version, EXPORT_VERSION
        )));
    }

    if payload.settings.is_empty() {
        return Err(ApiError::bad_request("no settings to import"));
    }

    let entries: Vec<(&str, &str)> = payload
        .settings
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let imported = sakka_db::settings::set_batch(&state.pool, &entries).await?;

    let detail = format!("imported {} settings", imported);
    let _ = sakka_db::audit::log(
        &state.pool, Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::SETTINGS_UPDATE,
        None, None, Some(&detail), None,
    ).await;

    Ok(Json(ImportResult { imported }))
}

// ── /api/settings: project_root_uri leak regression ─────────────────
//
// Background: `GET /api/settings` is on the public sub-router (the login
// page reads branding/locale before sign-in). The `project_root_uri`
// field — an absolute `file://` URI for the project directory — used to
// be returned to every caller, leaking the host filesystem layout to
// anonymous probes. Fix: include it only when the request carries valid
// credentials.

#[cfg(test)]
mod project_root_uri_tests {
    use super::*;
    use axum::http::HeaderMap;

    #[tokio::test]
    async fn get_settings_omits_project_root_uri_for_anon_caller() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;
        // Need a sakka.toml so SiteConfig::load succeeds.
        std::fs::write(
            state.project_dir.join("sakka.toml"),
            br#"
title = "Test"
base_url = "http://localhost"
"#,
        ).unwrap();

        let resp = get_settings(
            axum::extract::State(state),
            HeaderMap::new(), // no auth
        ).await.unwrap();

        assert!(
            resp.0.project_root_uri.is_none(),
            "anonymous callers must not receive project_root_uri: got {:?}",
            resp.0.project_root_uri,
        );
    }

    #[tokio::test]
    async fn get_settings_includes_project_root_uri_for_authed_caller() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;
        std::fs::write(
            state.project_dir.join("sakka.toml"),
            br#"
title = "Test"
base_url = "http://localhost"
"#,
        ).unwrap();

        // Create a session so try_extract_auth resolves to a user.
        let user_id = sakka_db::users::create(
            &state.pool, "settings-viewer",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        ).await.unwrap();
        let token = "test-session-token-for-settings-test";
        sakka_db::sessions::create(&state.pool, token, user_id, 3600).await.unwrap();

        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {token}").parse().unwrap(),
        );

        let resp = get_settings(
            axum::extract::State(state),
            headers,
        ).await.unwrap();

        assert!(
            resp.0.project_root_uri.is_some(),
            "authenticated callers must receive project_root_uri",
        );
        assert!(
            resp.0.project_root_uri.as_deref().unwrap().starts_with("file://"),
            "URI must be a file:// URL: got {:?}",
            resp.0.project_root_uri,
        );
    }
}

// ── /api/settings: private runtime keys are admin-readable only ─────────
//
// Registration policy (`registration_open`, `default_role`,
// `invite_ttl_hours`) is hidden from anonymous and non-admin callers
// (fingerprints the deployment's auth posture) but MUST be returned to an
// authenticated admin — the settings UI reads current values back. True
// secrets (API keys) are stripped for everyone, admins included.

#[cfg(test)]
mod private_runtime_keys_tests {
    use super::*;
    use axum::http::HeaderMap;

    async fn seeded_state(tmp: &std::path::Path) -> Arc<AppState> {
        let state = crate::api::posts::tests::make_state(tmp).await;
        std::fs::write(
            state.project_dir.join("sakka.toml"),
            br#"
title = "Test"
base_url = "http://localhost"
"#,
        ).unwrap();
        sakka_db::settings::set(&state.pool, "registration_open", "false").await.unwrap();
        sakka_db::settings::set(&state.pool, "security.abuseipdb_key", "s3cret").await.unwrap();
        state
    }

    async fn bearer_for(state: &Arc<AppState>, name: &str, role: sakka_db::users::Role) -> HeaderMap {
        let user_id = sakka_db::users::create(
            &state.pool, name,
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            role,
        ).await.unwrap();
        let token = format!("test-session-{name}");
        sakka_db::sessions::create(&state.pool, &token, user_id, 3600).await.unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {token}").parse().unwrap(),
        );
        headers
    }

    #[tokio::test]
    async fn anon_and_non_admin_do_not_see_private_keys() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = seeded_state(tmp.path()).await;

        let anon = get_settings(axum::extract::State(state.clone()), HeaderMap::new())
            .await.unwrap();
        assert!(!anon.0.runtime_settings.contains_key("registration_open"),
            "anon must not see registration policy");

        let headers = bearer_for(&state, "plain-user", sakka_db::users::Role::User).await;
        let user = get_settings(axum::extract::State(state), headers).await.unwrap();
        assert!(!user.0.runtime_settings.contains_key("registration_open"),
            "non-admin must not see registration policy");
    }

    #[tokio::test]
    async fn admin_sees_private_keys_but_never_secrets() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = seeded_state(tmp.path()).await;

        let headers = bearer_for(&state, "the-admin", sakka_db::users::Role::Admin).await;
        let resp = get_settings(axum::extract::State(state), headers).await.unwrap();

        assert_eq!(
            resp.0.runtime_settings.get("registration_open").map(String::as_str),
            Some("false"),
            "admin must read the registration policy back",
        );
        assert!(!resp.0.runtime_settings.contains_key("security.abuseipdb_key"),
            "secrets stay write-only even for admins");
    }

    /// In dev mode every request already acts as the __dev__ admin on the
    /// write paths, so the anonymous read path returns the operational keys
    /// too (the settings UI must echo what it can write) — secrets stay
    /// stripped regardless.
    #[tokio::test]
    async fn dev_mode_anon_reads_private_keys_but_never_secrets() {
        let tmp = tempfile::TempDir::new().unwrap();
        let pool = sakka_db::init_in_memory().await.unwrap();
        let mut app = crate::serve::test_app_state(tmp.path(), pool).await;
        app.dev_mode = true;
        let state = Arc::new(app);
        std::fs::write(
            state.project_dir.join("sakka.toml"),
            br#"
title = "Test"
base_url = "http://localhost"
"#,
        ).unwrap();
        sakka_db::settings::set(&state.pool, "registration_open", "true").await.unwrap();
        sakka_db::settings::set(&state.pool, "security.abuseipdb_key", "s3cret").await.unwrap();

        let resp = get_settings(axum::extract::State(state), HeaderMap::new())
            .await.unwrap();
        assert_eq!(
            resp.0.runtime_settings.get("registration_open").map(String::as_str),
            Some("true"),
            "dev mode: anonymous (== __dev__ admin) reads the policy back",
        );
        assert!(!resp.0.runtime_settings.contains_key("security.abuseipdb_key"),
            "secrets stay stripped even in dev mode");
    }
}

// ── Shared test fixtures ──────────────────────────────────────────────
//
// `admin_auth`/`admin_state` back both this file's own tests and
// `settings_scoped.rs`'s read-engine tests (`crate::api::settings::
// tests_support::admin_state`) — kept `pub(crate)` here since this module
// already owns the `AppState` + minimal `sakka.toml` fixture pattern every
// settings test needs; a second copy in `settings_scoped.rs` would be the
// exact hand-maintained duplication the manifest itself exists to avoid.

#[cfg(test)]
pub(crate) mod tests_support {
    use std::sync::Arc;

    use crate::api::auth::AuthUser;
    use crate::serve::AppState;

    pub(crate) fn admin_auth() -> AuthUser {
        AuthUser { id: 1, username: "admin".to_string(), role: "admin".to_string() }
    }

    pub(crate) async fn admin_state(tmp: &std::path::Path) -> Arc<AppState> {
        let state = crate::api::posts::tests::make_state(tmp).await;
        std::fs::write(
            state.project_dir.join("sakka.toml"),
            br#"
title = "Test"
base_url = "http://localhost"
"#,
        ).unwrap();
        state
    }
}

// ── update_settings: video transcoding fields round-trip ─────────────
//
// Verify that PUTting the five media.convert.video.* fields persists them
// and that GET /settings reflects them back via runtime_settings.

#[cfg(test)]
mod video_transcoding_settings_tests {
    use super::*;
    use super::tests_support::{admin_auth, admin_state};
    use axum::http::HeaderMap;

    #[tokio::test]
    async fn video_fields_persist_and_round_trip() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        // PUT the five video transcoding fields
        let _ = update_settings(
            axum::extract::State(state.clone()),
            Extension(admin_auth()),
            Json(UpdateSettings {
                media_convert_video_normalize: Some(false),
                media_convert_video_optimize: Some(false),
                media_convert_video_crf: Some(28),
                media_convert_video_av1: Some(true),
                media_convert_video_max_height: Some(720),
                ..Default::default()
            }),
        ).await.unwrap();

        // GET reflects them via runtime_settings
        let resp = get_settings(
            axum::extract::State(state.clone()),
            {
                // Build an admin bearer to get the full runtime_settings map
                let user_id = sakka_db::users::create(
                    &state.pool, "rt-admin",
                    "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
                    sakka_db::users::Role::Admin,
                ).await.unwrap();
                let token = "rt-admin-token";
                sakka_db::sessions::create(&state.pool, token, user_id, 3600).await.unwrap();
                let mut headers = HeaderMap::new();
                headers.insert(
                    axum::http::header::AUTHORIZATION,
                    format!("Bearer {token}").parse().unwrap(),
                );
                headers
            },
        ).await.unwrap();

        let rs = &resp.0.runtime_settings;
        assert_eq!(rs.get("media.convert.video.normalize").map(String::as_str), Some("false"),
            "normalize=false must persist");
        assert_eq!(rs.get("media.convert.video.optimize").map(String::as_str), Some("false"),
            "optimize=false must persist");
        assert_eq!(rs.get("media.convert.video.crf").map(String::as_str), Some("28"),
            "crf=28 must persist");
        assert_eq!(rs.get("media.convert.video.av1").map(String::as_str), Some("true"),
            "av1=true must persist");
        assert_eq!(rs.get("media.convert.video.max_height").map(String::as_str), Some("720"),
            "max_height=720 must persist");
    }

    #[tokio::test]
    async fn video_fields_absent_from_payload_are_not_overwritten() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        // First PUT: set crf=18
        let _ = update_settings(
            axum::extract::State(state.clone()),
            Extension(admin_auth()),
            Json(UpdateSettings {
                media_convert_video_crf: Some(18),
                ..Default::default()
            }),
        ).await.unwrap();

        // Second PUT: change only av1 — crf must stay 18
        let _ = update_settings(
            axum::extract::State(state.clone()),
            Extension(admin_auth()),
            Json(UpdateSettings {
                media_convert_video_av1: Some(true),
                ..Default::default()
            }),
        ).await.unwrap();

        let crf = sakka_db::settings::get(&state.pool, "media.convert.video.crf")
            .await.unwrap();
        assert_eq!(crf.as_deref(), Some("18"), "crf must not be overwritten by an unrelated PUT");
    }
}
