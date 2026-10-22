//! Read/write assembly for the scoped settings API: turns the manifest plus
//! whichever store backs each setting (`Kv`, `Toml`, `SpaceColumn`,
//! `UserPref`) into one typed, scope-filtered response (`read_scope`), and
//! persists an already-`validate_patch`-checked patch back onto those same
//! stores (`apply_patch`).
//!
//! `decode` here is the read-side dual of `settings_manifest::coerce`:
//! `coerce` turns an incoming JSON value into the canonical string a store
//! persists; `decode` turns that canonical string back into a JSON value on
//! the way out. Unlike `coerce`, `decode` never fails — a value that
//! predates a later type tightening, or was written by a path that bypassed
//! validation, still has to come back over the wire rather than 500 the
//! whole scope, so undecodable data degrades to a JSON string instead of
//! being rejected. `apply_patch` carries no such leniency requirement: its
//! input is always a batch of `ValidatedEntry`s freshly produced by
//! `validate_patch` for the same scope, so violating that contract (e.g. a
//! canonical string that doesn't parse as its own declared type) is a
//! programmer error surfaced via `expect`, not data the function has to be
//! lenient toward.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::extract::{Path, State};
use axum::{Extension, Json};
use sakka_content::config::SiteConfig;

use super::ApiError;
use super::access::{can_customize_space, user_space_role};
use super::auth::AuthUser;
use super::settings_manifest::{
    MANIFEST, SettingFlag, SettingScope, SettingType, Store, ValidatedEntry, find, validate_patch,
};
use crate::serve::AppState;

/// Which settings scope to assemble a response for.
#[derive(Debug, Clone, Copy)]
pub enum ScopeRef<'a> {
    Instance,
    Space(&'a str),
    User(i64),
}

/// One scope's settings, ready to serialize as a GET response.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
pub struct ScopeSettings {
    /// Non-secret keys only, JSON-typed per the manifest. A key with no
    /// stored value (KV row missing, space column NULL, no user pref set)
    /// is simply absent from the map — never fabricated as a default or a
    /// JSON `null`.
    pub values: serde_json::Map<String, serde_json::Value>,
    /// Instance scope only: for every `Secret`-flagged key, whether a
    /// non-empty value is currently stored. The value itself never appears
    /// in `values` — this lets a settings UI render "configured" / "not
    /// configured" without ever seeing the secret.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secrets_set: Option<HashMap<String, bool>>,
}

/// Assemble the current settings for one scope.
///
/// `include_private` gates `AdminPrivate`-flagged instance keys (e.g.
/// `registration_open`) — callers must pass `true` only for an authenticated
/// admin (or dev-mode, which already treats every caller as one); anonymous
/// or non-admin callers must never see them, even as a default value
/// (returning e.g. `"registration_open": false` fingerprints the
/// deployment's auth posture for free).
pub async fn read_scope(
    state: &AppState,
    scope: ScopeRef<'_>,
    include_private: bool,
) -> Result<ScopeSettings, ApiError> {
    match scope {
        ScopeRef::Instance => read_instance(state, include_private).await,
        ScopeRef::Space(slug) => read_space(state, slug).await,
        ScopeRef::User(user_id) => read_user(state, user_id).await,
    }
}

/// Instance scope: `Kv`-stored settings from `sakka_db::settings::get_all`
/// plus the two `Toml`-stored ones from `SiteConfig::load`.
///
/// `Internal` keys (server-managed, e.g. the crawler canary secret) are
/// skipped entirely — not even their "is it set" existence is exposed.
/// `Secret` keys never populate `values`; instead every secret key gets an
/// entry in `secrets_set`, regardless of whether it currently holds a value,
/// so a settings UI has a stable set of keys to render "configured" toggles
/// for.
async fn read_instance(state: &AppState, include_private: bool) -> Result<ScopeSettings, ApiError> {
    let kv = sakka_db::settings::get_all(&state.pool).await?;
    let config = SiteConfig::load(&state.project_dir)?;

    let mut values = serde_json::Map::new();
    let mut secrets_set = HashMap::new();

    for def in MANIFEST
        .iter()
        .filter(|d| d.scope == SettingScope::Instance)
    {
        if def.has(SettingFlag::Internal) {
            continue;
        }
        if def.has(SettingFlag::Secret) {
            let present = kv.get(def.key).is_some_and(|v| !v.is_empty());
            secrets_set.insert(def.key.to_string(), present);
            continue;
        }
        if def.has(SettingFlag::AdminPrivate) && !include_private {
            continue;
        }
        let raw = match def.store {
            Store::Kv => kv.get(def.key).cloned(),
            Store::Toml => toml_field(def.key, &config),
            // `settings_manifest::stores_match_scopes` guarantees an
            // Instance-scope entry is never SpaceColumn/UserPref-backed.
            Store::SpaceColumn | Store::UserPref => None,
        };
        if let Some(raw) = raw {
            values.insert(def.key.to_string(), decode(&def.ty, &raw));
        }
    }

    Ok(ScopeSettings {
        values,
        secrets_set: Some(secrets_set),
    })
}

/// The two `Store::Toml` instance keys, read off `SiteConfig` and reduced to
/// the same canonical-string encoding every other store persists, so
/// `decode` can type them uniformly with the `Kv`-backed keys instead of
/// building `serde_json::Value`s by hand for just these two.
///
/// `pub(crate)`: also reused by `settings::export_settings` to build the
/// export's `infra` map — one place owns the key→field mapping instead of a
/// second hand-maintained copy.
pub(crate) fn toml_field(key: &str, config: &SiteConfig) -> Option<String> {
    match key {
        "base_url" => Some(config.base_url.clone()),
        "editor.tinymist_lsp" => Some(config.editor.tinymist_lsp.to_string()),
        _ => None,
    }
}

/// Space scope: the `spaces::get` row, keyed by manifest key. A `NULL`
/// column means "inherit the instance default" and is represented by the
/// key's absence from `values` (never a fabricated default).
///
/// `theme` is the one manifest key that isn't a `spaces` column: it lives in
/// `theme_assignments` under scope `space.{slug}`, resolved via
/// `spaces::resolve_space_theme` — the same helper the space settings write
/// path already reads back after a save, so the `space.{slug}` scope string
/// is only ever built in one place.
async fn read_space(state: &AppState, slug: &str) -> Result<ScopeSettings, ApiError> {
    let row = sakka_db::spaces::get(&state.pool, slug)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("space '{slug}' not found")))?;
    let theme = crate::api::spaces::resolve_space_theme(&state.pool, slug).await;

    let mut values = serde_json::Map::new();
    for def in MANIFEST.iter().filter(|d| d.scope == SettingScope::Space) {
        let raw = if def.key == "theme" {
            theme.clone()
        } else {
            space_column(def.key, &row)
        };
        if let Some(raw) = raw {
            values.insert(def.key.to_string(), decode(&def.ty, &raw));
        }
    }

    Ok(ScopeSettings {
        values,
        secrets_set: None,
    })
}

/// A space row's column value by manifest key, reduced to its canonical
/// string encoding (`None` = column is NULL = inherit). `"theme"` always
/// returns `None` here — `read_space` resolves it separately via
/// `theme_assignments`, since it isn't a `spaces` column.
fn space_column(key: &str, row: &sakka_db::spaces::SpaceRow) -> Option<String> {
    match key {
        "name" => Some(row.name.clone()),
        "description" => row.description.clone(),
        "visibility" => Some(row.visibility.as_str().to_string()),
        "default_visibility" => row.default_visibility.clone(),
        "default_license" => row.default_license.clone(),
        "layout" => row.layout.clone(),
        "sections" => row.sections_json.clone(),
        "cover" => row.cover.clone(),
        "cover_remix_id" => row.cover_remix_id.map(|n| n.to_string()),
        "cover_video" => row.cover_video.clone(),
        "card_label" => row.card_label.clone(),
        "accent_color" => row.accent_color.clone(),
        "card_source" => row.card_source.clone(),
        "card_animation" => row.card_animation.clone(),
        _ => None,
    }
}

/// User scope: `user_preferences::get_all`, filtered to manifest-declared
/// keys only. A stored key the manifest doesn't declare — e.g. a stray
/// preference written before the key was retired — is silently dropped; it
/// isn't a setting, so it isn't part of the settings API's surface.
async fn read_user(state: &AppState, user_id: i64) -> Result<ScopeSettings, ApiError> {
    let prefs = sakka_db::user_preferences::get_all(&state.pool, user_id).await?;

    let mut values = serde_json::Map::new();
    for def in MANIFEST.iter().filter(|d| d.scope == SettingScope::User) {
        if let Some(raw) = prefs.get(def.key) {
            values.insert(def.key.to_string(), decode(&def.ty, raw));
        }
    }

    Ok(ScopeSettings {
        values,
        secrets_set: None,
    })
}

/// Decode a canonical stored string back to its JSON-typed value per `ty` —
/// the read-side dual of `settings_manifest::coerce`. Never fails: stored
/// data that doesn't parse as `ty` expects (legacy data predating a type
/// tightening, or a write that bypassed validation) passes through as a
/// JSON string rather than erroring the whole scope out.
///
/// `pub(crate)`: settings imports use it to turn an exported string into
/// the JSON value a PATCH would carry before checking it.
pub(crate) fn decode(ty: &SettingType, raw: &str) -> serde_json::Value {
    match ty {
        SettingType::Bool => match raw {
            "true" => serde_json::Value::Bool(true),
            "false" => serde_json::Value::Bool(false),
            _ => serde_json::Value::String(raw.to_string()),
        },
        SettingType::UInt { .. } => raw
            .parse::<u64>()
            .map(|n| serde_json::json!(n))
            .unwrap_or_else(|_| serde_json::Value::String(raw.to_string())),
        SettingType::Int => raw
            .parse::<i64>()
            .map(|n| serde_json::json!(n))
            .unwrap_or_else(|_| serde_json::Value::String(raw.to_string())),
        SettingType::Float { .. } => raw
            .parse::<f64>()
            .ok()
            .and_then(|f| serde_json::Number::from_f64(f).map(serde_json::Value::Number))
            .unwrap_or_else(|| serde_json::Value::String(raw.to_string())),
        // Str/Enum/Json all persist as a plain string: Enum's `allowed` set
        // is a write-time constraint only (a stale value must still read
        // back rather than break the scope), and Json's canonical form IS
        // the JSON-encoded string itself, mirroring `coerce`'s treatment.
        SettingType::Str | SettingType::Enum { .. } | SettingType::Json => {
            serde_json::Value::String(raw.to_string())
        }
    }
}

// ── apply engine (PATCH write side) ─────────────────────────────────────

/// Persist an already-validated PATCH onto whichever store(s) back `scope`,
/// returning the applied keys that are `SettingFlag::RestartRequired` so the
/// caller can surface "restart needed" to the admin.
///
/// `entries` must come from `settings_manifest::validate_patch` called with
/// the *same* `scope` — this function trusts the invariants that validation
/// already established (every canonical string really does parse as its
/// declared type; `value: None` only ever occurs for a non-`Required` `Space`
/// key) rather than re-checking them.
pub async fn apply_patch(
    state: &AppState,
    scope: ScopeRef<'_>,
    entries: Vec<ValidatedEntry>,
) -> Result<Vec<&'static str>, ApiError> {
    match scope {
        ScopeRef::Instance => apply_instance(state, entries).await,
        ScopeRef::Space(slug) => apply_space(state, slug, entries).await,
        ScopeRef::User(user_id) => apply_user(state, user_id, entries).await,
    }
}

/// Instance scope: one `Kv` batch write plus an optional `Toml`
/// (`sakka.toml`) load/mutate/save — gated by the crawler cross-field rule
/// and the `site.custom_snippets` JS-filter transform, both of which need
/// `state` (a stored setting, a loaded `SiteConfig`) and so can't live in
/// the pure `validate_patch`.
async fn apply_instance(
    state: &AppState,
    mut entries: Vec<ValidatedEntry>,
) -> Result<Vec<&'static str>, ApiError> {
    check_crawler_cross_field(state, &entries).await?;

    // `site.custom_snippets`: strip JS-typed snippets when custom JS isn't
    // allowed. Ports `settings.rs`'s `update_settings` JS-filtering
    // verbatim, so a patch through the new API produces the exact stored
    // result the legacy handler did.
    if let Some(entry) = entries
        .iter_mut()
        .find(|e| e.def.key == "site.custom_snippets")
    {
        let raw = entry.value.as_deref().expect(
            "site.custom_snippets is Instance-scope: validate_patch only emits None for Space",
        );
        let parsed: Vec<serde_json::Value> = serde_json::from_str(raw)
            .map_err(|e| ApiError::bad_request(format!("invalid snippets JSON: {e}")))?;
        let config = SiteConfig::load(&state.project_dir)?;
        let filtered: Vec<&serde_json::Value> = if config.security.allow_custom_js {
            parsed.iter().collect()
        } else {
            parsed
                .iter()
                .filter(|s| s["type"].as_str() != Some("js"))
                .collect()
        };
        entry.value =
            Some(serde_json::to_string(&filtered).map_err(|e| {
                ApiError::bad_request(format!("failed to serialize snippets: {e}"))
            })?);
    }

    let mut restart_keys = Vec::new();
    let mut kv_entries: Vec<(&str, &str)> = Vec::new();
    let mut toml_entries: Vec<&ValidatedEntry> = Vec::new();
    for entry in &entries {
        if entry.def.has(SettingFlag::RestartRequired) {
            restart_keys.push(entry.def.key);
        }
        match entry.def.store {
            Store::Kv => kv_entries.push((
                entry.def.key,
                entry
                    .value
                    .as_deref()
                    .expect("Instance-scope entries are never None — null-clears is Space-only"),
            )),
            Store::Toml => toml_entries.push(entry),
            // `settings_manifest::stores_match_scopes` guarantees an
            // Instance-scope entry is never SpaceColumn/UserPref-backed.
            Store::SpaceColumn | Store::UserPref => {}
        }
    }

    if !kv_entries.is_empty() {
        sakka_db::settings::set_batch(&state.pool, &kv_entries).await?;
    }

    if !toml_entries.is_empty() {
        let mut config = SiteConfig::load(&state.project_dir)?;
        for entry in &toml_entries {
            let value = entry
                .value
                .as_deref()
                .expect("Instance-scope entries are never None — null-clears is Space-only");
            apply_toml_field(entry.def.key, value, &mut config);
        }
        config.save(&state.project_dir)?;
    }

    if entries
        .iter()
        .any(|e| e.def.key.starts_with("crawler.observation_"))
        && let Err(error) = crate::serve::crawler_observer::refresh_config(state).await
    {
        tracing::warn!(%error, "saved observation settings; retaining last known runtime configuration until refresh succeeds");
    }
    Ok(restart_keys)
}

/// Legacy `update_settings` silently dropped any `crawler.*` flag unless
/// `crawler_policy` was already `"custom"` — a control a settings UI could
/// toggle with no visible effect on save. The scoped API rejects such a
/// patch outright instead (a behavior change from the legacy endpoint): the
/// six custom enforcement flags require `crawler.policy == "custom"`, either
/// set in the same patch or already stored. Observation settings are
/// independent of the enforcement preset.
async fn check_crawler_cross_field(
    state: &AppState,
    entries: &[ValidatedEntry],
) -> Result<(), ApiError> {
    let has_other_flag = entries.iter().any(|e| {
        matches!(
            e.def.key,
            "crawler.seo_index"
                | "crawler.ai_robots"
                | "crawler.ai_403"
                | "crawler.ai_xrobots"
                | "crawler.honeypot"
                | "crawler.tarpit"
        )
    });
    if !has_other_flag {
        return Ok(());
    }
    let patch_sets_custom = entries
        .iter()
        .any(|e| e.def.key == "crawler.policy" && e.value.as_deref() == Some("custom"));
    if patch_sets_custom || sakka_db::settings::crawler_policy(&state.pool).await == "custom" {
        return Ok(());
    }
    Err(ApiError::bad_request(
        "crawler flags require crawler.policy = custom",
    ))
}

/// Apply one `Store::Toml` entry's canonical string onto a loaded
/// `SiteConfig` — the write-side dual of `toml_field`. Ports the
/// `base_url`/`editor.tinymist_lsp` mutation out of `settings.rs`'s
/// `update_settings` verbatim.
///
/// `pub(crate)`: also reused by `settings::import_settings`'s v2 path to
/// apply the export's `infra` map through the same load/mutate/save
/// semantics the scoped PATCH engine uses.
pub(crate) fn apply_toml_field(key: &str, value: &str, config: &mut SiteConfig) {
    match key {
        "base_url" => config.base_url = value.to_string(),
        "editor.tinymist_lsp" => config.editor.tinymist_lsp = value == "true",
        _ => {}
    }
}

/// Space scope: loads the `spaces` row, applies every entry onto it — except
/// `theme`, which isn't a `spaces` column and instead goes to
/// `theme_assignments` — then writes the row back in one `spaces::update`
/// call. Space settings never require a restart.
async fn apply_space(
    state: &AppState,
    slug: &str,
    entries: Vec<ValidatedEntry>,
) -> Result<Vec<&'static str>, ApiError> {
    crate::api::space_portals::check_legacy_write(
        state,
        slug,
        entries
            .iter()
            .any(|entry| matches!(entry.def.key, "layout" | "sections")),
    )
    .await?;
    let mut row = sakka_db::spaces::get(&state.pool, slug)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("space '{slug}' not found")))?;

    for entry in &entries {
        let value = &entry.value;
        match entry.def.key {
            // `theme` isn't a `spaces` column — it lives in
            // `theme_assignments` under scope `space.{slug}`, exactly like
            // `spaces.rs`'s `update_settings` handler (`resolve_space_theme`
            // is the one place both sides agree on that scope string).
            "theme" => {
                let scope = format!("space.{slug}");
                match value {
                    Some(v) => sakka_db::theme_assignments::set(&state.pool, &scope, v).await?,
                    None => {
                        sakka_db::theme_assignments::delete(&state.pool, &scope).await?;
                    }
                }
            }
            // `name`/`visibility` are non-`Option` `String` columns (`NOT
            // NULL` in the schema), so they're plain-assigned rather than
            // wrapped in `Some`. Both are `Required` in the manifest, so
            // `validate_patch` never lets `value` be `None` for either —
            // the `ok_or_else` below is a defensive backstop (belt and
            // suspenders), not the primary gate: it only fires if a `None`
            // ever reaches `apply_space` by some path other than
            // `validate_patch`.
            "name" => {
                row.name = value
                    .clone()
                    .ok_or_else(|| ApiError::bad_request("'name': null is not allowed"))?
            }
            "visibility" => {
                row.visibility = value
                    .as_deref()
                    .ok_or_else(|| ApiError::bad_request("'visibility': null is not allowed"))?
                    .parse()
                    .map_err(ApiError::bad_request)?;
            }
            "description" => row.description = value.clone(),
            "default_visibility" => row.default_visibility = value.clone(),
            "default_license" => row.default_license = value.clone(),
            "layout" => row.layout = value.clone(),
            "sections" => row.sections_json = value.clone(),
            "cover" => row.cover = value.clone(),
            "cover_remix_id" => {
                row.cover_remix_id = match value {
                    Some(v) => {
                        let rid = v.parse::<i64>().map_err(|_| {
                            ApiError::bad_request("'cover_remix_id': not a valid integer")
                        })?;
                        // 0-or-negative = clear, matching the legacy wire contract
                        // (`spaces.rs`'s `update_settings`: `rid <= 0 => None`).
                        if rid <= 0 { None } else { Some(rid) }
                    }
                    None => None,
                }
            }
            "cover_video" => row.cover_video = value.clone(),
            "card_label" => row.card_label = value.clone(),
            "accent_color" => row.accent_color = value.clone(),
            "card_source" => row.card_source = value.clone(),
            "card_animation" => row.card_animation = value.clone(),
            // Unreachable: `stores_match_scopes` plus the manifest's fixed
            // 15-key Space-scope list mean every possible `def.key` reaching
            // this loop is one of the arms above.
            _ => {}
        }
    }

    sakka_db::spaces::update(&state.pool, slug, &row).await?;
    Ok(Vec::new())
}

/// User scope: every entry's canonical string goes straight into
/// `user_preferences`. `validate_patch` never emits `value: None` for `User`
/// scope (the null-clears-an-override branch is scope-gated to `Space`), so
/// no entry is ever skipped here — the `if let Some` is a defensive read of
/// that invariant, not an expected no-op path. User settings never require
/// a restart.
async fn apply_user(
    state: &AppState,
    user_id: i64,
    entries: Vec<ValidatedEntry>,
) -> Result<Vec<&'static str>, ApiError> {
    let mut prefs = HashMap::with_capacity(entries.len());
    for entry in entries {
        if let Some(v) = entry.value {
            prefs.insert(entry.def.key.to_string(), v);
        }
    }
    sakka_db::user_preferences::set_batch(&state.pool, user_id, &prefs).await?;
    Ok(Vec::new())
}

// ── HTTP handlers (instance + user + space scope) ───────────────────────

/// A PATCH response: the freshly re-read scope (never an echo of the request
/// body — a patch can be partial, coerced, or cross-field-adjusted, so the
/// caller must see what's actually now stored) plus which of the just-applied
/// keys are `SettingFlag::RestartRequired`, so a settings UI can badge those
/// fields and toast "restart required" after save.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
pub struct PatchResponse {
    #[serde(flatten)]
    pub settings: ScopeSettings,
    pub restart_required: Vec<String>,
}

/// `GET /api/settings/instance` — Admin-gated by route policy (`policy.rs`),
/// so `include_private = true` unconditionally: every caller that reaches
/// this handler has already been proven an admin by the `enforce_policy`
/// middleware.
pub async fn get_instance_settings(
    State(state): State<Arc<AppState>>,
    Extension(_auth_user): Extension<AuthUser>,
) -> Result<Json<ScopeSettings>, ApiError> {
    Ok(Json(read_scope(&state, ScopeRef::Instance, true).await?))
}

/// Instance-settings keys that shape a running `IpReputationChecker`.
/// Changing any of these used to require a process restart even though the
/// settings UI reported "Saved" — `patch_instance_settings` rebuilds the
/// checker from the DB whenever a PATCH touches one of them, so none of the
/// thirteen carries `SettingFlag::RestartRequired` in the manifest (hot-apply
/// supersedes that flag; see `reputation_keys_are_not_restart_required`).
const REPUTATION_KEYS: &[&str] = &[
    "security.ip_reputation_enabled",
    "security.ip_reputation_threshold",
    "security.abuseipdb_key",
    "security.crowdsec_url",
    "security.crowdsec_key",
    "security.getipintel_email",
    "security.abuseipdb_daily_quota",
    "security.getipintel_minute_quota",
    "security.block_tor",
    "security.block_vpn",
    "geoip.mmdb_path",
    "geoip.blocked_countries",
    "geoip.allowed_countries",
];

/// Rebuild the `IpReputationChecker` from the current DB state and swap it
/// into `state.ip_reputation`, carrying the outgoing checker's `block_log`
/// AND its already-loaded Tor/VPN lists forward (`IpReputationChecker::
/// carry_state`), read under one momentary lock acquisition before the
/// rebuild starts. The block log keeps its counters and hourly ring across
/// the swap; the Tor/VPN lists are reused as-is (no re-fetch) as long as
/// the corresponding flag stays enabled — so tuning an unrelated key like
/// the threshold doesn't re-download the Tor exit list or the X4BNet VPN
/// list inside this request. Every write path that can touch a
/// `REPUTATION_KEYS` value calls this: the instance PATCH handler below,
/// the write-only secrets endpoints (the three provider keys are
/// `Secret`-flagged and never reach the PATCH handler — `validate_patch`
/// rejects `Secret` keys there by design, so `put_instance_secret`/
/// `delete_instance_secret` are their only write path), and settings import
/// (`settings::import_settings`).
///
/// On a settings-read failure (e.g. a transient DB error), logs a warning
/// and leaves the current checker in place instead of swapping in `None` —
/// for a firewall, keeping the last-known-good checker running beats
/// silently going dark because a read hiccuped.
///
/// The entire read -> build -> swap sequence runs under
/// `state.ip_reputation_rebuild`, held for the whole function body, so two
/// concurrent calls (e.g. two admin PATCHes landing close together) can't
/// interleave. Without this, a checker built from an OLDER database read
/// could finish its swap AFTER a checker built from a NEWER read — since
/// every caller commits its own DB write before invoking this function,
/// serializing the sequence guarantees whichever call acquires the lock
/// last reads a database that already contains every write from every call
/// ahead of it, so the live checker can never permanently lose a committed
/// setting change. The lock is scoped to this function only: it never
/// wraps `apply_patch` or the HTTP handler.
///
/// **Coalescing (`state.rebuild_requested`).** Serializing alone still
/// leaves a cancellation gap: a caller commits its DB write, then calls
/// this function, and its own future can be dropped while still queued on
/// `ip_reputation_rebuild.lock()` — a client disconnect or proxy timeout
/// cancels the in-flight request. The already-committed write is real, but
/// nothing ever rebuilds the live checker from it until some later,
/// unrelated rebuild happens to run. `rebuild_requested` closes this: every
/// caller sets it BEFORE trying to acquire the mutex (so the flag survives
/// the caller's own future being dropped), and the loop below keeps
/// rebuilding for as long as the flag is set at the top of each pass.
///
/// Two separate guarantees combine to make this safe: (1) the database
/// itself, independent of anything below — once a caller's write commits
/// (which every caller awaits, in program order, before ever calling this
/// function), that write is durably visible to every subsequent read
/// against the database, from any task, forever after; and (2) the flag's
/// `Release`/`AcqRel` ordering, which only has to guarantee the SIGNAL
/// itself is never lost or reordered away between the `store` that sets it
/// and the `swap` that later observes and consumes it. Combined: whichever
/// task's loop iteration consumes a `true` it didn't set itself is
/// guaranteed to be reacting to a caller whose write already committed
/// before that `store` ran — so that iteration's DB read, happening after
/// the `swap` in program order, sees a database that already contains
/// every such write. The write is never permanently lost, regardless of
/// whether the request that made it ever resumes. This also coalesces: N
/// requests that land while a rebuild is in flight (or while the mutex is
/// simply busy) collapse into exactly one extra rebuild once the current
/// pass finishes, not N redundant ones.
///
/// Every external caller sets `rebuild_requested` before trying to acquire
/// the mutex (the very first statement below). Inside the loop, only the
/// failure arm touches it, and only to re-assert it immediately before an
/// unconditional `break` — never inside a path the `while` re-checks — so
/// the loop still cannot spin on its own; it advances only once per
/// distinct trigger, and a persistent DB outage never causes a hot retry
/// loop here.
///
/// On a settings-read failure the loop re-stores the flag before it
/// breaks, rather than dropping it. The pass that just failed may have
/// consumed a flag set by a DIFFERENT caller's already-committed write —
/// coalescing collapses every pending caller into the same single bit, so
/// there is no way to tell, from inside the loop, whether the `true` this
/// pass consumed was only this call's own, or also covered a write this
/// pass never got to service. Treating it as the latter and re-storing is
/// the safe choice: dropping it instead would mean a transient failure
/// (a momentary `SQLITE_BUSY`, say) could silently discard whichever
/// caller's change that pass was supposed to cover — the caller's write
/// already committed and its handler already returned success, so nothing
/// would ever retry it, and it would sit unenforced until some unrelated
/// later change happened to trigger a rebuild. Re-storing costs nothing
/// when nothing was actually missed: a caller with no pending peer just
/// leaves a harmless `true` for the next trigger — of which there might
/// be none for a while, exactly the same as any other uncontended,
/// nothing-new-pending call already behaves.
pub(crate) async fn rebuild_ip_reputation(state: &AppState) {
    // Record that a rebuild covering everything committed to the DB up to
    // this point is owed — BEFORE attempting to acquire the mutex. See the
    // "Coalescing" section above for why this ordering is what closes the
    // cancellation gap.
    state.rebuild_requested.store(true, Ordering::Release);

    let _rebuild_guard = state.ip_reputation_rebuild.lock().await;

    // `swap(false, ..)` both reads and consumes the flag atomically, so a
    // request landing *during* this loop's own read-build-swap sets it
    // again and buys one more pass instead of being lost.
    while state.rebuild_requested.swap(false, Ordering::AcqRel) {
        let carried = state
            .ip_reputation
            .read()
            .await
            .as_ref()
            .map(|c| c.carry_state())
            .unwrap_or_default();
        match crate::serve::build_ip_reputation_checker_with_carried(&state.pool, carried).await {
            Ok(rebuilt) => *state.ip_reputation.write().await = rebuilt.map(Arc::new),
            Err(e) => {
                tracing::warn!(
                    "IP reputation hot-apply: settings read failed, keeping the current checker: {e}"
                );
                // This pass's consumed flag might have covered a DIFFERENT
                // caller's already-committed write, not just this call's
                // own — re-assert it before giving up so that write is
                // still owed, not silently dropped. See the doc comment
                // above for why this can never cause the loop to spin.
                state.rebuild_requested.store(true, Ordering::Release);
                break;
            }
        }
    }
}

/// `PATCH /api/settings/instance` — Admin-gated. Validates the patch against
/// the manifest, applies it, audits the write (mirroring `settings.rs`'s
/// `update_settings` handler it replaces), then returns a fresh `read_scope`
/// rather than echoing the request.
///
/// When the patch touches any `REPUTATION_KEYS` entry, also calls
/// `rebuild_ip_reputation` so the running `IpReputationChecker` picks up the
/// change. This covers every *non-secret* intel setting (master switch,
/// threshold, tor/vpn, country rules) — the three provider-key secrets hot-
/// apply through `put_instance_secret`/`delete_instance_secret` instead,
/// since they never reach this handler.
pub async fn patch_instance_settings(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(patch): Json<serde_json::Map<String, serde_json::Value>>,
) -> Result<Json<PatchResponse>, ApiError> {
    let entries = validate_patch(SettingScope::Instance, &patch).map_err(ApiError::bad_request)?;
    let touches_reputation = entries.iter().any(|e| REPUTATION_KEYS.contains(&e.def.key));
    let restart_keys = apply_patch(&state, ScopeRef::Instance, entries).await?;

    if touches_reputation {
        rebuild_ip_reputation(&state).await;
    }

    let _ = sakka_db::audit::log(
        &state.pool,
        Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::SETTINGS_UPDATE,
        None,
        None,
        None,
        None,
    )
    .await;

    let settings = read_scope(&state, ScopeRef::Instance, true).await?;
    Ok(Json(PatchResponse {
        settings,
        restart_required: restart_keys.into_iter().map(String::from).collect(),
    }))
}

/// Request body for `PUT /api/settings/instance/secrets/{key}` — one raw
/// secret value at a time. Deliberately minimal (no envelope, no batch
/// shape): secrets are write-only by construction, so there's no "read the
/// current value back to merge" flow the way a PATCH body might imply.
#[derive(Debug, serde::Deserialize)]
pub struct SecretBody {
    pub value: String,
}

/// Shared gate for both write-only secrets endpoints: `key` must exist in
/// the instance-scope manifest (else 404 — there's nothing to configure),
/// must be `Secret`-flagged (else this isn't the right endpoint — ordinary
/// keys go through `PATCH /settings/instance`, and `validate_patch` rejects
/// `Secret` keys there precisely so this is their one write path), and must
/// not also be `Internal`-flagged (server-managed secrets — today just
/// `crawler.canary_secret` — are never admin-settable through any API).
fn ensure_settable_secret(key: &str) -> Result<(), ApiError> {
    let def = find(SettingScope::Instance, key)
        .ok_or_else(|| ApiError::not_found(format!("unknown setting '{key}'")))?;
    if !def.has(SettingFlag::Secret) {
        return Err(ApiError::bad_request(format!("'{key}' is not a secret")));
    }
    if def.has(SettingFlag::Internal) {
        return Err(ApiError::bad_request(format!("'{key}' is not settable")));
    }
    Ok(())
}

/// `PUT /api/settings/instance/secrets/{key}` — Admin-gated, write-only. Sets
/// one `Secret`-flagged instance key directly via `sakka_db::settings`,
/// bypassing the generic instance PATCH entirely (see `ensure_settable_secret`).
///
/// Returns a fresh instance `ScopeSettings` so the caller sees the updated
/// `secrets_set` fingerprint — the value just written never appears in the
/// response (`read_scope` never puts `Secret`-flagged keys in `values`).
///
/// If `key` is one of the three reputation provider secrets
/// (`security.abuseipdb_key`/`crowdsec_key`/`getipintel_email` —
/// `REPUTATION_KEYS` covers all eleven, so plain membership is the right
/// test), also rebuilds the running `IpReputationChecker`: this is the
/// *only* write path those three keys ever take, since `validate_patch`
/// rejects `Secret` keys on the generic instance PATCH.
pub async fn put_instance_secret(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(key): Path<String>,
    Json(body): Json<SecretBody>,
) -> Result<Json<ScopeSettings>, ApiError> {
    ensure_settable_secret(&key)?;

    sakka_db::settings::set(&state.pool, &key, &body.value).await?;

    if REPUTATION_KEYS.contains(&key.as_str()) {
        rebuild_ip_reputation(&state).await;
    }

    let _ = sakka_db::audit::log(
        &state.pool,
        Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::SETTINGS_UPDATE,
        Some("setting"),
        Some(&key),
        None,
        None,
    )
    .await;

    Ok(Json(read_scope(&state, ScopeRef::Instance, true).await?))
}

/// `DELETE /api/settings/instance/secrets/{key}` — Admin-gated, write-only.
/// Clears one `Secret`-flagged instance key. Same existence/flag gate — and
/// the same reputation-provider-key hot-apply, see the doc comment above —
/// as `put_instance_secret`: clearing a provider credential must drop it
/// from the running checker just as reliably as setting one adds it.
/// `security.mac_config` is no longer reachable here — it moved off
/// `Secret` onto `AdminPrivate` (see `settings_manifest.rs`), so
/// `ensure_settable_secret` now rejects it here with "not a secret", the
/// same as any other non-`Secret` key; clearing it back to allow-all means
/// PATCHing `{}` through `PATCH /settings/instance` instead.
pub async fn delete_instance_secret(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(key): Path<String>,
) -> Result<Json<ScopeSettings>, ApiError> {
    ensure_settable_secret(&key)?;

    sakka_db::settings::delete(&state.pool, &key).await?;

    if REPUTATION_KEYS.contains(&key.as_str()) {
        rebuild_ip_reputation(&state).await;
    }

    let _ = sakka_db::audit::log(
        &state.pool,
        Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::SETTINGS_UPDATE,
        Some("setting"),
        Some(&key),
        None,
        None,
    )
    .await;

    Ok(Json(read_scope(&state, ScopeRef::Instance, true).await?))
}

/// `GET /api/settings/user` — Auth-gated: any authenticated caller reads
/// their own preferences, scoped by `auth_user.id` (never a path/query
/// parameter — there is no "read another user's settings" surface).
pub async fn get_user_settings(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<ScopeSettings>, ApiError> {
    Ok(Json(
        read_scope(&state, ScopeRef::User(auth_user.id), false).await?,
    ))
}

/// `PATCH /api/settings/user` — no audit entry, matching the legacy
/// `update_preferences` handler this replaces: per-user editor/appearance
/// preferences aren't an operator action worth auditing. User settings never
/// require a restart, but the response shape stays `PatchResponse` for
/// consistency with the instance endpoint.
pub async fn patch_user_settings(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(patch): Json<serde_json::Map<String, serde_json::Value>>,
) -> Result<Json<PatchResponse>, ApiError> {
    let entries = validate_patch(SettingScope::User, &patch).map_err(ApiError::bad_request)?;
    let restart_keys = apply_patch(&state, ScopeRef::User(auth_user.id), entries).await?;

    let settings = read_scope(&state, ScopeRef::User(auth_user.id), false).await?;
    Ok(Json(PatchResponse {
        settings,
        restart_required: restart_keys.into_iter().map(String::from).collect(),
    }))
}

/// `GET /api/settings/space/{space}` — SpaceAdmin-gated by route policy: a
/// system admin, or the space's own per-space space-admin. `read_scope`'s
/// `ScopeRef::Space` branch ignores `include_private` (space scope has no
/// `AdminPrivate` keys — that concept only exists for `Instance`), so `false`
/// here is simply the value that branch never reads, same as any other
/// caller of `read_scope` on a non-`Instance` scope.
pub async fn get_space_settings(
    State(state): State<Arc<AppState>>,
    Extension(_auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
) -> Result<Json<ScopeSettings>, ApiError> {
    Ok(Json(
        read_scope(&state, ScopeRef::Space(&space), false).await?,
    ))
}

/// `PATCH /api/settings/space/{space}` — SpaceAdmin-gated. Validates the
/// patch against the manifest, applies it, triggers the commit/rebuild
/// pipeline, audits the write as `audit::actions::SPACE_UPDATE` against the
/// space (mirroring `spaces.rs`'s `update_settings` handler — the legacy
/// per-space settings endpoint this one parallels, including its
/// persist-then-commit-then-rebuild ordering), then returns a fresh
/// `read_scope`. A missing space surfaces as `ApiError::not_found` straight
/// from `apply_patch` — the handler does not duplicate that check, so a bad
/// slug 404s before the commit/rebuild/audit calls ever run. Space settings
/// never require a restart, but the response shape stays `PatchResponse` for
/// consistency with the instance/user endpoints.
pub async fn patch_space_settings(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
    Json(patch): Json<serde_json::Map<String, serde_json::Value>>,
) -> Result<Json<PatchResponse>, ApiError> {
    let entries = validate_patch(SettingScope::Space, &patch).map_err(ApiError::bad_request)?;
    if entries
        .iter()
        .any(|entry| entry.def.has(SettingFlag::Presentation))
    {
        let role = user_space_role(&state, &auth_user, &space).await?;
        if !can_customize_space(&state, &auth_user, &space, role).await {
            return Err(ApiError::forbidden(
                "Space customization is disabled by the instance administrator",
            ));
        }
    }
    let restart_keys = apply_patch(&state, ScopeRef::Space(&space), entries).await?;

    // Space settings (theme, name, sections, cover, ...) shape the rendered
    // static site — persisting them to the DB alone would leave the public
    // site stale. Mirrors `spaces.rs`'s `update_settings` legacy handler:
    // commit the change, then kick a background rebuild, before auditing.
    state
        .commit_queue
        .commit(format!("Update space settings {}", space))
        .await;
    state.build_queue.build_background();

    let _ = sakka_db::audit::log(
        &state.pool,
        Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::SPACE_UPDATE,
        Some("space"),
        Some(&space),
        None,
        None,
    )
    .await;

    let settings = read_scope(&state, ScopeRef::Space(&space), false).await?;
    Ok(Json(PatchResponse {
        settings,
        restart_required: restart_keys.into_iter().map(String::from).collect(),
    }))
}

#[cfg(test)]
mod tests;

// ── HTTP handlers (instance + user + space scope) ───────────────────────
//
// Direct handler invocation (State/Extension/Json), the same pattern as
// `settings.rs`'s own handler tests — no router/HTTP layer involved, so
// these exercise the validate_patch -> apply_patch -> audit -> read_scope
// wiring the handlers add on top of the engine functions the tests above
// already cover in isolation.

#[cfg(test)]
mod http_tests;

// ── Parity gates: standing invariants across the manifest, engine, and
//    handlers ──────────────────────────────────────────────────────────
//
// Every test below pins something that must stay true forever, not just
// today: every field the legacy update-settings structs carried still has a
// manifest entry, a value written through any scope's PATCH is readable
// back through that same scope's GET, secrets never leak onto a read
// surface, and the wire shape a settings UI actually parses matches what
// the Rust types promise. A failure here means a manifest entry or a
// handler changed in a way that broke one of those invariants — treat it as
// a real regression to investigate, not a gate to loosen.
#[cfg(test)]
mod parity_gates;
