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
use super::settings_scoped::{apply_toml_field, rebuild_ip_reputation, toml_field};
use super::ApiError;

/// Key prefixes that contain secrets and must never appear in the
/// unauthenticated `GET /settings` response.
const SECRET_KEY_PREFIXES: &[&str] = &[
    "security.abuseipdb_key",
    "security.crowdsec_key",
    "security.getipintel_email",
    "crawler.canary_secret",
];

/// Operational/posture keys that are admin-only — registration policy,
/// default role assignment, invite TTL, the MAC access-control policy
/// document, and the firewall's own IP-reputation/GeoIP posture (master
/// switch, confidence threshold, Tor/VPN blocking, the CrowdSec LAPI URL,
/// the GeoIP database's host filesystem path, and the blocked/allowed
/// country lists). Returning them anonymously fingerprints the deployment's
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
    "default_role",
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
fn filter_secret_keys(mut map: HashMap<String, String>, include_private: bool) -> HashMap<String, String> {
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
    /// Runtime settings stored in the DB (e.g. `registration_open`, `default_role`).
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
        v => return Err(ApiError::bad_request(format!(
            "unsupported export version {v} (expected 1 or {EXPORT_VERSION})"
        ))),
    };

    // An import can silently write any subset of the reputation/geoip keys
    // (v1 batch-writes everything non-secret; v2's `settings` map does too,
    // once it passes the stricter per-key validation) — the same stale-
    // checker exposure `patch_instance_settings` closes, through the
    // backup-restore door instead of the settings form. Unconditional is
    // deliberate: figuring out which of the 11 keys an import actually
    // touched isn't worth it when the rebuild itself is cheap.
    rebuild_ip_reputation(&state).await;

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
        assert_eq!(secret_defs.len(), 4, "secret/internal manifest key count drifted — update this pin if intentional");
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

    /// `import_settings` can write any subset of the reputation/geoip keys
    /// (v1 batch-writes them; v2's `settings` map does too, once each key
    /// passes manifest validation) without ever touching the running
    /// checker — the same stale-config bug `patch_instance_settings`'s
    /// hot-apply closes, reachable through the backup-restore door instead
    /// of the settings form.
    #[tokio::test]
    async fn import_settings_hot_applies_reputation_settings() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::settings::set(&state.pool, "security.ip_reputation_enabled", "true").await.unwrap();
        sakka_db::settings::set(&state.pool, "security.abuseipdb_key", "test-key").await.unwrap();
        *state.ip_reputation.write().await =
            crate::serve::build_ip_reputation_checker(&state.pool).await.unwrap().map(Arc::new);
        assert!(state.ip_reputation.read().await.is_some(), "precondition: checker built");

        let mut settings = HashMap::new();
        settings.insert("security.ip_reputation_enabled".to_string(), "false".to_string());
        let payload = SettingsImport { version: EXPORT_VERSION, settings, infra: HashMap::new(), extra: HashMap::new() };

        import_settings(
            axum::extract::State(state.clone()), Extension(admin_auth()), Json(payload),
        ).await.unwrap();

        assert!(
            state.ip_reputation.read().await.is_none(),
            "import must hot-apply the reputation settings it just wrote, dropping the checker like the PATCH handler does",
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
    use super::tests_support::{admin_auth, bearer_for};
    use crate::api::settings_scoped::{patch_instance_settings, put_instance_secret, SecretBody};
    use axum::extract::Path;
    use axum::http::HeaderMap;

    /// Seed through the real scoped write paths — `patch_instance_settings`
    /// for the plain runtime key, `put_instance_secret` for the true secret
    /// — rather than poking the KV store directly, so this module proves
    /// `get_settings`' filtering holds for values written the way an admin
    /// actually writes them (the production replacements for the deleted
    /// `UpdateSettings`/`update_settings`).
    async fn seeded_state(tmp: &std::path::Path) -> Arc<AppState> {
        let state = crate::api::posts::tests::make_state(tmp).await;
        std::fs::write(
            state.project_dir.join("sakka.toml"),
            br#"
title = "Test"
base_url = "http://localhost"
"#,
        ).unwrap();

        let mut patch = serde_json::Map::new();
        patch.insert("registration_open".to_string(), serde_json::json!(false));
        let _ = patch_instance_settings(
            axum::extract::State(state.clone()), Extension(admin_auth()), Json(patch),
        ).await.unwrap();
        let _ = put_instance_secret(
            axum::extract::State(state.clone()), Extension(admin_auth()),
            Path("security.abuseipdb_key".to_string()),
            Json(SecretBody { value: "s3cret".to_string() }),
        ).await.unwrap();

        state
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

    /// `security.mac_config` regression, public-strip side: moving this key
    /// off `Secret` onto `AdminPrivate` (so an admin can finally read the
    /// policy back — see `settings_scoped.rs`'s `http_tests` module,
    /// `admin_reads_reflect_a_stored_custom_mac_config_not_defaults`) must
    /// not also make it visible to anonymous or non-admin callers. It's a
    /// `PRIVATE_RUNTIME_KEYS` entry now, so it gets exactly the same
    /// treatment as `registration_open` above — present for an admin, absent
    /// for everyone else.
    #[tokio::test]
    async fn anon_and_non_admin_do_not_see_mac_config() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;
        std::fs::write(
            state.project_dir.join("sakka.toml"),
            br#"
title = "Test"
base_url = "http://localhost"
"#,
        ).unwrap();

        let mut patch = serde_json::Map::new();
        patch.insert(
            "security.mac_config".to_string(),
            serde_json::json!(r#"{"roles":{"admin":{"wan":{"allowed":true,"mfa":"required"}}}}"#),
        );
        let _ = patch_instance_settings(
            axum::extract::State(state.clone()), Extension(admin_auth()), Json(patch),
        ).await.unwrap();

        let anon = get_settings(axum::extract::State(state.clone()), HeaderMap::new()).await.unwrap();
        assert!(!anon.0.runtime_settings.contains_key("security.mac_config"),
            "anon must not see the MAC access-control policy");

        let headers = bearer_for(&state, "plain-user-mac", sakka_db::users::Role::User).await;
        let user = get_settings(axum::extract::State(state), headers).await.unwrap();
        assert!(!user.0.runtime_settings.contains_key("security.mac_config"),
            "non-admin must not see the MAC access-control policy");
    }

    /// Firewall posture regression: `security.ip_reputation_enabled`,
    /// `security.ip_reputation_threshold`, `security.block_tor`,
    /// `security.block_vpn`, `security.crowdsec_url` (the internal CrowdSec
    /// LAPI endpoint), and `geoip.mmdb_path`/`geoip.blocked_countries`/
    /// `geoip.allowed_countries` used to fall through `filter_secret_keys`
    /// unfiltered — an anonymous `GET /api/settings` disclosed which
    /// firewall layers are armed, at what threshold, and the GeoIP
    /// database's host filesystem path (the same leak class
    /// `project_root_uri_tests` pins for the project directory). Same
    /// treatment as `registration_open`/`security.mac_config` above: present
    /// for an admin (the DashboardTab/AutomatedTab/IntegrationsSettings
    /// pages read them back through this exact endpoint), absent for
    /// anon/non-admin.
    #[tokio::test]
    async fn anon_and_non_admin_do_not_see_reputation_or_geoip_posture() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;
        std::fs::write(
            state.project_dir.join("sakka.toml"),
            br#"
title = "Test"
base_url = "http://localhost"
"#,
        ).unwrap();

        let mut patch = serde_json::Map::new();
        patch.insert("security.ip_reputation_enabled".to_string(), serde_json::json!(true));
        patch.insert("security.ip_reputation_threshold".to_string(), serde_json::json!(80));
        patch.insert("security.crowdsec_url".to_string(), serde_json::json!("http://crowdsec.internal:8080"));
        patch.insert("security.block_tor".to_string(), serde_json::json!(true));
        patch.insert("security.block_vpn".to_string(), serde_json::json!(true));
        patch.insert("geoip.mmdb_path".to_string(), serde_json::json!("/var/lib/sakka/GeoLite2-Country.mmdb"));
        patch.insert("geoip.blocked_countries".to_string(), serde_json::json!("RU,CN"));
        patch.insert("geoip.allowed_countries".to_string(), serde_json::json!("US,CA"));
        let _ = patch_instance_settings(
            axum::extract::State(state.clone()), Extension(admin_auth()), Json(patch),
        ).await.unwrap();

        const ADDED_KEYS: &[&str] = &[
            "security.ip_reputation_enabled",
            "security.ip_reputation_threshold",
            "security.block_tor",
            "security.block_vpn",
            "security.crowdsec_url",
            "geoip.mmdb_path",
            "geoip.blocked_countries",
            "geoip.allowed_countries",
        ];

        let anon = get_settings(axum::extract::State(state.clone()), HeaderMap::new()).await.unwrap();
        for key in ADDED_KEYS {
            assert!(!anon.0.runtime_settings.contains_key(*key),
                "anon must not see firewall posture key '{key}'");
        }

        let headers = bearer_for(&state, "plain-user-reputation", sakka_db::users::Role::User).await;
        let user = get_settings(axum::extract::State(state.clone()), headers).await.unwrap();
        for key in ADDED_KEYS {
            assert!(!user.0.runtime_settings.contains_key(*key),
                "non-admin must not see firewall posture key '{key}'");
        }

        let admin_headers = bearer_for(&state, "the-admin-reputation", sakka_db::users::Role::Admin).await;
        let admin = get_settings(axum::extract::State(state), admin_headers).await.unwrap();
        assert_eq!(admin.0.runtime_settings.get("security.ip_reputation_enabled").map(String::as_str), Some("true"),
            "admin must read the reputation master switch back");
        assert_eq!(admin.0.runtime_settings.get("security.ip_reputation_threshold").map(String::as_str), Some("80"),
            "admin must read the reputation threshold back");
        assert_eq!(admin.0.runtime_settings.get("security.crowdsec_url").map(String::as_str), Some("http://crowdsec.internal:8080"),
            "admin must read the CrowdSec LAPI URL back");
        assert_eq!(admin.0.runtime_settings.get("security.block_tor").map(String::as_str), Some("true"),
            "admin must read the Tor-blocking flag back");
        assert_eq!(admin.0.runtime_settings.get("security.block_vpn").map(String::as_str), Some("true"),
            "admin must read the VPN-blocking flag back");
        assert_eq!(admin.0.runtime_settings.get("geoip.mmdb_path").map(String::as_str), Some("/var/lib/sakka/GeoLite2-Country.mmdb"),
            "admin must read the GeoIP database path back");
        assert_eq!(admin.0.runtime_settings.get("geoip.blocked_countries").map(String::as_str), Some("RU,CN"),
            "admin must read the blocked-countries list back");
        assert_eq!(admin.0.runtime_settings.get("geoip.allowed_countries").map(String::as_str), Some("US,CA"),
            "admin must read the allowed-countries list back");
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

        let mut patch = serde_json::Map::new();
        patch.insert("registration_open".to_string(), serde_json::json!(true));
        let _ = patch_instance_settings(
            axum::extract::State(state.clone()), Extension(admin_auth()), Json(patch),
        ).await.unwrap();
        let _ = put_instance_secret(
            axum::extract::State(state.clone()), Extension(admin_auth()),
            Path("security.abuseipdb_key".to_string()),
            Json(SecretBody { value: "s3cret".to_string() }),
        ).await.unwrap();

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
// `admin_auth`/`admin_state`/`bearer_for` back both this file's own tests
// and `settings_scoped.rs`'s read-engine tests (`crate::api::settings::
// tests_support::admin_state`) — kept `pub(crate)` here since this module
// already owns the `AppState` + minimal `sakka.toml` fixture pattern every
// settings test needs; a second copy in `settings_scoped.rs` would be the
// exact hand-maintained duplication the manifest itself exists to avoid.

#[cfg(test)]
pub(crate) mod tests_support {
    use std::sync::Arc;

    use axum::http::HeaderMap;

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

    /// Bearer-auth `HeaderMap` for a freshly-created user + session — what
    /// the legacy `GET /settings` handler needs to resolve `try_extract_auth`
    /// to a real caller (it reads the `Authorization` header directly,
    /// unlike the scoped settings handlers above, which take an
    /// already-resolved `Extension<AuthUser>`).
    pub(crate) async fn bearer_for(state: &Arc<AppState>, name: &str, role: sakka_db::users::Role) -> HeaderMap {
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
}

// ── patch_instance_settings: video transcoding fields round-trip ─────
//
// Verify that PATCHing the five media.convert.video.* manifest keys through
// the scoped instance API persists them and that GET /settings (the
// surviving legacy read handler) reflects them back via runtime_settings —
// proving the two endpoints agree on the same underlying KV rows.

#[cfg(test)]
mod video_transcoding_settings_tests {
    use super::*;
    use super::tests_support::{admin_auth, admin_state};
    use crate::api::settings_scoped::patch_instance_settings;
    use axum::http::HeaderMap;

    #[tokio::test]
    async fn video_fields_persist_and_round_trip() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        // PATCH the five video transcoding fields, manifest-keyed.
        let mut patch = serde_json::Map::new();
        patch.insert("media.convert.video.normalize".to_string(), serde_json::json!(false));
        patch.insert("media.convert.video.optimize".to_string(), serde_json::json!(false));
        patch.insert("media.convert.video.crf".to_string(), serde_json::json!(28));
        patch.insert("media.convert.video.av1".to_string(), serde_json::json!(true));
        patch.insert("media.convert.video.max_height".to_string(), serde_json::json!(720));
        let _ = patch_instance_settings(
            axum::extract::State(state.clone()),
            Extension(admin_auth()),
            Json(patch),
        ).await.unwrap();

        // GET (the surviving legacy handler) reflects them via runtime_settings.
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

        // First PATCH: set crf=18
        let mut patch = serde_json::Map::new();
        patch.insert("media.convert.video.crf".to_string(), serde_json::json!(18));
        let _ = patch_instance_settings(
            axum::extract::State(state.clone()), Extension(admin_auth()), Json(patch),
        ).await.unwrap();

        // Second PATCH: change only av1 — crf must stay 18
        let mut patch = serde_json::Map::new();
        patch.insert("media.convert.video.av1".to_string(), serde_json::json!(true));
        let _ = patch_instance_settings(
            axum::extract::State(state.clone()), Extension(admin_auth()), Json(patch),
        ).await.unwrap();

        let crf = sakka_db::settings::get(&state.pool, "media.convert.video.crf")
            .await.unwrap();
        assert_eq!(crf.as_deref(), Some("18"), "crf must not be overwritten by an unrelated PATCH");
    }
}
