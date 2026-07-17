use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use axum::extract::State;
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use sakka_content::config::{SiteConfig, SiteConfigPublic};
use crate::serve::AppState;

use super::settings_manifest::{find, SettingFlag, SettingScope, Store, MANIFEST};
use super::settings_scoped::{apply_toml_field, toml_field};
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
//
// v1 (legacy) exported a flat, unfiltered `settings: HashMap<String,String>`
// dump of the KV store — every `Secret`-flagged key's raw value (the
// AbuseIPDB/CrowdSec API keys, the MAC config, the crawler canary secret)
// went out in plain text on every export, undoing the settings UI's
// write-only promise for those fields (see the `secrets_never_appear_in_export`
// parity gate in `settings_scoped.rs`, red-first proof of this bug). Import
// had the mirror-image hole: `set_batch` writes whatever keys it's handed,
// so an import could smuggle a `Secret`/`Internal` key past the dedicated
// write-only secrets endpoints entirely.
//
// v2 closes both holes with three maps instead of one. `settings` and
// `infra` are a closed, manifest-strict loop, scoped to exactly the
// manifest's Instance-scope keys rather than a raw
// `sakka_db::settings::get_all` dump: `settings` is every non-`Secret`/
// `Internal` `Store::Kv` instance key, `infra` is the two `Store::Toml`
// ones (`base_url`, `editor.tinymist_lsp` — v1 never captured either, so
// restoring a v1 export could never bring them back). A v2 import validates
// every `settings`/`infra` key against the manifest before writing
// anything: an unknown key, a secret/internal key, or a `settings` key
// that's actually `Store::Toml`-backed (belongs in `infra` instead) → 400
// naming the offenders, nothing partially written on rejection.
//
// The KV `settings` table is also a shared bucket several unrelated
// features write into (layout.*, component.*, contacts.*, home.sections,
// the invite policy cascade, and plain historical cruft like
// `site.font_url` — none of them ever part of the legacy `UpdateSettings`
// struct this sub-project replaces, each with its own dedicated config
// endpoint already). None of that has a manifest entry, so it can't join
// the `settings`/`infra` strict loop — a raw dump folded into `settings`
// would make a v2 import validating "every key must be a known Instance
// key" reject re-importing the server's own export, on every instance, not
// just an aged one, since several of those keys are seeded by migrations
// from day one. But dropping it from the export entirely (an earlier cut of
// v2 did exactly that) shrinks a "back up my site configuration" export to
// less than v1 ever gave callers, for data that was never a secret. `extra`
// is where it goes instead: every KV key that isn't a declared Instance
// manifest key (and, defense in depth, doesn't match the legacy
// `SECRET_KEY_PREFIXES` list below either), carried through export
// untouched and imported with v1's own tolerance — anything
// `Secret`/`Internal`-flagged or `SECRET_KEY_PREFIXES`-matched is stripped
// and counted rather than written, everything else round-trips as opaque
// KV data. `extra` can't reopen the secret leak (nothing in it is ever a
// declared manifest key, since those are excluded before the map is even
// built) and can't reopen the "unknown key" rejection problem (it's never
// validated against the manifest at all — v1-style tolerance, not v2-style
// strictness). v1 imports are still accepted for continuity, with
// `Secret`/`Internal` keys stripped rather than smuggled through.

const EXPORT_VERSION: u32 = 2;

/// True when `key` names a manifest-declared Instance-scope setting flagged
/// `Secret` or `Internal` — never allowed to be written by an import. A key
/// the manifest doesn't declare at all (the many `sakka_db::settings`
/// constants — component config, layout, contacts — not yet migrated onto
/// the manifest) is untouched by this check; only a key the manifest
/// positively flags is excluded. Used by `import_v1`'s stripping pass and
/// `import_v2`'s `extra`-map stripping pass; `export_settings`'s
/// `settings`/`infra` maps and `import_v2`'s validation of them instead walk
/// `MANIFEST` directly, since both only ever deal in manifest-declared keys
/// to begin with.
fn is_secret_or_internal(key: &str) -> bool {
    find(SettingScope::Instance, key)
        .is_some_and(|def| def.has(SettingFlag::Secret) || def.has(SettingFlag::Internal))
}

/// True when `key` matches the legacy `SECRET_KEY_PREFIXES` list — the
/// defense-in-depth check `export_settings` applies on top of manifest
/// membership, and both tolerant (non-manifest-validated) import paths OR
/// in on top of `is_secret_or_internal`: `import_v1`'s stripping pass over
/// the whole `settings` map, and `import_v2`'s stripping pass over `extra`.
/// Every prefix in that list currently also has a manifest `Secret`/
/// `Internal` entry (so this is redundant with `is_secret_or_internal`
/// today), but the two checks guard against different failure modes: this
/// one still catches a key if it were ever removed from the manifest, or
/// renamed there, without the prefix list being updated to match.
fn is_legacy_secret_prefixed(key: &str) -> bool {
    SECRET_KEY_PREFIXES.iter().any(|prefix| key == *prefix)
}

#[derive(Serialize, Deserialize)]
pub struct SettingsExport {
    /// Schema version so future changes can migrate gracefully.
    pub version: u32,
    /// ISO-8601 timestamp of when the export was created.
    pub exported_at: String,
    /// Every non-`Secret`/`Internal` `Store::Kv` Instance-scope manifest key
    /// that currently holds a value — never a raw secret value, and never a
    /// key the manifest doesn't declare (see the module-level comment above
    /// for why `settings` doesn't just dump the whole KV table — that's
    /// `extra`'s job).
    pub settings: HashMap<String, String>,
    /// The `Store::Toml` instance keys (`base_url`, `editor.tinymist_lsp`),
    /// as canonical strings. Absent from a v1 export.
    pub infra: HashMap<String, String>,
    /// Every `sakka_db::settings::get_all` key that isn't a declared
    /// Instance manifest key (and doesn't match `SECRET_KEY_PREFIXES`) —
    /// layout/component/contacts config, `home.sections`, migration-seeded
    /// cruft, and anything else the manifest hasn't caught up to yet. Opaque
    /// to this endpoint: carried through export untouched, and imported
    /// with v1-style tolerance rather than validated against the manifest
    /// (see the module-level comment above). Absent from a v1 export; a v2
    /// export produced before this field existed also omits it, which
    /// deserializes here as empty — never a raw secret value, by the same
    /// exclusion `settings` relies on.
    pub extra: HashMap<String, String>,
}

pub async fn export_settings(
    State(state): State<Arc<AppState>>,
) -> Result<Json<SettingsExport>, ApiError> {
    let kv = sakka_db::settings::get_all(&state.pool).await?;
    let config = SiteConfig::load(&state.project_dir)?;

    let instance_keys: HashSet<&str> = MANIFEST.iter()
        .filter(|d| d.scope == SettingScope::Instance)
        .map(|d| d.key)
        .collect();

    let mut settings = HashMap::new();
    let mut infra = HashMap::new();
    for def in MANIFEST.iter().filter(|d| d.scope == SettingScope::Instance) {
        if def.has(SettingFlag::Secret) || def.has(SettingFlag::Internal) {
            continue;
        }
        match def.store {
            Store::Kv => {
                if let Some(value) = kv.get(def.key) {
                    settings.insert(def.key.to_string(), value.clone());
                }
            }
            // Reuses `settings_scoped`'s `toml_field` so there's exactly one
            // place that knows which keys are TOML-backed and how to read
            // them off a loaded `SiteConfig`.
            Store::Toml => {
                if let Some(value) = toml_field(def.key, &config) {
                    infra.insert(def.key.to_string(), value);
                }
            }
            // `settings_manifest::stores_match_scopes` guarantees an
            // Instance-scope entry is never SpaceColumn/UserPref-backed.
            Store::SpaceColumn | Store::UserPref => {}
        }
    }

    // `extra`: everything in the KV table the manifest doesn't declare as an
    // Instance key at all — a declared key is already handled above (and,
    // if `Secret`/`Internal`, deliberately excluded from every map, not just
    // `settings`). The `SECRET_KEY_PREFIXES` check is belt-and-suspenders:
    // every prefix in that list already has a manifest entry today, so
    // `instance_keys` alone would exclude it, but this keeps the export safe
    // even if a future secret constant is added there before its manifest
    // entry lands.
    let mut extra = HashMap::new();
    for (key, value) in &kv {
        if instance_keys.contains(key.as_str()) || is_legacy_secret_prefixed(key) {
            continue;
        }
        extra.insert(key.clone(), value.clone());
    }

    let now = chrono::Utc::now().to_rfc3339();

    Ok(Json(SettingsExport {
        version: EXPORT_VERSION,
        exported_at: now,
        settings,
        infra,
        extra,
    }))
}

#[derive(Deserialize)]
pub struct SettingsImport {
    pub version: u32,
    pub settings: HashMap<String, String>,
    /// Only ever present on a v2 payload; a v1 payload has no `infra` field
    /// at all, which deserializes to an empty map here.
    #[serde(default)]
    pub infra: HashMap<String, String>,
    /// Only ever present on a v2 payload produced after `extra` was added;
    /// a v1 payload, or an older v2 export, has no `extra` field at all,
    /// which deserializes to an empty map here — an older export must still
    /// import cleanly.
    #[serde(default)]
    pub extra: HashMap<String, String>,
}

#[derive(Debug, Serialize)]
pub struct ImportResult {
    pub imported: usize,
    /// How many `Secret`/`Internal`-flagged (or `SECRET_KEY_PREFIXES`
    /// -matched) keys were stripped rather than written. v1: keys from
    /// `settings`. v2: keys from `extra` — `settings`/`infra` themselves
    /// never contribute here, since v2 rejects the whole request instead of
    /// silently dropping an offending key from either of those two maps.
    pub skipped_secrets: usize,
}

pub async fn import_settings(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<SettingsImport>,
) -> Result<Json<ImportResult>, ApiError> {
    let result = match payload.version {
        EXPORT_VERSION => import_v2(&state, payload.settings, payload.infra, payload.extra).await?,
        1 => import_v1(&state, payload.settings).await?,
        v => return Err(ApiError::bad_request(format!(
            "unsupported export version {v} (expected 1 or {EXPORT_VERSION})"
        ))),
    };

    let detail = format!("imported {} settings", result.imported);
    let _ = sakka_db::audit::log(
        &state.pool, Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::SETTINGS_UPDATE,
        None, None, Some(&detail), None,
    ).await;

    Ok(Json(result))
}

/// v1 (legacy) import: the same free-form KV batch write as before, except
/// any key the manifest flags `Secret`/`Internal`, or that matches the
/// legacy `SECRET_KEY_PREFIXES` list, is stripped before the write instead
/// of smuggled through — closing the gap the write-only secrets endpoints
/// exist to close. Same OR as `import_v2`'s `extra`-map stripping pass, so
/// both tolerant (non-manifest-validated) import paths carry identical
/// defense against a key that's removed from the manifest, or renamed
/// there, without the prefix list being updated to match. A key neither
/// check catches still passes through unfiltered (legacy tolerance: inert
/// data, not a disclosure risk).
async fn import_v1(state: &AppState, settings: HashMap<String, String>) -> Result<ImportResult, ApiError> {
    if settings.is_empty() {
        return Err(ApiError::bad_request("no settings to import"));
    }

    let mut skipped_secrets = 0usize;
    let mut entries: Vec<(&str, &str)> = Vec::with_capacity(settings.len());
    for (key, value) in &settings {
        if is_secret_or_internal(key) || is_legacy_secret_prefixed(key) {
            skipped_secrets += 1;
        } else {
            entries.push((key.as_str(), value.as_str()));
        }
    }

    let imported = sakka_db::settings::set_batch(&state.pool, &entries).await?;
    Ok(ImportResult { imported, skipped_secrets })
}

/// v2 import: validate `settings`/`infra` against the manifest before
/// writing anything. An unknown key, a `Secret`/`Internal` key, or a
/// `settings` key that's actually `Store::Toml`-backed (it belongs in
/// `infra`, not `settings` — writing it here would land an inert orphan KV
/// row `export_settings` never reads back) rejects the whole request with a
/// 400 naming every offender, rather than silently dropping it (v1's
/// tolerance) or partially applying the good keys.
///
/// `extra` sits outside that strict loop entirely — it's never checked
/// against the manifest (doing so would reject it wholesale, since by
/// construction it's exactly the keys the manifest doesn't declare) and
/// never rejects the request. Instead it gets v1's own tolerance: strip
/// anything `Secret`/`Internal`-flagged or `SECRET_KEY_PREFIXES`-matched
/// (so `extra` can't be used to smuggle a secret past the validation above
/// — the one piece of `is_secret_or_internal` that still applies to a v2
/// request) and count it into `skipped_secrets`; batch-write the rest. The
/// strict validation of `settings`/`infra` still runs — and can still
/// reject the whole request — before `extra` is touched, so a rejected
/// import writes nothing from any of the three maps.
async fn import_v2(
    state: &AppState,
    settings: HashMap<String, String>,
    infra: HashMap<String, String>,
    extra: HashMap<String, String>,
) -> Result<ImportResult, ApiError> {
    if settings.is_empty() && infra.is_empty() && extra.is_empty() {
        return Err(ApiError::bad_request("no settings to import"));
    }

    let mut unknown: Vec<&str> = Vec::new();
    let mut secret: Vec<&str> = Vec::new();
    let mut wrong_store: Vec<&str> = Vec::new();
    for key in settings.keys() {
        match find(SettingScope::Instance, key) {
            None => unknown.push(key.as_str()),
            Some(def) if def.has(SettingFlag::Secret) || def.has(SettingFlag::Internal) => {
                secret.push(key.as_str());
            }
            // A manifest key that exists but isn't `Store::Kv` (today: the
            // two `Store::Toml` keys, `base_url`/`editor.tinymist_lsp`)
            // doesn't belong in `settings` at all — writing it here would
            // land an inert orphan KV row that `export_settings` never
            // reads back (it walks `MANIFEST` per-store, not the raw KV
            // table), since the real value lives in `infra` instead.
            Some(def) if def.store != Store::Kv => {
                wrong_store.push(key.as_str());
            }
            Some(_) => {}
        }
    }
    if !unknown.is_empty() {
        unknown.sort_unstable();
        return Err(ApiError::bad_request(format!(
            "unknown setting key(s): {}", unknown.join(", "),
        )));
    }
    if !secret.is_empty() {
        secret.sort_unstable();
        return Err(ApiError::bad_request(format!(
            "secret/internal setting key(s) cannot be imported — use the secrets endpoint: {}",
            secret.join(", "),
        )));
    }
    if !wrong_store.is_empty() {
        wrong_store.sort_unstable();
        return Err(ApiError::bad_request(format!(
            "setting key(s) belong in `infra`, not `settings`: {}", wrong_store.join(", "),
        )));
    }

    let mut unknown_infra: Vec<&str> = Vec::new();
    for key in infra.keys() {
        let is_toml_key = find(SettingScope::Instance, key).is_some_and(|def| def.store == Store::Toml);
        if !is_toml_key {
            unknown_infra.push(key.as_str());
        }
    }
    if !unknown_infra.is_empty() {
        unknown_infra.sort_unstable();
        return Err(ApiError::bad_request(format!(
            "unknown infra key(s): {}", unknown_infra.join(", "),
        )));
    }

    // `extra`'s stripping pass — computed before any write, but it never
    // rejects the request by itself, so it doesn't need to run before the
    // `settings`/`infra` validation above; ordering it after just keeps the
    // "reject before write" checks together.
    let mut skipped_secrets = 0usize;
    let mut extra_entries: Vec<(&str, &str)> = Vec::with_capacity(extra.len());
    for (key, value) in &extra {
        if is_secret_or_internal(key) || is_legacy_secret_prefixed(key) {
            skipped_secrets += 1;
        } else {
            extra_entries.push((key.as_str(), value.as_str()));
        }
    }

    // Every key validated — now write. `settings`/`extra` (Kv) and `infra`
    // (Toml) touch two disjoint stores; an I/O error on either surfaces via
    // `?` before the next step runs, so there's no interleaved half-write
    // across the three maps.
    if !settings.is_empty() {
        let entries: Vec<(&str, &str)> = settings.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        sakka_db::settings::set_batch(&state.pool, &entries).await?;
    }
    if !infra.is_empty() {
        let mut config = SiteConfig::load(&state.project_dir)?;
        for (key, value) in &infra {
            apply_toml_field(key, value, &mut config);
        }
        config.save(&state.project_dir)?;
    }
    if !extra_entries.is_empty() {
        sakka_db::settings::set_batch(&state.pool, &extra_entries).await?;
    }

    Ok(ImportResult {
        imported: settings.len() + infra.len() + extra_entries.len(),
        skipped_secrets,
    })
}

// ── Settings export/import v2: secrets excluded, TOML infra covered ────
//
// v1 leaked every `Secret`-flagged key's raw value into `export_settings`'s
// output and let `import_settings` write a `Secret`/`Internal` key straight
// into the KV store, bypassing the write-only secrets endpoints entirely.
// These tests pin v2's fix: exports never carry a secret value, a v2 import
// rejects a payload naming any disallowed key without writing anything, and
// a v1 import still round-trips but silently strips secrets instead of
// smuggling them through. They also pin the fix to a follow-up regression
// scoping `settings`/`infra` to the manifest introduced: a raw KV key with
// no manifest entry (`layout.*`, `home.sections`, migration cruft, ...) now
// round-trips through the export's `extra` map instead of silently
// vanishing from the backup — and `extra`'s v1-style import tolerance still
// can't be used to smuggle a secret past the write-only endpoints.

#[cfg(test)]
mod export_import_v2_tests {
    use super::*;
    use super::tests_support::{admin_auth, admin_state};

    #[tokio::test]
    async fn export_v2_excludes_all_secret_keys_and_includes_infra() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let secret_defs: Vec<_> = MANIFEST.iter()
            .filter(|d| d.scope == SettingScope::Instance
                && (d.has(SettingFlag::Secret) || d.has(SettingFlag::Internal)))
            .collect();
        assert_eq!(secret_defs.len(), 5, "secret/internal manifest key count drifted — update this pin if intentional");
        for def in &secret_defs {
            sakka_db::settings::set(&state.pool, def.key, &format!("sekrit-{}", def.key)).await.unwrap();
        }
        sakka_db::settings::set(&state.pool, "site.title", "Public Title").await.unwrap();
        // A real, non-manifest KV key (migration-seeded by 0024_layout.sql,
        // same shape as `site.font_url`/`home.sections`/the component-config
        // keys) — proves `extra` carries the breadth `settings` deliberately
        // excludes, rather than that breadth silently vanishing from backups.
        sakka_db::settings::set(&state.pool, "layout.max_width", "800").await.unwrap();

        let export = export_settings(axum::extract::State(state)).await.unwrap().0;
        assert_eq!(export.version, 2);

        for def in &secret_defs {
            assert!(export.settings.get(def.key).is_none(), "'{}' leaked into export.settings", def.key);
            assert!(export.infra.get(def.key).is_none(), "'{}' leaked into export.infra", def.key);
            assert!(export.extra.get(def.key).is_none(), "'{}' leaked into export.extra", def.key);
        }
        // Whole-document check, not just `.settings`: a leak into `.infra`
        // or `.extra` would slip past the per-map assertions above but must
        // still fail this.
        let dump = serde_json::to_string(&export).unwrap();
        assert!(!dump.contains("sekrit-"), "a secret value leaked into the export: {dump}");

        assert_eq!(export.settings.get("site.title").map(String::as_str), Some("Public Title"));
        assert_eq!(export.extra.get("layout.max_width").map(String::as_str), Some("800"),
            "a non-manifest KV key must be carried through export in `extra`");

        // admin_state's sakka.toml sets base_url and omits [editor], so
        // tinymist_lsp falls back to EditorConfig::default() (true).
        assert_eq!(export.infra.get("base_url").map(String::as_str), Some("http://localhost"));
        assert_eq!(export.infra.get("editor.tinymist_lsp").map(String::as_str), Some("true"));
    }

    #[tokio::test]
    async fn v2_import_round_trips_kv_and_toml_values() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        sakka_db::settings::set(&state.pool, "site.title", "Original Title").await.unwrap();
        sakka_db::settings::set(&state.pool, "layout.max_width", "800").await.unwrap();
        {
            let mut config = SiteConfig::load(&state.project_dir).unwrap();
            config.base_url = "https://export-test.example".to_string();
            config.save(&state.project_dir).unwrap();
        }

        let export = export_settings(axum::extract::State(state.clone())).await.unwrap().0;
        assert_eq!(export.settings.get("site.title").map(String::as_str), Some("Original Title"));
        assert_eq!(export.infra.get("base_url").map(String::as_str), Some("https://export-test.example"));
        assert_eq!(export.extra.get("layout.max_width").map(String::as_str), Some("800"));

        // Wipe all three values so the import below has something to restore.
        sakka_db::settings::set(&state.pool, "site.title", "Wiped").await.unwrap();
        sakka_db::settings::set(&state.pool, "layout.max_width", "0").await.unwrap();
        {
            let mut config = SiteConfig::load(&state.project_dir).unwrap();
            config.base_url = "https://wiped.example".to_string();
            config.save(&state.project_dir).unwrap();
        }

        let payload = SettingsImport {
            version: EXPORT_VERSION,
            settings: export.settings.clone(),
            infra: export.infra.clone(),
            extra: export.extra.clone(),
        };
        let result = import_settings(
            axum::extract::State(state.clone()), Extension(admin_auth()), Json(payload),
        ).await.unwrap();
        assert_eq!(result.0.skipped_secrets, 0);
        assert_eq!(result.0.imported, export.settings.len() + export.infra.len() + export.extra.len());

        assert_eq!(
            sakka_db::settings::get(&state.pool, "site.title").await.unwrap().as_deref(),
            Some("Original Title"),
            "KV value must be restored by the v2 import",
        );
        let config = SiteConfig::load(&state.project_dir).unwrap();
        assert_eq!(config.base_url, "https://export-test.example", "TOML value must be restored by the v2 import");
        assert_eq!(
            sakka_db::settings::get(&state.pool, "layout.max_width").await.unwrap().as_deref(),
            Some("800"),
            "a non-manifest key carried in `extra` must survive an export -> wipe -> import round trip",
        );
    }

    #[tokio::test]
    async fn v2_import_rejects_unknown_key_and_writes_nothing() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        // `site.title` is migration-seeded (empty string), not absent — capture
        // the baseline rather than assuming `None`, so this proves "unchanged
        // by the rejected import" rather than "happens to still be unset".
        let title_before = sakka_db::settings::get(&state.pool, "site.title").await.unwrap();

        let mut settings = HashMap::new();
        settings.insert("nope".to_string(), "x".to_string());
        settings.insert("site.title".to_string(), "Should Not Persist".to_string());
        let payload = SettingsImport { version: EXPORT_VERSION, settings, infra: HashMap::new(), extra: HashMap::new() };

        let err = import_settings(
            axum::extract::State(state.clone()), Extension(admin_auth()), Json(payload),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
        assert!(err.1.contains("nope"), "error must name the offending key: {}", err.1);

        assert!(sakka_db::settings::get(&state.pool, "nope").await.unwrap().is_none());
        assert_eq!(
            sakka_db::settings::get(&state.pool, "site.title").await.unwrap(), title_before,
            "no partial import: a valid key alongside a rejected one must not be written",
        );
    }

    #[tokio::test]
    async fn v2_import_rejects_secret_key_and_writes_nothing() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let title_before = sakka_db::settings::get(&state.pool, "site.title").await.unwrap();

        let mut settings = HashMap::new();
        settings.insert("security.abuseipdb_key".to_string(), "k".to_string());
        settings.insert("site.title".to_string(), "Should Not Persist".to_string());
        let payload = SettingsImport { version: EXPORT_VERSION, settings, infra: HashMap::new(), extra: HashMap::new() };

        let err = import_settings(
            axum::extract::State(state.clone()), Extension(admin_auth()), Json(payload),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
        assert!(err.1.contains("security.abuseipdb_key"), "error must name the offending key: {}", err.1);

        assert!(sakka_db::settings::get(&state.pool, "security.abuseipdb_key").await.unwrap().is_none());
        assert_eq!(
            sakka_db::settings::get(&state.pool, "site.title").await.unwrap(), title_before,
            "no partial import: a valid key alongside a rejected secret must not be written",
        );
    }

    /// A `Store::Toml` manifest key (`base_url`/`editor.tinymist_lsp`)
    /// placed in `settings` instead of `infra` used to pass validation
    /// silently and land as an inert orphan KV row — `export_settings`
    /// would never read it back, since it walks `MANIFEST` per-store, so
    /// the value would just sit there unreachable. Must 400 naming the key
    /// and write nothing, the same as the unknown/secret cases above.
    #[tokio::test]
    async fn v2_import_rejects_toml_backed_key_inside_settings_and_writes_nothing() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        // Bystander key baseline — proves this key is unchanged by the
        // rejected import, not just that `base_url` itself wasn't written.
        let title_before = sakka_db::settings::get(&state.pool, "site.title").await.unwrap();

        let mut settings = HashMap::new();
        settings.insert("base_url".to_string(), "https://x".to_string());
        let payload = SettingsImport { version: EXPORT_VERSION, settings, infra: HashMap::new(), extra: HashMap::new() };

        let err = import_settings(
            axum::extract::State(state.clone()), Extension(admin_auth()), Json(payload),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
        assert!(err.1.contains("base_url"), "error must name the offending key: {}", err.1);
        assert!(err.1.contains("infra"), "error should point the caller at infra: {}", err.1);

        assert!(
            sakka_db::settings::get(&state.pool, "base_url").await.unwrap().is_none(),
            "a Store::Toml key must never be written as an inert orphan KV row",
        );
        assert_eq!(
            sakka_db::settings::get(&state.pool, "site.title").await.unwrap(), title_before,
            "no partial import: a bystander key must be unchanged by the rejected import",
        );
    }

    #[tokio::test]
    async fn v2_import_rejects_unknown_infra_key() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let mut infra = HashMap::new();
        infra.insert("not.a.toml.key".to_string(), "x".to_string());
        let payload = SettingsImport { version: EXPORT_VERSION, settings: HashMap::new(), infra, extra: HashMap::new() };

        let err = import_settings(
            axum::extract::State(state), Extension(admin_auth()), Json(payload),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
        assert!(err.1.contains("not.a.toml.key"), "error must name the offending infra key: {}", err.1);
    }

    /// Cross-map proof, not just per-map: an otherwise-valid `settings` key
    /// must not be written when `infra` fails validation in the *same*
    /// request. The per-map tests above (`v2_import_rejects_unknown_key_...`,
    /// `..._rejects_secret_key_...`) only ever combine a bad key with a good
    /// key *inside* `settings`; this proves the "validate everything, then
    /// write" ordering actually spans `settings`/`infra` as two separate
    /// maps, not just two entries of one map.
    #[tokio::test]
    async fn v2_import_rejects_invalid_infra_key_and_writes_nothing_from_valid_settings() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let title_before = sakka_db::settings::get(&state.pool, "site.title").await.unwrap();

        let mut settings = HashMap::new();
        settings.insert("site.title".to_string(), "Should Not Persist".to_string());
        let mut infra = HashMap::new();
        infra.insert("not.a.toml.key".to_string(), "x".to_string());
        let payload = SettingsImport { version: EXPORT_VERSION, settings, infra, extra: HashMap::new() };

        let err = import_settings(
            axum::extract::State(state.clone()), Extension(admin_auth()), Json(payload),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
        assert!(err.1.contains("not.a.toml.key"), "error must name the offending infra key: {}", err.1);

        assert_eq!(
            sakka_db::settings::get(&state.pool, "site.title").await.unwrap(), title_before,
            "no partial import: a valid `settings` key must not be written when `infra` fails validation",
        );
    }

    /// `extra` gets v1-style tolerance, not v2-style strict rejection — but
    /// that tolerance must still stop short of writing a secret. A
    /// `Secret`-flagged manifest key placed in `extra` (instead of, or in
    /// addition to, `settings` where it would 400 the whole request) must be
    /// silently stripped and counted, the same as it would be for a v1
    /// import — proving `extra` cannot be used to smuggle a secret value
    /// past the write-only secrets endpoints just by moving it to the map
    /// that isn't manifest-validated.
    #[tokio::test]
    async fn v2_import_strips_secret_key_inside_extra_and_reports_skipped() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let mut extra = HashMap::new();
        extra.insert("security.abuseipdb_key".to_string(), "smuggled".to_string());
        extra.insert("layout.max_width".to_string(), "800".to_string());
        let payload = SettingsImport {
            version: EXPORT_VERSION, settings: HashMap::new(), infra: HashMap::new(), extra,
        };

        let result = import_settings(
            axum::extract::State(state.clone()), Extension(admin_auth()), Json(payload),
        ).await.unwrap();
        assert_eq!(result.0.imported, 1, "only the non-secret extra key counts as imported");
        assert_eq!(result.0.skipped_secrets, 1);

        assert!(
            sakka_db::settings::get(&state.pool, "security.abuseipdb_key").await.unwrap().is_none(),
            "a secret key inside `extra` must be stripped rather than written",
        );
        assert_eq!(
            sakka_db::settings::get(&state.pool, "layout.max_width").await.unwrap().as_deref(),
            Some("800"),
            "a non-secret extra key must still be written",
        );
    }

    #[tokio::test]
    async fn v1_import_strips_secret_keys_and_reports_skipped() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let mut settings = HashMap::new();
        settings.insert("security.abuseipdb_key".to_string(), "k".to_string());
        settings.insert("site.title".to_string(), "V1 Title".to_string());
        let payload = SettingsImport { version: 1, settings, infra: HashMap::new(), extra: HashMap::new() };

        let result = import_settings(
            axum::extract::State(state.clone()), Extension(admin_auth()), Json(payload),
        ).await.unwrap();
        assert_eq!(result.0.imported, 1, "only the non-secret key counts as imported");
        assert_eq!(result.0.skipped_secrets, 1);

        assert!(
            sakka_db::settings::get(&state.pool, "security.abuseipdb_key").await.unwrap().is_none(),
            "v1 import must strip secret keys rather than write them",
        );
        assert_eq!(
            sakka_db::settings::get(&state.pool, "site.title").await.unwrap().as_deref(),
            Some("V1 Title"),
        );
    }

    #[tokio::test]
    async fn v1_import_tolerates_unknown_keys() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let mut settings = HashMap::new();
        settings.insert("totally.unknown.junk".to_string(), "value".to_string());
        let payload = SettingsImport { version: 1, settings, infra: HashMap::new(), extra: HashMap::new() };

        let result = import_settings(
            axum::extract::State(state.clone()), Extension(admin_auth()), Json(payload),
        ).await.unwrap();
        assert_eq!(result.0.imported, 1, "unknown keys are legacy-tolerated, not rejected");
        assert_eq!(result.0.skipped_secrets, 0);

        assert_eq!(
            sakka_db::settings::get(&state.pool, "totally.unknown.junk").await.unwrap().as_deref(),
            Some("value"),
        );
    }

    #[test]
    fn settings_import_deserializes_v1_payload_without_infra_field() {
        let json = r#"{"version":1,"settings":{"site.title":"Legacy"}}"#;
        let parsed: SettingsImport = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.version, 1);
        assert!(parsed.infra.is_empty(), "a v1 payload has no infra field — must default to empty, not fail to parse");
        assert!(parsed.extra.is_empty(), "a v1 payload has no extra field — must default to empty, not fail to parse");
    }

    /// A v2 export produced before `extra` existed has no `extra` field
    /// either — the same "old payload, new optional field" shape as the v1
    /// case above, but for a v2-versioned payload instead of a v1 one.
    #[test]
    fn settings_import_deserializes_pre_extra_v2_payload() {
        let json = r#"{"version":2,"settings":{"site.title":"Legacy"},"infra":{"base_url":"http://old.example"}}"#;
        let parsed: SettingsImport = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.version, 2);
        assert_eq!(parsed.infra.get("base_url").map(String::as_str), Some("http://old.example"));
        assert!(parsed.extra.is_empty(), "a pre-extra v2 payload has no extra field — must default to empty, not fail to parse");
    }

    #[tokio::test]
    async fn import_settings_rejects_unrecognized_version() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let title_before = sakka_db::settings::get(&state.pool, "site.title").await.unwrap();

        let mut settings = HashMap::new();
        settings.insert("site.title".to_string(), "x".to_string());
        let payload = SettingsImport { version: 3, settings, infra: HashMap::new(), extra: HashMap::new() };

        let err = import_settings(
            axum::extract::State(state.clone()), Extension(admin_auth()), Json(payload),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
        assert_eq!(
            sakka_db::settings::get(&state.pool, "site.title").await.unwrap(), title_before,
            "an unrecognized version must reject before writing anything",
        );
    }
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
