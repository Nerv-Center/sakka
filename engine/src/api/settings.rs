use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use sakka_content::config::{SiteConfig, SiteConfigPublic};

use super::ApiError;
use super::settings_manifest::{MANIFEST, SettingFlag, SettingScope, Store, find, validate_patch};
use super::settings_scoped::{
    apply_toml_field, check_theme_values, decode, rebuild_ip_reputation, toml_field,
};

/// Key prefixes that contain secrets and must never appear in the
/// unauthenticated `GET /settings` response.
const SECRET_KEY_PREFIXES: &[&str] = &[
    "security.abuseipdb_key",
    "security.crowdsec_key",
    "security.getipintel_email",
    "crawler.canary_secret",
];

/// Operational/posture keys that are admin-only — registration policy,
/// invite TTL, the MAC access-control policy document, and the firewall's
/// own IP-reputation/GeoIP posture (master switch, confidence threshold,
/// Tor/VPN blocking, the CrowdSec LAPI URL, the GeoIP database's host
/// filesystem path, and the blocked/allowed country lists). Returning them anonymously fingerprints the deployment's
/// auth *and* firewall posture for free — e.g. `"security.block_tor":
/// "false"` tells a scanner Tor exits aren't filtered here, and
/// `geoip.mmdb_path` leaks a host filesystem path, the same disclosure
/// class `project_root_uri` above already guards against. The three
/// provider secrets (`security.abuseipdb_key`/`crowdsec_key`/
/// `getipintel_email`) don't need an entry here — `SECRET_KEY_PREFIXES`
/// strips them unconditionally, admins included.
///
/// The admin settings/firewall pages (`GeneralSettings.vue`,
/// `DashboardTab.vue`, `AutomatedTab.vue`, `IntegrationsSettings.vue`) *do*
/// read these keys off this same public endpoint via the SPA's
/// `getSettings()` — that's safe only because the browser's session cookie
/// rides along on every fetch (`credentials: 'include'`), so an admin's own
/// request still resolves `is_admin = true` below and gets the unfiltered
/// map; a non-admin or anonymous caller hitting this same endpoint never
/// does.
const PRIVATE_RUNTIME_KEYS: &[&str] = &[
    "registration_open",
    "invite_ttl_hours",
    "security.mac_config",
    "security.ip_reputation_enabled",
    "security.ip_reputation_threshold",
    "security.block_tor",
    "security.block_vpn",
    "security.crowdsec_url",
    "geoip.mmdb_path",
    "geoip.blocked_countries",
    "geoip.allowed_countries",
];

/// Strip secret keys from the runtime settings map — always — and the
/// admin-only operational keys unless the caller is an authenticated admin
/// (the admin settings UI must read the current registration policy back;
/// the anonymous-fingerprinting concern only applies to unauthed callers).
fn filter_secret_keys(
    mut map: HashMap<String, String>,
    include_private: bool,
) -> HashMap<String, String> {
    map.retain(|key, _| {
        !SECRET_KEY_PREFIXES.iter().any(|prefix| key == *prefix)
            && (include_private || !PRIVATE_RUNTIME_KEYS.iter().any(|k| key == *k))
    });
    map
}

#[derive(Serialize, schemars::JsonSchema)]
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
    /// Runtime settings stored in the DB (e.g. `registration_open`, `invite_ttl_hours`).
    pub runtime_settings: std::collections::HashMap<String, String>,
}

pub async fn get_settings(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> Result<Json<SettingsResponse>, ApiError> {
    // Infra config (base_url, editor, git, media, oidc) from TOML
    let config = SiteConfig::load(&state.project_dir)?;
    // Mutable site settings from DB (override TOML values)
    let overrides = sakka_db::settings::get_site_overrides(&state.pool).await?;
    let site_themes = crate::site_themes::SiteThemes::from(&config, &overrides)
        .with_rendered_homepage(&state.project_dir.join("themes"))
        .await;

    let public_config = SiteConfigPublic {
        title: overrides.title.unwrap_or_else(|| config.title.clone()),
        base_url: config.base_url.clone(),
        description: overrides.description.or_else(|| config.description.clone()),
        default_theme: Some(site_themes.default),
        homepage_theme: site_themes.homepage,
        posts_per_page: overrides.posts_per_page.or(config.posts_per_page),
        locale: overrides.locale.or_else(|| config.locale.clone()),
        date_format: overrides.date_format.or_else(|| config.date_format.clone()),
        default_license: overrides.default_license,
        default_visibility: overrides.default_visibility,
        editor: config.editor.clone(),
        allow_custom_js: config.security.allow_custom_js,
        show_license_footer: overrides.show_license_footer.unwrap_or(true),
        show_license_badge: overrides.show_license_badge.unwrap_or(true),
    };

    let themes = list_themes(&state.project_dir);
    let runtime_settings = sakka_db::settings::get_all(&state.pool)
        .await
        .unwrap_or_default();

    // Only authenticated callers receive the project root URI. The endpoint
    // is on the public router (login page reads branding/locale here), but
    // disclosing the host filesystem layout to anonymous probes adds no
    // value for unauthenticated callers and helps server-fingerprinting.
    let auth_user = crate::api::posts::try_extract_auth(&state, &headers).await;
    let project_root_uri = auth_user
        .as_ref()
        .map(|_| path_to_file_uri(&state.project_dir));
    // Admins additionally read the operational keys (registration policy etc.)
    // so the settings UI can display current values; they stay hidden from
    // everyone else. Tokenless development grants the synthetic admin on write
    // paths too; configured API authentication must not widen anonymous reads.
    let is_admin = auth_user
        .as_ref()
        .is_some_and(|u| u.role == "admin" && u.id != 0)
        || (state.dev_mode && state.api_token_hash.is_none());

    Ok(Json(SettingsResponse {
        config: public_config,
        themes,
        project_root_uri,
        runtime_settings: filter_secret_keys(runtime_settings, is_admin),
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
                && !name.starts_with('.')
            {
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
// struct the scoped settings API replaces, each with its own dedicated config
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
    SECRET_KEY_PREFIXES.contains(&key)
}

#[derive(Serialize, Deserialize, schemars::JsonSchema)]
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

    let instance_keys: HashSet<&str> = MANIFEST
        .iter()
        .filter(|d| d.scope == SettingScope::Instance)
        .map(|d| d.key)
        .collect();

    let mut settings = HashMap::new();
    let mut infra = HashMap::new();
    for def in MANIFEST
        .iter()
        .filter(|d| d.scope == SettingScope::Instance)
    {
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

#[derive(Debug, Serialize, schemars::JsonSchema)]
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
        v => {
            return Err(ApiError::bad_request(format!(
                "unsupported export version {v} (expected 1 or {EXPORT_VERSION})"
            )));
        }
    };

    // An import can silently write any subset of the reputation/geoip keys
    // (v1 batch-writes everything non-secret; v2's `settings` map does too,
    // once it passes the stricter per-key validation) — the same stale-
    // checker exposure `patch_instance_settings` closes, through the
    // backup-restore door instead of the settings form. Unconditional is
    // deliberate: figuring out which of the 11 keys an import actually
    // touched isn't worth it when the rebuild itself is cheap.
    rebuild_ip_reputation(&state).await;
    // The same holds for the crawler policy and its custom rules, and for
    // the crawler observation settings.
    state.reload_crawler_cache().await;
    if let Err(error) = crate::serve::crawler_observer::refresh_config(&state).await {
        tracing::warn!(%error, "imported observation settings; retaining last known runtime configuration until refresh succeeds");
    }

    // An import can also change what the public pages show: manifest keys
    // flagged `RebuildRequired`, and `extra` keys the manifest does not
    // declare (layout, home sections, components). Rebuild the site.
    state.build_queue.build_background();

    let detail = format!("imported {} settings", result.imported);
    let _ = sakka_db::audit::log(
        &state.pool,
        Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::SETTINGS_UPDATE,
        None,
        None,
        Some(&detail),
        None,
    )
    .await;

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
/// data, not a disclosure risk). Values of keys the manifest declares get
/// the same checks as PATCH ([`check_import_values`]).
async fn import_v1(
    state: &AppState,
    settings: HashMap<String, String>,
) -> Result<ImportResult, ApiError> {
    if settings.is_empty() {
        return Err(ApiError::bad_request("no settings to import"));
    }

    let mut skipped_secrets = 0usize;
    let mut kept = HashMap::with_capacity(settings.len());
    for (key, value) in settings {
        if is_secret_or_internal(&key) || is_legacy_secret_prefixed(&key) {
            skipped_secrets += 1;
        } else {
            kept.insert(key, value);
        }
    }
    let (kept, refused) = check_import_values(kept);
    refuse_invalid_values(refused)?;
    check_theme_values(
        &state.project_dir,
        &kept
            .iter()
            .map(|(k, v)| (k.as_str(), Some(v.as_str())))
            .collect::<Vec<_>>(),
    )
    .await?;

    let entries: Vec<(&str, &str)> = kept.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let imported = sakka_db::settings::set_batch(&state.pool, &entries).await?;
    Ok(ImportResult {
        imported,
        skipped_secrets,
    })
}

/// Checks imported instance-setting values the way `PATCH
/// /settings/instance` does. Each value of a key the manifest declares is
/// decoded to the JSON a PATCH would carry and run through
/// [`validate_patch`], and comes back in the form PATCH stores (e.g. a base
/// URL without its trailing slash). An empty value is kept unchecked:
/// exports carry it for a setting that was never set (migrations seed
/// `site.posts_per_page` empty), and writing it back restores "not set".
/// Keys the manifest does not declare come back unchanged. Returns the
/// values and, for each refused one, `'key': reason`.
fn check_import_values(values: HashMap<String, String>) -> (HashMap<String, String>, Vec<String>) {
    let mut checked = HashMap::with_capacity(values.len());
    let mut refused = Vec::new();
    for (key, raw) in values {
        let Some(def) = find(SettingScope::Instance, &key).filter(|_| !raw.is_empty()) else {
            checked.insert(key, raw);
            continue;
        };
        let patch = serde_json::Map::from_iter([(key.clone(), decode(&def.ty, &raw))]);
        match validate_patch(SettingScope::Instance, &patch) {
            Ok(entries) => {
                let stored = entries.into_iter().find_map(|entry| entry.value);
                checked.insert(key, stored.unwrap_or(raw));
            }
            Err(reason) => refused.push(reason),
        }
    }
    (checked, refused)
}

/// Refuses an import if [`check_import_values`] refused any value, naming
/// each key with its reason.
fn refuse_invalid_values(mut refused: Vec<String>) -> Result<(), ApiError> {
    if refused.is_empty() {
        return Ok(());
    }
    refused.sort_unstable();
    Err(ApiError::bad_request(format!(
        "invalid setting value(s): {}",
        refused.join("; ")
    )))
}

/// Settings removed on purpose. A v2 export made before a removal still
/// lists the key under `settings`, so `import_v2` skips it instead of
/// refusing the whole file as unknown.
const RETIRED_SETTING_KEYS: &[&str] = &["default_role"];

/// v2 import: validate `settings`/`infra` against the manifest before
/// writing anything. An unknown key, a `Secret`/`Internal` key, or a
/// `settings` key that's actually `Store::Toml`-backed (it belongs in
/// `infra`, not `settings` — writing it here would land an inert orphan KV
/// row `export_settings` never reads back) rejects the whole request with a
/// 400 naming every offender, rather than silently dropping it (v1's
/// tolerance) or partially applying the good keys. Their values then get
/// the same checks as PATCH ([`check_import_values`]), and one refused
/// value refuses the whole request the same way.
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
///
/// A key in [`RETIRED_SETTING_KEYS`] is dropped from `settings` before any
/// of that, and logged: exports made before the setting was removed still
/// list it, and those backups must restore.
async fn import_v2(
    state: &AppState,
    mut settings: HashMap<String, String>,
    infra: HashMap<String, String>,
    extra: HashMap<String, String>,
) -> Result<ImportResult, ApiError> {
    settings.retain(|key, _| {
        let retired = RETIRED_SETTING_KEYS.contains(&key.as_str());
        if retired {
            tracing::info!(%key, "settings import skipped a retired setting");
        }
        !retired
    });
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
            "unknown setting key(s): {}",
            unknown.join(", "),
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
            "setting key(s) belong in `infra`, not `settings`: {}",
            wrong_store.join(", "),
        )));
    }

    let mut unknown_infra: Vec<&str> = Vec::new();
    for key in infra.keys() {
        let is_toml_key =
            find(SettingScope::Instance, key).is_some_and(|def| def.store == Store::Toml);
        if !is_toml_key {
            unknown_infra.push(key.as_str());
        }
    }
    if !unknown_infra.is_empty() {
        unknown_infra.sort_unstable();
        return Err(ApiError::bad_request(format!(
            "unknown infra key(s): {}",
            unknown_infra.join(", "),
        )));
    }

    // Values get the same checks as PATCH; one refused value refuses the
    // whole request before anything is written.
    let (settings, mut refused) = check_import_values(settings);
    let (infra, refused_infra) = check_import_values(infra);
    refused.extend(refused_infra);
    refuse_invalid_values(refused)?;
    check_theme_values(
        &state.project_dir,
        &settings
            .iter()
            .map(|(k, v)| (k.as_str(), Some(v.as_str())))
            .collect::<Vec<_>>(),
    )
    .await?;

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
        let entries: Vec<(&str, &str)> = settings
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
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
mod export_import_v2_tests;

// ── /api/settings: project_root_uri leak regression ─────────────────
//
// Background: `GET /api/settings` is on the public sub-router (the login
// page reads branding/locale before sign-in). The `project_root_uri`
// field — an absolute `file://` URI for the project directory — used to
// be returned to every caller, leaking the host filesystem layout to
// anonymous probes. Fix: include it only when the request carries valid
// credentials.

#[cfg(test)]
mod project_root_uri_tests;

// ── /api/settings: private runtime keys are admin-readable only ─────────
//
// Registration policy (`registration_open`, `invite_ttl_hours`) is hidden
// from anonymous and non-admin callers (fingerprints the deployment's auth
// posture) but MUST be returned to an authenticated admin — the settings
// UI reads current values back. True secrets (API keys) are stripped for
// everyone, admins included.

#[cfg(test)]
mod private_runtime_keys_tests;

// ── Shared test fixtures ──────────────────────────────────────────────
//
// `admin_auth`/`admin_state`/`bearer_for` back both this file's own tests
// and `settings_scoped.rs`'s read-engine tests (`crate::api::settings::
// tests_support::admin_state`) — kept `pub(crate)` here since this module
// already owns the `AppState` + minimal `sakka.toml` fixture pattern every
// settings test needs; a second copy in `settings_scoped.rs` would be the
// exact hand-maintained duplication the manifest itself exists to avoid.

#[cfg(test)]
pub(crate) mod tests_support;

// ── patch_instance_settings: video transcoding fields round-trip ─────
//
// Verify that PATCHing the five media.convert.video.* manifest keys through
// the scoped instance API persists them and that GET /settings (the
// surviving legacy read handler) reflects them back via runtime_settings —
// proving the two endpoints agree on the same underlying KV rows.

#[cfg(test)]
mod video_transcoding_settings_tests;
