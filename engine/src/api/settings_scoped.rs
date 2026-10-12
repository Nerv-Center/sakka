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
use std::sync::atomic::Ordering;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::{Extension, Json};
use sakka_content::config::SiteConfig;

use super::settings_manifest::{
    find, validate_patch, SettingFlag, SettingScope, SettingType, Store, ValidatedEntry, MANIFEST,
};
use super::access::{can_customize_space, user_space_role};
use super::auth::AuthUser;
use super::ApiError;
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

    for def in MANIFEST.iter().filter(|d| d.scope == SettingScope::Instance) {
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

    Ok(ScopeSettings { values, secrets_set: Some(secrets_set) })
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
        let raw = if def.key == "theme" { theme.clone() } else { space_column(def.key, &row) };
        if let Some(raw) = raw {
            values.insert(def.key.to_string(), decode(&def.ty, &raw));
        }
    }

    Ok(ScopeSettings { values, secrets_set: None })
}

/// A space row's column value by manifest key, reduced to its canonical
/// string encoding (`None` = column is NULL = inherit). `"theme"` always
/// returns `None` here — `read_space` resolves it separately via
/// `theme_assignments`, since it isn't a `spaces` column.
fn space_column(key: &str, row: &sakka_db::spaces::SpaceRow) -> Option<String> {
    match key {
        "name" => Some(row.name.clone()),
        "description" => row.description.clone(),
        "visibility" => Some(row.visibility.clone()),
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

    Ok(ScopeSettings { values, secrets_set: None })
}

/// Decode a canonical stored string back to its JSON-typed value per `ty` —
/// the read-side dual of `settings_manifest::coerce`. Never fails: stored
/// data that doesn't parse as `ty` expects (legacy data predating a type
/// tightening, or a write that bypassed validation) passes through as a
/// JSON string rather than erroring the whole scope out.
fn decode(ty: &SettingType, raw: &str) -> serde_json::Value {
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
    if let Some(entry) = entries.iter_mut().find(|e| e.def.key == "site.custom_snippets") {
        let raw = entry.value.as_deref()
            .expect("site.custom_snippets is Instance-scope: validate_patch only emits None for Space");
        let parsed: Vec<serde_json::Value> = serde_json::from_str(raw)
            .map_err(|e| ApiError::bad_request(format!("invalid snippets JSON: {e}")))?;
        let config = SiteConfig::load(&state.project_dir)?;
        let filtered: Vec<&serde_json::Value> = if config.security.allow_custom_js {
            parsed.iter().collect()
        } else {
            parsed.iter().filter(|s| s["type"].as_str() != Some("js")).collect()
        };
        entry.value = Some(
            serde_json::to_string(&filtered)
                .map_err(|e| ApiError::bad_request(format!("failed to serialize snippets: {e}")))?,
        );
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
                entry.value.as_deref()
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
            let value = entry.value.as_deref()
                .expect("Instance-scope entries are never None — null-clears is Space-only");
            apply_toml_field(entry.def.key, value, &mut config);
        }
        config.save(&state.project_dir)?;
    }

    if entries.iter().any(|e| e.def.key.starts_with("crawler.observation_")) {
        if let Err(error) = crate::serve::crawler_observer::refresh_config(state).await {
            tracing::warn!(%error, "saved observation settings; retaining last known runtime configuration until refresh succeeds");
        }
    }
    Ok(restart_keys)
}

/// Legacy `update_settings` silently dropped any `crawler.*` flag unless
/// `crawler_policy` was already `"custom"` — a control a settings UI could
/// toggle with no visible effect on save. The scoped API rejects such a
/// patch outright instead (behavior change, documented in the spec's
/// validation contract): the six custom enforcement flags require
/// `crawler.policy == "custom"`, either set in the same patch or already
/// stored. Observation settings are independent of the enforcement preset.
async fn check_crawler_cross_field(state: &AppState, entries: &[ValidatedEntry]) -> Result<(), ApiError> {
    let has_other_flag = entries.iter()
        .any(|e| matches!(e.def.key, "crawler.seo_index" | "crawler.ai_robots" | "crawler.ai_403" | "crawler.ai_xrobots" | "crawler.honeypot" | "crawler.tarpit"));
    if !has_other_flag {
        return Ok(());
    }
    let patch_sets_custom = entries.iter()
        .any(|e| e.def.key == "crawler.policy" && e.value.as_deref() == Some("custom"));
    if patch_sets_custom || sakka_db::settings::crawler_policy(&state.pool).await == "custom" {
        return Ok(());
    }
    Err(ApiError::bad_request("crawler flags require crawler.policy = custom"))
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
                    None => { sakka_db::theme_assignments::delete(&state.pool, &scope).await?; }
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
            "name" => row.name = value.clone()
                .ok_or_else(|| ApiError::bad_request("'name': null is not allowed"))?,
            "visibility" => row.visibility = value.clone()
                .ok_or_else(|| ApiError::bad_request("'visibility': null is not allowed"))?,
            "description" => row.description = value.clone(),
            "default_visibility" => row.default_visibility = value.clone(),
            "default_license" => row.default_license = value.clone(),
            "layout" => row.layout = value.clone(),
            "sections" => row.sections_json = value.clone(),
            "cover" => row.cover = value.clone(),
            "cover_remix_id" => row.cover_remix_id = match value {
                Some(v) => {
                    let rid = v.parse::<i64>()
                        .map_err(|_| ApiError::bad_request("'cover_remix_id': not a valid integer"))?;
                    // 0-or-negative = clear, matching the legacy wire contract
                    // (`spaces.rs`'s `update_settings`: `rid <= 0 => None`).
                    if rid <= 0 { None } else { Some(rid) }
                }
                None => None,
            },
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
        let carried = state.ip_reputation.read().await.as_ref()
            .map(|c| c.carry_state())
            .unwrap_or_default();
        match crate::serve::build_ip_reputation_checker_with_carried(&state.pool, carried).await {
            Ok(rebuilt) => *state.ip_reputation.write().await = rebuilt.map(Arc::new),
            Err(e) => {
                tracing::warn!("IP reputation hot-apply: settings read failed, keeping the current checker: {e}");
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
        &state.pool, Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::SETTINGS_UPDATE,
        None, None, None, None,
    ).await;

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
        &state.pool, Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::SETTINGS_UPDATE,
        Some("setting"), Some(&key), None, None,
    ).await;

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
        &state.pool, Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::SETTINGS_UPDATE,
        Some("setting"), Some(&key), None, None,
    ).await;

    Ok(Json(read_scope(&state, ScopeRef::Instance, true).await?))
}

/// `GET /api/settings/user` — Auth-gated: any authenticated caller reads
/// their own preferences, scoped by `auth_user.id` (never a path/query
/// parameter — there is no "read another user's settings" surface).
pub async fn get_user_settings(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<ScopeSettings>, ApiError> {
    Ok(Json(read_scope(&state, ScopeRef::User(auth_user.id), false).await?))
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
    Ok(Json(read_scope(&state, ScopeRef::Space(&space), false).await?))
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
    if entries.iter().any(|entry| entry.def.has(SettingFlag::Presentation)) {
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
    state.commit_queue.commit(format!("Update space settings {}", space)).await;
    state.build_queue.build_background();

    let _ = sakka_db::audit::log(
        &state.pool, Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::SPACE_UPDATE,
        Some("space"), Some(&space), None, None,
    ).await;

    let settings = read_scope(&state, ScopeRef::Space(&space), false).await?;
    Ok(Json(PatchResponse {
        settings,
        restart_required: restart_keys.into_iter().map(String::from).collect(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::settings::tests_support::admin_state;
    use crate::api::settings_manifest::{find, validate_patch};

    /// Build a `Vec<ValidatedEntry>` the way a real PATCH handler would:
    /// through `validate_patch`, not by hand-constructing `ValidatedEntry`.
    fn patch_of(scope: SettingScope, pairs: &[(&str, serde_json::Value)]) -> Vec<ValidatedEntry> {
        let mut m = serde_json::Map::new();
        for (k, v) in pairs {
            m.insert((*k).to_string(), v.clone());
        }
        validate_patch(scope, &m).unwrap()
    }

    // ── instance scope ──────────────────────────────────────────────

    #[tokio::test]
    async fn instance_read_masks_secrets_and_types_values() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::settings::set(&state.pool, "security.abuseipdb_key", "sk-123").await.unwrap();
        sakka_db::settings::set(&state.pool, "site.posts_per_page", "12").await.unwrap();
        let s = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
        assert!(s.values.get("security.abuseipdb_key").is_none());
        assert_eq!(s.secrets_set.as_ref().unwrap()["security.abuseipdb_key"], true);
        assert_eq!(s.values["site.posts_per_page"], serde_json::json!(12));
    }

    #[tokio::test]
    async fn instance_read_hides_private_without_flag() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::settings::set(&state.pool, "registration_open", "true").await.unwrap();
        let s = read_scope(&state, ScopeRef::Instance, false).await.unwrap();
        assert!(s.values.get("registration_open").is_none(),
            "registration_open must be absent when include_private=false");
    }

    #[tokio::test]
    async fn instance_read_shows_private_with_flag() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::settings::set(&state.pool, "registration_open", "true").await.unwrap();
        let s = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
        assert_eq!(s.values.get("registration_open"), Some(&serde_json::json!(true)));
    }

    #[tokio::test]
    async fn instance_read_missing_kv_key_is_absent() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        // Never written — must be absent, not a fabricated default.
        let s = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
        assert!(s.values.get("site.footer_text").is_none());
    }

    #[tokio::test]
    async fn instance_read_toml_values_typed() {
        let tmp = tempfile::TempDir::new().unwrap();
        // admin_state's sakka.toml sets base_url = "http://localhost" and
        // omits [editor], so tinymist_lsp falls back to EditorConfig::default() (true).
        let state = admin_state(tmp.path()).await;
        let s = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
        assert_eq!(s.values["base_url"], serde_json::json!("http://localhost"));
        assert_eq!(s.values["editor.tinymist_lsp"], serde_json::json!(true));
    }

    #[tokio::test]
    async fn instance_read_undecodable_legacy_value_passes_through_as_string() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        // Not "true"/"false" — simulates data written before this field was a
        // typed Bool. A read must never fail on it.
        sakka_db::settings::set(&state.pool, "site.show_license_footer", "yes").await.unwrap();
        let s = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
        assert_eq!(s.values["site.show_license_footer"], serde_json::json!("yes"));
    }

    #[tokio::test]
    async fn instance_read_internal_key_never_exposed_even_with_private_flag() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::settings::set(&state.pool, "crawler.canary_secret", "topsecret").await.unwrap();
        let s = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
        assert!(s.values.get("crawler.canary_secret").is_none());
        assert!(!s.secrets_set.as_ref().unwrap().contains_key("crawler.canary_secret"),
            "Internal keys must not leak even an 'is it set' existence flag");
    }

    #[tokio::test]
    async fn instance_read_secret_present_but_empty_counts_as_unset() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::settings::set(&state.pool, "security.abuseipdb_key", "").await.unwrap();
        let s = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
        assert!(!s.secrets_set.as_ref().unwrap()["security.abuseipdb_key"]);
    }

    #[tokio::test]
    async fn instance_read_secret_never_written_is_false_not_absent() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let s = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
        let secrets_set = s.secrets_set.as_ref().unwrap();
        assert!(secrets_set.contains_key("security.crowdsec_key"), "never-written secret still gets a map entry");
        assert!(!secrets_set["security.crowdsec_key"]);
    }

    // ── space scope ─────────────────────────────────────────────────

    #[tokio::test]
    async fn space_read_not_found_returns_404() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let err = read_scope(&state, ScopeRef::Space("nope"), false).await.unwrap_err();
        assert_eq!(err.status(), axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn space_read_none_columns_absent_required_name_present() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::spaces::insert(&state.pool, &sakka_db::spaces::SpaceRow {
            slug: "blog".into(), name: "Blog".into(), description: None,
            theme: None, space_type: "blog".into(),
            layout: None, sections_json: None, cover: None,
            cover_remix_id: None,
            visibility: "public".into(), default_visibility: None,
            default_license: None, sort_order: 0, backend_name: None, git_remote: None,
            cover_video: None, card_label: None, accent_color: None,
            card_source: None, card_animation: None,
        }).await.unwrap();

        let s = read_scope(&state, ScopeRef::Space("blog"), false).await.unwrap();
        assert_eq!(s.values["name"], serde_json::json!("Blog"));
        assert_eq!(s.values["visibility"], serde_json::json!("public"));
        assert!(s.values.get("description").is_none(), "NULL column must be absent, not null");
        assert!(s.values.get("theme").is_none(), "no assignment -> theme absent");
        assert!(s.values.get("cover_remix_id").is_none());
        assert!(s.secrets_set.is_none());
    }

    #[tokio::test]
    async fn space_read_theme_from_assignment_and_typed_columns() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::spaces::insert(&state.pool, &sakka_db::spaces::SpaceRow {
            slug: "photos".into(), name: "Photos".into(), description: None,
            theme: None, space_type: "blog".into(),
            layout: None, sections_json: Some("[]".into()), cover: None,
            cover_remix_id: Some(7),
            visibility: "public".into(), default_visibility: None,
            default_license: None, sort_order: 0, backend_name: None, git_remote: None,
            cover_video: None, card_label: None, accent_color: None,
            card_source: None, card_animation: None,
        }).await.unwrap();
        sakka_db::theme_assignments::set(&state.pool, "space.photos", "dark").await.unwrap();

        let s = read_scope(&state, ScopeRef::Space("photos"), false).await.unwrap();
        assert_eq!(s.values["theme"], serde_json::json!("dark"));
        assert_eq!(s.values["cover_remix_id"], serde_json::json!(7));
        assert_eq!(s.values["sections"], serde_json::json!("[]"));
    }

    // ── user scope ──────────────────────────────────────────────────

    #[tokio::test]
    async fn user_read_returns_only_manifest_keys() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let user_id = sakka_db::users::create(
            &state.pool, "prefs-user",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        ).await.unwrap();
        sakka_db::user_preferences::set(&state.pool, user_id, "vim-mode", "true").await.unwrap();
        sakka_db::user_preferences::set(&state.pool, user_id, "junk-key", "x").await.unwrap();

        let s = read_scope(&state, ScopeRef::User(user_id), false).await.unwrap();
        assert_eq!(s.values.get("vim-mode"), Some(&serde_json::json!(true)));
        assert!(s.values.get("junk-key").is_none(), "unknown stored keys are not settings");
        assert_eq!(s.values.len(), 1);
        assert!(s.secrets_set.is_none());
    }

    #[tokio::test]
    async fn user_read_empty_when_no_prefs_set() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let user_id = sakka_db::users::create(
            &state.pool, "fresh-user",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        ).await.unwrap();
        let s = read_scope(&state, ScopeRef::User(user_id), false).await.unwrap();
        assert!(s.values.is_empty());
    }

    // ── apply engine (PATCH write side) ───────────────────────────────

    #[tokio::test]
    async fn geoip_path_round_trips() {
        // THE dead-field regression this whole sub-project exists to fix
        // (spec §4.1): a value written through the scoped PATCH API must
        // come back out through the scoped GET API.
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let entries = patch_of(SettingScope::Instance, &[("geoip.mmdb_path", serde_json::json!("/tmp/geo.mmdb"))]);
        apply_patch(&state, ScopeRef::Instance, entries).await.unwrap();

        let s = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
        assert_eq!(s.values["geoip.mmdb_path"], serde_json::json!("/tmp/geo.mmdb"));
    }

    #[tokio::test]
    async fn toml_keys_write_config_and_report_restart() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let entries = patch_of(SettingScope::Instance, &[("base_url", serde_json::json!("https://x.example"))]);
        let restart = apply_patch(&state, ScopeRef::Instance, entries).await.unwrap();
        assert_eq!(restart, vec!["base_url"]);

        let config = SiteConfig::load(&state.project_dir).unwrap();
        assert_eq!(config.base_url, "https://x.example");
    }

    /// A mixed patch must not let the `Kv` batch and the `Toml` save step on
    /// each other — each store gets exactly the keys it owns.
    #[tokio::test]
    async fn toml_and_kv_keys_in_one_patch_both_persist() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let entries = patch_of(SettingScope::Instance, &[
            ("base_url", serde_json::json!("https://mixed.example")),
            ("site.title", serde_json::json!("Mixed Patch")),
        ]);
        let restart = apply_patch(&state, ScopeRef::Instance, entries).await.unwrap();
        assert_eq!(restart, vec!["base_url"]);

        let config = SiteConfig::load(&state.project_dir).unwrap();
        assert_eq!(config.base_url, "https://mixed.example");
        assert_eq!(
            sakka_db::settings::get(&state.pool, "site.title").await.unwrap().as_deref(),
            Some("Mixed Patch"),
        );
    }

    #[tokio::test]
    async fn space_null_clears_override_and_theme_hits_assignments() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::spaces::insert(&state.pool, &sakka_db::spaces::SpaceRow {
            slug: "blog".into(), name: "Blog".into(), description: Some("Old desc".into()),
            theme: None, space_type: "blog".into(),
            layout: None, sections_json: None, cover: None,
            cover_remix_id: None,
            visibility: "public".into(), default_visibility: None,
            default_license: None, sort_order: 0, backend_name: None, git_remote: None,
            cover_video: None, card_label: None, accent_color: None,
            card_source: None, card_animation: None,
        }).await.unwrap();

        // `null` clears a plain Option<String> column back to NULL.
        let entries = patch_of(SettingScope::Space, &[("description", serde_json::Value::Null)]);
        apply_patch(&state, ScopeRef::Space("blog"), entries).await.unwrap();
        let row = sakka_db::spaces::get(&state.pool, "blog").await.unwrap().unwrap();
        assert!(row.description.is_none(), "null must clear description to NULL");

        // `theme` isn't a spaces column — a non-null value hits theme_assignments.
        let entries = patch_of(SettingScope::Space, &[("theme", serde_json::json!("plain"))]);
        apply_patch(&state, ScopeRef::Space("blog"), entries).await.unwrap();
        assert_eq!(
            sakka_db::theme_assignments::get(&state.pool, "space.blog").await.unwrap(),
            Some("plain".to_string()),
        );
        // The row's own `theme` column must stay untouched (still NULL) —
        // confirms the write really went to theme_assignments, not the row.
        let row = sakka_db::spaces::get(&state.pool, "blog").await.unwrap().unwrap();
        assert!(row.theme.is_none());

        // `theme: null` deletes the assignment row entirely.
        let entries = patch_of(SettingScope::Space, &[("theme", serde_json::Value::Null)]);
        apply_patch(&state, ScopeRef::Space("blog"), entries).await.unwrap();
        assert_eq!(
            sakka_db::theme_assignments::get(&state.pool, "space.blog").await.unwrap(),
            None,
            "null must delete the theme_assignments row",
        );
    }

    #[tokio::test]
    async fn crawler_flags_require_custom_policy() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        // A crawler.* flag with no crawler.policy in the patch, and none
        // stored yet either — rejected.
        let entries = patch_of(SettingScope::Instance, &[("crawler.seo_index", serde_json::json!(true))]);
        let err = apply_patch(&state, ScopeRef::Instance, entries).await.unwrap_err();
        assert_eq!(err.status(), axum::http::StatusCode::BAD_REQUEST);
        assert!(
            sakka_db::settings::get(&state.pool, "crawler.seo_index").await.unwrap().is_none(),
            "a rejected patch must not persist anything",
        );

        // The same flag alongside crawler.policy = "custom" in the same
        // patch is accepted.
        let entries = patch_of(SettingScope::Instance, &[
            ("crawler.seo_index", serde_json::json!(true)),
            ("crawler.policy", serde_json::json!("custom")),
        ]);
        apply_patch(&state, ScopeRef::Instance, entries).await.unwrap();
        assert_eq!(
            sakka_db::settings::get(&state.pool, "crawler.seo_index").await.unwrap().as_deref(),
            Some("true"),
        );
    }

    /// The cross-field rule's OR clause: a flag-only patch is also accepted
    /// when `crawler.policy` is already stored as `"custom"` from an earlier
    /// request, not just when the patch itself sets it.
    #[tokio::test]
    async fn crawler_flags_allowed_when_stored_policy_is_custom() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::settings::set(&state.pool, "crawler.policy", "custom").await.unwrap();

        let entries = patch_of(SettingScope::Instance, &[("crawler.tarpit", serde_json::json!(true))]);
        apply_patch(&state, ScopeRef::Instance, entries).await.unwrap();

        let s = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
        assert_eq!(s.values["crawler.tarpit"], serde_json::json!(true));
    }

    #[tokio::test]
    async fn custom_snippets_filters_js_when_disallowed() {
        // admin_state's sakka.toml has no [security] section, so
        // allow_custom_js defaults to false.
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let snippets = serde_json::json!([
            {"id": "1", "name": "CSS", "type": "css", "code": "body{}", "enabled": true, "sort_order": 0},
            {"id": "2", "name": "JS",  "type": "js",  "code": "alert(1)", "enabled": true, "sort_order": 1},
        ]).to_string();

        let entries = patch_of(SettingScope::Instance, &[("site.custom_snippets", serde_json::json!(snippets))]);
        apply_patch(&state, ScopeRef::Instance, entries).await.unwrap();

        let stored = sakka_db::settings::get(&state.pool, "site.custom_snippets").await.unwrap().unwrap();
        let parsed: Vec<serde_json::Value> = serde_json::from_str(&stored).unwrap();
        assert_eq!(parsed.len(), 1, "the js snippet must be filtered out");
        assert_eq!(parsed[0]["type"], "css");
    }

    #[tokio::test]
    async fn custom_snippets_keeps_js_when_allowed() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let mut config = SiteConfig::load(&state.project_dir).unwrap();
        config.security.allow_custom_js = true;
        config.save(&state.project_dir).unwrap();

        let snippets = serde_json::json!([
            {"id": "1", "name": "CSS", "type": "css", "code": "body{}", "enabled": true, "sort_order": 0},
            {"id": "2", "name": "JS",  "type": "js",  "code": "alert(1)", "enabled": true, "sort_order": 1},
        ]).to_string();

        let entries = patch_of(SettingScope::Instance, &[("site.custom_snippets", serde_json::json!(snippets))]);
        apply_patch(&state, ScopeRef::Instance, entries).await.unwrap();

        let stored = sakka_db::settings::get(&state.pool, "site.custom_snippets").await.unwrap().unwrap();
        let parsed: Vec<serde_json::Value> = serde_json::from_str(&stored).unwrap();
        assert_eq!(parsed.len(), 2, "js snippets are kept once allow_custom_js is true");
    }

    #[tokio::test]
    async fn space_apply_not_found_returns_404() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let entries = patch_of(SettingScope::Space, &[("description", serde_json::json!("hi"))]);
        let err = apply_patch(&state, ScopeRef::Space("nope"), entries).await.unwrap_err();
        assert_eq!(err.status(), axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn space_apply_name_and_visibility_plain_assign() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::spaces::insert(&state.pool, &sakka_db::spaces::SpaceRow {
            slug: "blog".into(), name: "Blog".into(), description: None,
            theme: None, space_type: "blog".into(),
            layout: None, sections_json: None, cover: None,
            cover_remix_id: None,
            visibility: "public".into(), default_visibility: None,
            default_license: None, sort_order: 0, backend_name: None, git_remote: None,
            cover_video: None, card_label: None, accent_color: None,
            card_source: None, card_animation: None,
        }).await.unwrap();

        let entries = patch_of(SettingScope::Space, &[
            ("name", serde_json::json!("New Name")),
            ("visibility", serde_json::json!("private")),
        ]);
        apply_patch(&state, ScopeRef::Space("blog"), entries).await.unwrap();

        let row = sakka_db::spaces::get(&state.pool, "blog").await.unwrap().unwrap();
        assert_eq!(row.name, "New Name");
        assert_eq!(row.visibility, "private");
    }

    /// `visibility`'s DB column is `NOT NULL`, and the manifest now flags it
    /// `Required` too, so in practice `validate_patch` rejects
    /// `{"visibility": null}` before `apply_space` ever runs — see
    /// `space_apply_theme_plus_visibility_null_rejects_whole_patch` for that
    /// path through the real validation layer. This test instead hand-builds
    /// a `ValidatedEntry { value: None }` (bypassing `validate_patch`
    /// entirely) to exercise `apply_space`'s own defensive check directly: a
    /// second backstop for a `None` that reaches it by some path other than
    /// `validate_patch` (belt and suspenders).
    #[tokio::test]
    async fn space_apply_visibility_null_rejected_defensively() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::spaces::insert(&state.pool, &sakka_db::spaces::SpaceRow {
            slug: "blog".into(), name: "Blog".into(), description: None,
            theme: None, space_type: "blog".into(),
            layout: None, sections_json: None, cover: None,
            cover_remix_id: None,
            visibility: "public".into(), default_visibility: None,
            default_license: None, sort_order: 0, backend_name: None, git_remote: None,
            cover_video: None, card_label: None, accent_color: None,
            card_source: None, card_animation: None,
        }).await.unwrap();

        let entries = vec![ValidatedEntry { def: find(SettingScope::Space, "visibility").unwrap(), value: None }];
        let err = apply_patch(&state, ScopeRef::Space("blog"), entries).await.unwrap_err();
        assert_eq!(err.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    /// Compound patch `{"theme": "...", "visibility": null}`: map iteration
    /// in `validate_patch` is alphabetical, so `theme` — a `SpaceColumn`
    /// entry that `apply_space` would persist to `theme_assignments`
    /// in-loop, per key, not batched — validates first and `visibility`
    /// (now `Required`) is rejected second. Confirms the whole patch is
    /// rejected at the validation layer, before `apply_space` runs at all,
    /// so the earlier-validated `theme` key never gets a chance to persist
    /// ahead of the later rejection — the partial-write window this
    /// `Required` flag closes.
    #[tokio::test]
    async fn space_apply_theme_plus_visibility_null_rejects_whole_patch() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::spaces::insert(&state.pool, &sakka_db::spaces::SpaceRow {
            slug: "blog".into(), name: "Blog".into(), description: None,
            theme: None, space_type: "blog".into(),
            layout: None, sections_json: None, cover: None,
            cover_remix_id: None,
            visibility: "public".into(), default_visibility: None,
            default_license: None, sort_order: 0, backend_name: None, git_remote: None,
            cover_video: None, card_label: None, accent_color: None,
            card_source: None, card_animation: None,
        }).await.unwrap();

        let mut m = serde_json::Map::new();
        m.insert("theme".into(), serde_json::json!("some-theme"));
        m.insert("visibility".into(), serde_json::Value::Null);
        let err = validate_patch(SettingScope::Space, &m).unwrap_err();
        assert!(err.contains("visibility"), "{err}");

        // Nothing persisted: validation rejected the whole patch before
        // apply_space (and its in-loop theme_assignments write) ever ran.
        assert_eq!(sakka_db::theme_assignments::get(&state.pool, "space.blog").await.unwrap(), None);
        let row = sakka_db::spaces::get(&state.pool, "blog").await.unwrap().unwrap();
        assert!(row.theme.is_none());
        assert_eq!(row.visibility, "public");
    }

    #[tokio::test]
    async fn space_apply_cover_remix_id_round_trips() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::spaces::insert(&state.pool, &sakka_db::spaces::SpaceRow {
            slug: "photos".into(), name: "Photos".into(), description: None,
            theme: None, space_type: "blog".into(),
            layout: None, sections_json: None, cover: None,
            cover_remix_id: None,
            visibility: "public".into(), default_visibility: None,
            default_license: None, sort_order: 0, backend_name: None, git_remote: None,
            cover_video: None, card_label: None, accent_color: None,
            card_source: None, card_animation: None,
        }).await.unwrap();

        let entries = patch_of(SettingScope::Space, &[("cover_remix_id", serde_json::json!(42))]);
        apply_patch(&state, ScopeRef::Space("photos"), entries).await.unwrap();
        let row = sakka_db::spaces::get(&state.pool, "photos").await.unwrap().unwrap();
        assert_eq!(row.cover_remix_id, Some(42));

        let entries = patch_of(SettingScope::Space, &[("cover_remix_id", serde_json::Value::Null)]);
        apply_patch(&state, ScopeRef::Space("photos"), entries).await.unwrap();
        let row = sakka_db::spaces::get(&state.pool, "photos").await.unwrap().unwrap();
        assert!(row.cover_remix_id.is_none());
    }

    #[tokio::test]
    async fn user_scope_apply_round_trips() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let user_id = sakka_db::users::create(
            &state.pool, "prefs-user",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        ).await.unwrap();

        let entries = patch_of(SettingScope::User, &[
            ("vim-mode", serde_json::json!(true)),
            ("font-size", serde_json::json!(16)),
        ]);
        let restart = apply_patch(&state, ScopeRef::User(user_id), entries).await.unwrap();
        assert!(restart.is_empty(), "user settings never require a restart");

        let s = read_scope(&state, ScopeRef::User(user_id), false).await.unwrap();
        assert_eq!(s.values["vim-mode"], serde_json::json!(true));
        assert_eq!(s.values["font-size"], serde_json::json!(16));
    }
}

// ── HTTP handlers (instance + user + space scope) ───────────────────────
//
// Direct handler invocation (State/Extension/Json), the same pattern as
// `settings.rs`'s own handler tests — no router/HTTP layer involved, so
// these exercise the validate_patch -> apply_patch -> audit -> read_scope
// wiring the handlers add on top of the engine functions the tests above
// already cover in isolation.

#[cfg(test)]
mod http_tests {
    use super::*;
    use crate::api::settings::tests_support::{admin_auth, admin_state, bearer_for};

    fn patch_body(pairs: &[(&str, serde_json::Value)]) -> serde_json::Map<String, serde_json::Value> {
        let mut m = serde_json::Map::new();
        for (k, v) in pairs {
            m.insert((*k).to_string(), v.clone());
        }
        m
    }

    // Helpers for the reputation hot-apply tests further down. `patch_instance`
    // goes through the real `patch_instance_settings` handler (not `patch_of`
    // in `mod tests` above, which only builds `ValidatedEntry`s for the
    // lower-level `apply_patch` tests) — the hot-apply trigger lives inside
    // the handler itself, so proving it fires means calling the handler.

    /// PATCH `/api/settings/instance` through the real handler, as an admin.
    async fn patch_instance(state: &Arc<AppState>, pairs: &[(&str, serde_json::Value)]) -> PatchResponse {
        patch_instance_settings(
            State(state.clone()),
            Extension(admin_auth()),
            Json(patch_body(pairs)),
        ).await.unwrap().0
    }

    /// Seed instance KV settings directly (bypassing validation) to establish
    /// a starting DB state before exercising a PATCH.
    async fn seed_settings(state: &AppState, pairs: &[(&str, &str)]) {
        for (k, v) in pairs {
            sakka_db::settings::set(&state.pool, k, v).await.unwrap();
        }
    }

    /// A non-admin caller — proves the user-scope handlers don't gate on
    /// role themselves (that's `policy.rs`'s `Auth` level's job at the
    /// middleware layer; a plain author must be able to write their own
    /// editor preferences).
    async fn author_auth(state: &AppState) -> AuthUser {
        let user_id = sakka_db::users::create(
            &state.pool, "author-user",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        ).await.unwrap();
        AuthUser { id: user_id, username: "author-user".to_string(), role: "author".to_string() }
    }

    /// `tests_support::admin_auth()` uses a fabricated id (1) that was never
    /// persisted — fine for tests that never touch `audit_log`, but
    /// `audit::log`'s `user_id` column is `REFERENCES users(id)` under
    /// `PRAGMA foreign_keys = ON`, so an audit-asserting test needs a real row
    /// or the insert FK-fails (silently swallowed by the handler's `let _ =`).
    ///
    /// `pub(super)`: `parity_gates` (a sibling test module) reuses this same
    /// fixture so its manifest-wide round-trip gate drives the real handlers
    /// with a caller identity that also satisfies the audit_log FK, instead
    /// of hand-rolling a second copy of it.
    pub(super) async fn real_admin_auth(state: &AppState) -> AuthUser {
        let user_id = sakka_db::users::create(
            &state.pool, "real-admin",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();
        AuthUser { id: user_id, username: "real-admin".to_string(), role: "admin".to_string() }
    }

    async fn real_space_admin_auth(state: &AppState, space: &str) -> AuthUser {
        let user_id = sakka_db::users::create(
            &state.pool,
            "real-space-admin",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&state.pool, user_id, space, "space-admin")
            .await
            .unwrap();
        AuthUser {
            id: user_id,
            username: "real-space-admin".to_string(),
            role: "user".to_string(),
        }
    }

    // ── instance scope ──────────────────────────────────────────────

    #[tokio::test]
    async fn patch_instance_settings_updates_value_with_no_restart() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let resp = patch_instance_settings(
            State(state),
            Extension(admin_auth()),
            Json(patch_body(&[("site.title", serde_json::json!("New"))])),
        ).await.unwrap();

        assert_eq!(resp.0.settings.values["site.title"], serde_json::json!("New"));
        assert!(resp.0.restart_required.is_empty());
    }

    /// Regression test: a freshly-initialized instance never had
    /// `site.default_visibility` set, so `SettingsSurface.vue`'s
    /// instance-scope save path always includes it as `""` (its working
    /// value seeds from the GET response as `''` and the save always
    /// includes every instance-scope field, never omitting one). Before
    /// `""` joined the Enum's `allowed` set, `coerce` rejected it and the
    /// whole PATCH 400'd on a plain, unedited save. `""` decodes back as a
    /// harmless empty string — same as any Str/Enum/Json value, and the
    /// same wire value the legacy `PUT /settings` handler already accepted
    /// and stored for this exact field.
    #[tokio::test]
    async fn fresh_instance_settings_save_with_unset_default_visibility_succeeds() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let resp = patch_instance_settings(
            State(state.clone()),
            Extension(admin_auth()),
            Json(patch_body(&[("site.default_visibility", serde_json::json!(""))])),
        ).await.unwrap();

        assert_eq!(resp.0.settings.values["site.default_visibility"], serde_json::json!(""));

        // A genuine second GET (not just the PATCH's own re-read) confirms
        // the empty value is durably stored, not merely tolerated in the
        // PATCH response.
        let read = get_instance_settings(State(state), Extension(admin_auth())).await.unwrap();
        assert_eq!(
            read.0.values["site.default_visibility"], serde_json::json!(""),
            "empty default_visibility must round-trip as a harmless empty string, not vanish or error",
        );
    }

    #[tokio::test]
    async fn patch_instance_settings_toml_key_reports_restart_required() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let resp = patch_instance_settings(
            State(state),
            Extension(admin_auth()),
            Json(patch_body(&[("base_url", serde_json::json!("https://x"))])),
        ).await.unwrap();

        assert_eq!(resp.0.restart_required, vec!["base_url".to_string()]);
        assert_eq!(resp.0.settings.values["base_url"], serde_json::json!("https://x"));
    }

    #[tokio::test]
    async fn patch_instance_settings_bad_key_rejected_with_400() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let err = patch_instance_settings(
            State(state),
            Extension(admin_auth()),
            Json(patch_body(&[("not.a.real.key", serde_json::json!("x"))])),
        ).await.unwrap_err();

        assert_eq!(err.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn patch_instance_settings_audits_the_write() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let auth_user = real_admin_auth(&state).await;
        let admin_id = auth_user.id;

        let _ = patch_instance_settings(
            State(state.clone()),
            Extension(auth_user),
            Json(patch_body(&[("site.title", serde_json::json!("Audited"))])),
        ).await.unwrap();

        let log = sakka_db::audit::list(&state.pool, 10, 0).await.unwrap();
        assert!(
            log.iter().any(|e|
                e.action == sakka_db::audit::actions::SETTINGS_UPDATE && e.user_id == Some(admin_id)
            ),
            "instance PATCH must write a settings.update audit entry for the acting admin",
        );
    }

    #[tokio::test]
    async fn get_instance_settings_includes_private_keys_and_secrets_set() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::settings::set(&state.pool, "registration_open", "true").await.unwrap();

        let resp = get_instance_settings(State(state), Extension(admin_auth())).await.unwrap();

        assert_eq!(resp.0.values.get("registration_open"), Some(&serde_json::json!(true)),
            "instance GET is Admin-gated, so include_private=true — AdminPrivate keys must show");
        assert!(resp.0.secrets_set.is_some(), "instance GET must carry the secrets-set fingerprint map");
    }

    // ── security.mac_config: phantom-defaults regression ─────────────
    //
    // Background: `security.mac_config` used to be `Secret`-flagged, so
    // EVERY read handler stripped it unconditionally — the same code path
    // that hides an API key, applied to a policy document an admin needs to
    // read back. `SecuritySettings.vue`'s `loadSettings` always received
    // `undefined` for it, `parseMacConfig(undefined)` fell back to the
    // page's hard-coded default policy, and the page rendered that default
    // over whatever was really stored. Because the same defaulted object was
    // then the save payload, saving the page clobbered the real stored
    // policy with those defaults — silent data loss, not just a stale
    // display. Moving the key to `AdminPrivate` fixes the read side without
    // opening it to anonymous/non-admin callers (see `settings.rs`'s
    // `anon_and_non_admin_do_not_see_mac_config` for that side of the fix).

    /// Proves the read side of the bug directly: seed a CUSTOM (non-default)
    /// policy straight into the KV store — simulating a site that already
    /// configured MAC — then read it back through both surfaces an admin
    /// caller actually reaches. Before the manifest reflag this failed: both
    /// reads came back without `security.mac_config` at all (stripped as a
    /// secret), never mind the custom value.
    #[tokio::test]
    async fn admin_reads_reflect_a_stored_custom_mac_config_not_defaults() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        // Deliberately non-default: neither `MacConfig::default()` nor the
        // frontend's own built-in defaults ever set a zone's `mfa` to
        // `"required"`, so this value could only appear via a real read of
        // what's actually stored.
        let custom = r#"{"roles":{"admin":{"wan":{"allowed":true,"mfa":"required"}}},"users":{}}"#;
        sakka_db::settings::set(&state.pool, "security.mac_config", custom).await.unwrap();

        // Surface 1: the legacy `GET /settings` handler's `runtime_settings`
        // — the exact field `SecuritySettings.vue`'s `loadSettings` reads.
        let headers = bearer_for(&state, "mac-config-reader", sakka_db::users::Role::Admin).await;
        let legacy = crate::api::settings::get_settings(State(state.clone()), headers).await.unwrap();
        assert_eq!(
            legacy.0.runtime_settings.get("security.mac_config").map(String::as_str),
            Some(custom),
            "an authenticated admin must read the real stored MAC policy back, not see it stripped to absent",
        );

        // Surface 2: the scoped instance GET (`AdminPrivate` + `include_private
        // = true`, the same gate `registration_open` uses).
        let scoped = get_instance_settings(State(state), Extension(admin_auth())).await.unwrap();
        assert_eq!(
            scoped.0.values.get("security.mac_config"),
            Some(&serde_json::json!(custom)),
            "the scoped instance GET must also carry the real stored MAC policy",
        );
    }

    /// Proves the write side: `PATCH /settings/instance` (the only write
    /// path left for this key, now that it's off `Secret`) must persist a
    /// valid document and reject an invalid one with the sanitized message —
    /// a genuine second GET confirms durability, not just the PATCH's own
    /// echo.
    #[tokio::test]
    async fn patch_instance_settings_mac_config_round_trips_and_rejects_invalid_json() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let custom = r#"{"roles":{"admin":{"wan":{"allowed":true,"mfa":"required"}}},"users":{}}"#;

        let resp = patch_instance_settings(
            State(state.clone()),
            Extension(admin_auth()),
            Json(patch_body(&[("security.mac_config", serde_json::json!(custom))])),
        ).await.unwrap();
        assert_eq!(resp.0.settings.values["security.mac_config"], serde_json::json!(custom));

        let read = get_instance_settings(State(state.clone()), Extension(admin_auth())).await.unwrap();
        assert_eq!(read.0.values["security.mac_config"], serde_json::json!(custom),
            "a genuine second GET must reflect the PATCHed value, not just the PATCH's own echo");

        let err = patch_instance_settings(
            State(state),
            Extension(admin_auth()),
            Json(patch_body(&[("security.mac_config", serde_json::json!("not valid json"))])),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
        assert!(err.1.contains("invalid mac_config JSON"), "{}", err.1);
    }

    // ── user scope ─────────────────────────────────────────────────

    #[tokio::test]
    async fn patch_user_settings_persists_to_that_users_prefs_as_non_admin() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let auth_user = author_auth(&state).await;
        let user_id = auth_user.id;

        let resp = patch_user_settings(
            State(state.clone()),
            Extension(auth_user),
            Json(patch_body(&[("vim-mode", serde_json::json!(true))])),
        ).await.unwrap();

        assert_eq!(resp.0.settings.values["vim-mode"], serde_json::json!(true));
        assert!(resp.0.restart_required.is_empty(), "user settings never require a restart");

        // Persisted under the caller's own id — not fabricated, not another user's row.
        let stored = sakka_db::user_preferences::get(&state.pool, user_id, "vim-mode").await.unwrap();
        assert_eq!(stored.as_deref(), Some("true"));
    }

    /// Regression test: `EditorSettingsDialog.vue`'s seven editor toggles
    /// write/read the legacy '1'/'0' strings (not JSON booleans) — before
    /// `coerce`'s Bool arm accepted that vocabulary, this exact PATCH 400'd
    /// the whole request. The values must come back unchanged (string
    /// passthrough via `decode`'s fallback arm, not canonicalized to JSON
    /// `true`/`false`) so the dialog's own `=== '1'` read-back comparison
    /// keeps working.
    #[tokio::test]
    async fn patch_user_settings_editor_dialog_legacy_1_0_vocabulary_round_trips() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let auth_user = author_auth(&state).await;

        let resp = patch_user_settings(
            State(state.clone()),
            Extension(auth_user.clone()),
            Json(patch_body(&[("word-wrap", serde_json::json!("1")), ("vim-mode", serde_json::json!("0"))])),
        ).await.unwrap();

        assert_eq!(resp.0.settings.values["word-wrap"], serde_json::json!("1"));
        assert_eq!(resp.0.settings.values["vim-mode"], serde_json::json!("0"));

        // A genuine second GET (not just the PATCH's own re-read) confirms
        // the legacy strings are durably stored, not merely tolerated in the
        // PATCH response.
        let read = get_user_settings(State(state), Extension(auth_user)).await.unwrap();
        assert_eq!(read.0.values["word-wrap"], serde_json::json!("1"));
        assert_eq!(read.0.values["vim-mode"], serde_json::json!("0"));
    }

    #[tokio::test]
    async fn patch_user_settings_bad_key_rejected_with_400() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let auth_user = author_auth(&state).await;

        // An instance-only key is unknown at User scope.
        let err = patch_user_settings(
            State(state),
            Extension(auth_user),
            Json(patch_body(&[("site.title", serde_json::json!("nope"))])),
        ).await.unwrap_err();

        assert_eq!(err.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn patch_user_settings_never_audits() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let auth_user = author_auth(&state).await;

        let _ = patch_user_settings(
            State(state.clone()),
            Extension(auth_user),
            Json(patch_body(&[("vim-mode", serde_json::json!(true))])),
        ).await.unwrap();

        let log = sakka_db::audit::list(&state.pool, 10, 0).await.unwrap();
        assert!(log.is_empty(), "user-scope PATCH must not audit — parity with today's preferences endpoint");
    }

    /// Security invariant carried over from Task 4's review: `secrets_set` is
    /// an existence-fingerprint of which secret keys are configured. It must
    /// only ever be served from the Admin-gated instance GET — never from the
    /// user scope, which any authenticated caller (not just an admin) can
    /// reach.
    #[tokio::test]
    async fn user_scope_responses_never_populate_secrets_set() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let auth_user = author_auth(&state).await;

        let get_resp = get_user_settings(State(state.clone()), Extension(auth_user.clone())).await.unwrap();
        assert!(get_resp.0.secrets_set.is_none(), "user scope GET must never carry secrets_set");

        let patch_resp = patch_user_settings(
            State(state),
            Extension(auth_user),
            Json(patch_body(&[("vim-mode", serde_json::json!(true))])),
        ).await.unwrap();
        assert!(patch_resp.0.settings.secrets_set.is_none(),
            "user scope PATCH response must never carry secrets_set");
    }

    // ── space scope ────────────────────────────────────────────────

    /// Seed a space DB row with a couple of pre-set nullable columns so a
    /// later patch has something meaningful to overwrite/clear.
    async fn seed_space(state: &AppState, slug: &str) {
        sakka_db::spaces::insert(&state.pool, &sakka_db::spaces::SpaceRow {
            slug: slug.into(), name: slug.into(), description: Some("Old desc".into()),
            theme: None, space_type: "blog".into(),
            layout: None, sections_json: None, cover: None,
            cover_remix_id: None,
            visibility: "public".into(), default_visibility: None,
            default_license: Some("CC-BY".into()), sort_order: 0, backend_name: None, git_remote: None,
            cover_video: None, card_label: None, accent_color: None,
            card_source: None, card_animation: None,
        }).await.unwrap();
    }

    /// The dead-field regression this whole sub-project exists to fix,
    /// applied to space scope: a value written through the scoped space
    /// PATCH must come back out through the scoped space GET — not just be
    /// echoed in the PATCH response. A `null` in the same patch clears a
    /// nullable column back to "inherit", which must surface as the key's
    /// absence, never a fabricated JSON `null`.
    #[tokio::test]
    async fn patch_space_settings_updates_value_and_null_clears_then_reread_confirms() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_space(&state, "blog").await;

        let resp = patch_space_settings(
            State(state.clone()),
            Extension(admin_auth()),
            Path("blog".to_string()),
            Json(patch_body(&[
                ("description", serde_json::json!("d")),
                ("default_license", serde_json::Value::Null),
            ])),
        ).await.unwrap();

        assert_eq!(resp.0.settings.values["description"], serde_json::json!("d"));
        assert!(resp.0.settings.values.get("default_license").is_none(),
            "null-cleared default_license must be absent from the response, not JSON null");
        assert!(resp.0.restart_required.is_empty(), "space settings never require a restart");

        // Re-read (not just an echo of the PATCH response) confirms persistence.
        let read = get_space_settings(State(state), Extension(admin_auth()), Path("blog".to_string()))
            .await.unwrap();
        assert_eq!(read.0.values["description"], serde_json::json!("d"));
        assert!(read.0.values.get("default_license").is_none());
    }

    #[tokio::test]
    async fn locked_space_admin_mixed_reset_is_forbidden_without_any_side_effect() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_space(&state, "blog").await;
        let auth_user = real_space_admin_auth(&state, "blog").await;
        sakka_db::settings::set(
            &state.pool,
            &sakka_db::settings::space_customization_key("blog"),
            "false",
        )
        .await
        .unwrap();

        let mut config = SiteConfig::load(&state.project_dir).unwrap();
        config.git.enabled = true;
        config.save(&state.project_dir).unwrap();

        let err = patch_space_settings(
            State(state.clone()),
            Extension(auth_user),
            Path("blog".to_string()),
            Json(patch_body(&[
                ("description", serde_json::Value::Null),
                ("visibility", serde_json::json!("private")),
            ])),
        )
        .await
        .unwrap_err();

        assert_eq!(err.status(), axum::http::StatusCode::FORBIDDEN);
        let row = sakka_db::spaces::get(&state.pool, "blog")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.description.as_deref(), Some("Old desc"));
        assert_eq!(row.visibility, "public");
        assert!(
            sakka_db::audit::list(&state.pool, 10, 0)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            !tmp.path().join(".git").exists(),
            "denied patch must not reach the commit queue"
        );
    }

    #[tokio::test]
    async fn locked_space_admin_can_write_non_presentation_settings() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_space(&state, "blog").await;
        let auth_user = real_space_admin_auth(&state, "blog").await;
        sakka_db::settings::set(
            &state.pool,
            &sakka_db::settings::space_customization_key("blog"),
            "false",
        )
        .await
        .unwrap();

        let response = patch_space_settings(
            State(state.clone()),
            Extension(auth_user),
            Path("blog".to_string()),
            Json(patch_body(&[
                ("visibility", serde_json::json!("unlisted")),
                ("default_license", serde_json::Value::Null),
            ])),
        )
        .await
        .unwrap();

        assert_eq!(
            response.0.settings.values["visibility"],
            serde_json::json!("unlisted")
        );
        assert!(response.0.settings.values.get("default_license").is_none());
    }

    #[tokio::test]
    async fn system_admin_can_customize_when_space_policy_is_locked() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_space(&state, "blog").await;
        sakka_db::settings::set(
            &state.pool,
            &sakka_db::settings::space_customization_key("blog"),
            "false",
        )
        .await
        .unwrap();

        let response = patch_space_settings(
            State(state),
            Extension(admin_auth()),
            Path("blog".to_string()),
            Json(patch_body(&[(
                "description",
                serde_json::json!("system override"),
            )])),
        )
        .await
        .unwrap();

        assert_eq!(
            response.0.settings.values["description"],
            serde_json::json!("system override"),
        );
    }

    /// The legacy per-space handler (`spaces.rs`'s `update_settings`) maps
    /// `cover_remix_id <= 0` to `None` (column NULL) — 0 is documented wire
    /// vocabulary for "clear the focal remix", and `PresentationSection.vue`
    /// sends exactly that sentinel when no remix is selected (`coverRemixId
    /// .value ?? 0`). `apply_space` must honor the same contract instead of
    /// parsing "0" and storing `Some(0)`.
    #[tokio::test]
    async fn patch_space_settings_cover_remix_id_zero_clears_like_legacy_handler() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::spaces::insert(&state.pool, &sakka_db::spaces::SpaceRow {
            slug: "blog".into(), name: "blog".into(), description: None,
            theme: None, space_type: "blog".into(),
            layout: None, sections_json: None, cover: None,
            cover_remix_id: Some(99),
            visibility: "public".into(), default_visibility: None,
            default_license: None, sort_order: 0, backend_name: None, git_remote: None,
            cover_video: None, card_label: None, accent_color: None,
            card_source: None, card_animation: None,
        }).await.unwrap();

        let resp = patch_space_settings(
            State(state.clone()),
            Extension(admin_auth()),
            Path("blog".to_string()),
            Json(patch_body(&[("cover_remix_id", serde_json::json!(0))])),
        ).await.unwrap();

        assert!(resp.0.settings.values.get("cover_remix_id").is_none(),
            "cover_remix_id: 0 must clear, not echo back Some(0)");

        // Direct row read: the column itself must be NULL, not the integer 0.
        let row = sakka_db::spaces::get(&state.pool, "blog").await.unwrap().unwrap();
        assert!(row.cover_remix_id.is_none(),
            "cover_remix_id column must be NULL after a 0 patch, matching the legacy \
             handler's `<= 0 => None` contract");

        // Genuine second GET (not just the PATCH's own re-read) confirms the
        // clear is durably stored, not merely reflected in the PATCH response.
        let read = get_space_settings(State(state), Extension(admin_auth()), Path("blog".to_string()))
            .await.unwrap();
        assert!(read.0.values.get("cover_remix_id").is_none(),
            "cleared cover_remix_id must be absent from the scoped GET, not JSON 0");
    }

    /// Space settings (theme, name, sections, cover, ...) shape the rendered
    /// static site, so a PATCH must not just persist to the DB — it has to
    /// push the change out. `state.commit_queue` and `state.build_queue` in
    /// tests are the real types (`test_app_state` wires up a genuine
    /// `sakka_git::CommitQueue` flushing against `tmp`, not a no-op double),
    /// so the commit side effect is directly observable — with one wrinkle:
    /// the queue's flush loop only actually touches git when
    /// `SiteConfig.git.enabled` is true (`sakka-git::try_commit` gates on
    /// it), and `admin_state`'s minimal `sakka.toml` fixture leaves that
    /// false by default, so this test turns it on first, the same way
    /// `custom_snippets_keeps_js_when_allowed` above flips
    /// `allow_custom_js`. With git enabled, `commit_queue` lazily `git
    /// init`s `project_dir` on its first-ever request, and `.commit(..)
    /// .await` only resolves once the queue's flush loop has actually
    /// processed that request — so seeing the repo appear after the awaited
    /// call proves the commit was really enqueued and run, not just that the
    /// line was reached.
    ///
    /// `build_queue.build_background()` is fire-and-forget (spawns a
    /// detached task, no join handle, no completion signal): this test
    /// exercises it — the call runs inline in the handler and the handler
    /// still resolves `Ok` — but does not assert its outcome, since doing so
    /// without a real content/theme fixture would mean either polling on a
    /// timer (flaky) or adding new test-only instrumentation to `BuildQueue`
    /// (out of scope for this fix).
    #[tokio::test]
    async fn patch_space_settings_enqueues_commit_and_triggers_rebuild() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_space(&state, "blog").await;

        let mut config = SiteConfig::load(&state.project_dir).unwrap();
        config.git.enabled = true;
        config.save(&state.project_dir).unwrap();

        assert!(!tmp.path().join(".git").exists(),
            "no commit has been enqueued yet — the repo must not exist before the PATCH");

        patch_space_settings(
            State(state),
            Extension(admin_auth()),
            Path("blog".to_string()),
            Json(patch_body(&[("description", serde_json::json!("triggers rebuild"))])),
        ).await.unwrap();

        assert!(tmp.path().join(".git").exists(),
            "space settings PATCH must enqueue a commit — the site otherwise silently \
             never picks up the change (commit_queue.commit(..).await only returns after \
             the queue's flush loop has actually run against project_dir)");
    }

    #[tokio::test]
    async fn get_space_settings_unknown_space_404() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let err = get_space_settings(State(state), Extension(admin_auth()), Path("nope".to_string()))
            .await.unwrap_err();
        assert_eq!(err.status(), axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn patch_space_settings_unknown_space_404() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let err = patch_space_settings(
            State(state),
            Extension(admin_auth()),
            Path("nope".to_string()),
            Json(patch_body(&[("description", serde_json::json!("x"))])),
        ).await.unwrap_err();
        assert_eq!(err.status(), axum::http::StatusCode::NOT_FOUND);
    }

    /// Parity with the legacy `PUT /spaces/{slug}/settings` handler
    /// (`spaces.rs`'s `update_settings`), which writes a `space.update` audit
    /// entry keyed to the space slug — unlike user-scope PATCH, which audits
    /// nothing at all.
    #[tokio::test]
    async fn patch_space_settings_audits_the_write_against_the_space() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_space(&state, "blog").await;
        let auth_user = real_admin_auth(&state).await;
        let admin_id = auth_user.id;

        let _ = patch_space_settings(
            State(state.clone()),
            Extension(auth_user),
            Path("blog".to_string()),
            Json(patch_body(&[("description", serde_json::json!("audited"))])),
        ).await.unwrap();

        let log = sakka_db::audit::list(&state.pool, 10, 0).await.unwrap();
        assert!(
            log.iter().any(|e|
                e.action == sakka_db::audit::actions::SPACE_UPDATE
                    && e.user_id == Some(admin_id)
                    && e.resource_type.as_deref() == Some("space")
                    && e.resource_id.as_deref() == Some("blog")
            ),
            "space PATCH must write a space.update audit entry scoped to the space slug, \
             mirroring the legacy PUT /spaces/{{slug}}/settings handler",
        );
    }

    #[tokio::test]
    async fn space_scope_responses_never_populate_secrets_set() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_space(&state, "blog").await;

        let get_resp = get_space_settings(State(state.clone()), Extension(admin_auth()), Path("blog".to_string()))
            .await.unwrap();
        assert!(get_resp.0.secrets_set.is_none(), "space scope GET must never carry secrets_set");

        let patch_resp = patch_space_settings(
            State(state),
            Extension(admin_auth()),
            Path("blog".to_string()),
            Json(patch_body(&[("description", serde_json::json!("x"))])),
        ).await.unwrap();
        assert!(patch_resp.0.settings.secrets_set.is_none(),
            "space scope PATCH response must never carry secrets_set");
    }

    // ── instance secrets (write-only) ─────────────────────────────────

    #[tokio::test]
    async fn put_instance_secret_sets_value_and_masks_it_in_response() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let resp = put_instance_secret(
            State(state.clone()),
            Extension(admin_auth()),
            Path("security.abuseipdb_key".to_string()),
            Json(SecretBody { value: "sk-super-secret".to_string() }),
        ).await.unwrap();

        assert_eq!(resp.0.secrets_set.as_ref().unwrap()["security.abuseipdb_key"], true);
        assert!(resp.0.values.get("security.abuseipdb_key").is_none(),
            "the secret value must never appear in `values`");

        let stored = sakka_db::settings::get(&state.pool, "security.abuseipdb_key").await.unwrap();
        assert_eq!(stored.as_deref(), Some("sk-super-secret"),
            "the raw KV row must equal the PUT input value exactly");
    }

    #[tokio::test]
    async fn delete_instance_secret_clears_value_and_kv_row() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::settings::set(&state.pool, "security.abuseipdb_key", "sk-to-delete").await.unwrap();

        let resp = delete_instance_secret(
            State(state.clone()),
            Extension(admin_auth()),
            Path("security.abuseipdb_key".to_string()),
        ).await.unwrap();

        assert_eq!(resp.0.secrets_set.as_ref().unwrap()["security.abuseipdb_key"], false);
        assert!(
            sakka_db::settings::get(&state.pool, "security.abuseipdb_key").await.unwrap().is_none(),
            "the KV row must be gone after DELETE",
        );
    }

    #[tokio::test]
    async fn put_instance_secret_non_secret_key_rejected_with_400() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let err = put_instance_secret(
            State(state),
            Extension(admin_auth()),
            Path("site.title".to_string()),
            Json(SecretBody { value: "nope".to_string() }),
        ).await.unwrap_err();

        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
        assert!(err.1.contains("not a secret"), "{}", err.1);
    }

    #[tokio::test]
    async fn put_instance_secret_unknown_key_404() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let err = put_instance_secret(
            State(state),
            Extension(admin_auth()),
            Path("not.a.real.key".to_string()),
            Json(SecretBody { value: "x".to_string() }),
        ).await.unwrap_err();

        assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn put_instance_secret_internal_key_rejected_with_400() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        // crawler.canary_secret is Secret + Internal: server-managed, never
        // admin-settable through any API, PUT included.
        let err = put_instance_secret(
            State(state),
            Extension(admin_auth()),
            Path("crawler.canary_secret".to_string()),
            Json(SecretBody { value: "x".to_string() }),
        ).await.unwrap_err();

        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
        assert!(err.1.contains("not settable"), "{}", err.1);
    }

    /// DELETE shares `ensure_settable_secret` with PUT — one pass over the
    /// same three key classes (non-secret, unknown, internal) confirms the
    /// gate applies uniformly rather than only being wired up for PUT.
    #[tokio::test]
    async fn delete_instance_secret_non_secret_unknown_and_internal_keys_rejected() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let err = delete_instance_secret(State(state.clone()), Extension(admin_auth()), Path("site.title".to_string()))
            .await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);

        let err = delete_instance_secret(State(state.clone()), Extension(admin_auth()), Path("not.a.real.key".to_string()))
            .await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);

        let err = delete_instance_secret(State(state), Extension(admin_auth()), Path("crawler.canary_secret".to_string()))
            .await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    /// `security.mac_config` moved off `Secret` onto `AdminPrivate` (see
    /// `settings_manifest.rs`) — it's a policy document an admin must be able
    /// to read back, not a write-only credential, so the JSON-shape check
    /// that used to run here moved into the manifest's own `validate` hook,
    /// reachable through the ordinary `PATCH /settings/instance` path
    /// instead (see `patch_instance_settings_mac_config_round_trips_and_rejects_invalid_json`
    /// below). PUT/DELETE through the secrets endpoints are no longer valid
    /// for this key at all: `ensure_settable_secret` rejects any non-`Secret`
    /// key uniformly, the same as it always has for e.g. `site.title`.
    #[tokio::test]
    async fn put_and_delete_instance_secret_reject_mac_config_as_not_a_secret() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let err = put_instance_secret(
            State(state.clone()),
            Extension(admin_auth()),
            Path("security.mac_config".to_string()),
            Json(SecretBody { value: "{}".to_string() }),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
        assert!(err.1.contains("not a secret"), "{}", err.1);

        let err = delete_instance_secret(
            State(state.clone()),
            Extension(admin_auth()),
            Path("security.mac_config".to_string()),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
        assert!(err.1.contains("not a secret"), "{}", err.1);

        assert!(
            sakka_db::settings::get(&state.pool, "security.mac_config").await.unwrap().is_none(),
            "a rejected PUT must not persist anything",
        );
    }

    /// Security invariant: walks the *entire* serialized response (not just
    /// the known `values` field) so a future field added to `ScopeSettings`
    /// that accidentally echoes request state would still be caught.
    #[tokio::test]
    async fn put_instance_secret_value_never_appears_anywhere_in_serialized_response() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let secret_value = "sk-canary-9f3a7c21-must-not-leak";

        let resp = put_instance_secret(
            State(state),
            Extension(admin_auth()),
            Path("security.abuseipdb_key".to_string()),
            Json(SecretBody { value: secret_value.to_string() }),
        ).await.unwrap();

        let serialized = serde_json::to_value(&resp.0).unwrap();
        let stringified = serde_json::to_string(&serialized).unwrap();
        assert!(!stringified.contains(secret_value),
            "the secret value must never appear anywhere in the serialized response: {stringified}");
    }

    #[tokio::test]
    async fn put_instance_secret_audits_the_write_without_leaking_the_value() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let auth_user = real_admin_auth(&state).await;
        let admin_id = auth_user.id;
        let secret_value = "sk-audit-leak-check";

        let _ = put_instance_secret(
            State(state.clone()),
            Extension(auth_user),
            Path("security.abuseipdb_key".to_string()),
            Json(SecretBody { value: secret_value.to_string() }),
        ).await.unwrap();

        let log = sakka_db::audit::list(&state.pool, 10, 0).await.unwrap();
        let entry = log.iter().find(|e|
            e.action == sakka_db::audit::actions::SETTINGS_UPDATE && e.user_id == Some(admin_id)
        );
        assert!(entry.is_some(), "PUT must write a settings.update audit entry for the acting admin");
        let entry = entry.unwrap();
        // Key names are public manifest constants, not secrets — recording
        // which key rotated improves incident attribution ("which secret
        // rotated") without disclosing the value itself.
        assert_eq!(entry.resource_type.as_deref(), Some("setting"));
        assert_eq!(entry.resource_id.as_deref(), Some("security.abuseipdb_key"));

        // Belt-and-suspenders: nothing on the row, in any field, carries the
        // secret — not just the detail/resource_id fields a narrower check
        // might think to look at.
        let row_debug = format!("{:?}", entry);
        assert!(!row_debug.contains(secret_value), "audit row must never contain the secret value: {row_debug}");
    }

    #[tokio::test]
    async fn delete_instance_secret_audits_the_write() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        sakka_db::settings::set(&state.pool, "security.abuseipdb_key", "sk-to-delete").await.unwrap();
        let auth_user = real_admin_auth(&state).await;
        let admin_id = auth_user.id;

        let _ = delete_instance_secret(
            State(state.clone()),
            Extension(auth_user),
            Path("security.abuseipdb_key".to_string()),
        ).await.unwrap();

        let log = sakka_db::audit::list(&state.pool, 10, 0).await.unwrap();
        let entry = log.iter().find(|e|
            e.action == sakka_db::audit::actions::SETTINGS_UPDATE && e.user_id == Some(admin_id)
        );
        assert!(entry.is_some(), "DELETE must write a settings.update audit entry for the acting admin");
        let entry = entry.unwrap();
        assert_eq!(entry.resource_type.as_deref(), Some("setting"));
        assert_eq!(entry.resource_id.as_deref(), Some("security.abuseipdb_key"),
            "DELETE must record which key was cleared, for incident attribution");
    }

    // ── instance scope: reputation settings hot-apply ────────────────
    //
    // Regression tests for the bug this feature fixes: `patch_instance_settings`
    // used to persist reputation/geoip settings to the DB and stop there — the
    // already-running `IpReputationChecker` never learned about the change, so
    // every intel setting (master switch, threshold, providers, tor/vpn,
    // country rules) silently required a process restart while the settings
    // UI reported "Saved".
    //
    // Most of these tests seed a provider key (`security.abuseipdb_key`)
    // rather than enabling `security.block_tor`/`security.block_vpn`:
    // constructing a Tor/VPN list from scratch (`IpReputationChecker::
    // new_with_carried` with nothing carried) performs a real, synchronous
    // network fetch (`TorExitList`/`VpnList::refresh()`), which would make
    // these tests flaky or hang without network access. A provider key
    // alone activates the checker (`has_any_protection`) with no fetch at
    // construction time — see `firewall_handler.rs`'s
    // `test_get_status_reflects_swapped_checker` for the same avoidance.
    // `hot_apply_carries_tor_list_across_swap` below is the one exception:
    // it enables `block_tor` but always carries an already-loaded list in,
    // so it only ever takes the fetch-free REUSE branch — see its own doc
    // comment.

    #[tokio::test]
    async fn instance_patch_hot_applies_reputation_settings() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_settings(&state, &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ]).await;
        *state.ip_reputation.write().await =
            crate::serve::build_ip_reputation_checker(&state.pool).await.unwrap().map(Arc::new);
        assert!(state.ip_reputation.read().await.is_some(), "precondition: checker built at 'startup'");

        // PATCH: turn the master off through the real handler.
        patch_instance(&state, &[("security.ip_reputation_enabled", serde_json::json!(false))]).await;
        assert!(state.ip_reputation.read().await.is_none(), "hot-apply must drop the checker");

        // PATCH: back on with a changed threshold.
        patch_instance(&state, &[
            ("security.ip_reputation_enabled", serde_json::json!(true)),
            ("security.ip_reputation_threshold", serde_json::json!(65)),
        ]).await;
        let checker = state.ip_reputation.read().await.clone().expect("rebuilt");
        assert_eq!(checker.threshold(), 65, "new threshold live without restart");
    }

    /// Hot-apply swaps in a brand-new checker, but must hand it the outgoing
    /// checker's `block_log` — otherwise every counter and the hourly ring
    /// would silently reset to zero each time an admin tunes a threshold.
    #[tokio::test]
    async fn hot_apply_carries_counters_across_swap() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_settings(&state, &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ]).await;
        *state.ip_reputation.write().await =
            crate::serve::build_ip_reputation_checker(&state.pool).await.unwrap().map(Arc::new);
        let before = state.ip_reputation.read().await.clone().expect("checker built");
        before.block_log.record_block_at(
            "203.0.113.9".parse().unwrap(),
            sakka_security::ip_reputation::BlockReason::TorExit,
            None,
            1_700_000_000,
        );

        patch_instance(&state, &[("security.ip_reputation_threshold", serde_json::json!(50))]).await;

        let after = state.ip_reputation.read().await.clone().expect("rebuilt");
        assert!(!Arc::ptr_eq(&before, &after), "hot-apply must swap in a genuinely new checker, not a no-op");
        assert!(Arc::ptr_eq(&before.block_log, &after.block_log), "the block log itself must carry over, not just its current counts");
        assert_eq!(after.block_log.counters().tor, 1, "counters must survive the swap");
        assert!(!after.block_log.hourly_blocks().is_empty(), "hourly ring must survive the swap");
    }

    /// Hot-apply must also carry the outgoing checker's Tor exit list
    /// forward when `security.block_tor` stays enabled — otherwise an
    /// unrelated settings change (bumping the threshold) would force a
    /// synchronous re-fetch of `check.torproject.org` inside this PATCH.
    ///
    /// Seeds the precondition through `IpReputationChecker::new_with_carried`
    /// with an already-loaded (never `.refresh()`d) Tor list carried in —
    /// which takes the REUSE branch, not the fetch branch — so this test
    /// never touches the network, same as why every other reputation
    /// hot-apply test in this file avoids `block_tor`/`block_vpn` with a
    /// from-scratch build in favor of a provider key.
    ///
    /// Also asserts `!Arc::ptr_eq(before, after)`: without it, a rebuild
    /// that silently no-op'd — e.g. took the settings-read-failure branch
    /// and kept the OLD checker instead of installing a new one — would
    /// still pass the Tor-list assertion below, since the old checker
    /// trivially carries its own list forward unchanged. Requiring BOTH "a
    /// genuinely new checker was installed" AND "it has the same list
    /// allocation" is what actually proves a real rebuild reused the list,
    /// rather than nothing happening at all.
    #[tokio::test]
    async fn hot_apply_carries_tor_list_across_swap() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_settings(&state, &[
            ("security.ip_reputation_enabled", "true"),
            ("security.block_tor", "true"),
        ]).await;

        let seed_list = Arc::new(sakka_security::ip_reputation::TorExitList::new());
        let config = sakka_security::ip_reputation::IpReputationConfig {
            enabled: true,
            block_tor: true,
            ..Default::default()
        };
        let carried = sakka_security::ip_reputation::CarriedState {
            tor_list: Some(seed_list.clone()),
            ..Default::default()
        };
        let seeded = sakka_security::ip_reputation::IpReputationChecker::new_with_carried(&config, carried)
            .expect("tor blocking alone activates the checker");
        let before = Arc::new(seeded);
        *state.ip_reputation.write().await = Some(before.clone());

        patch_instance(&state, &[("security.ip_reputation_threshold", serde_json::json!(50))]).await;

        let after = state.ip_reputation.read().await.clone().expect("rebuilt");
        assert!(!Arc::ptr_eq(&before, &after),
            "hot-apply must install a genuinely new checker, not silently no-op and keep the old one");
        let after_carried = after.carry_state();
        assert!(
            Arc::ptr_eq(&seed_list, after_carried.tor_list.as_ref().unwrap()),
            "an unrelated settings PATCH must reuse the outgoing checker's Tor list, not re-fetch it"
        );
    }

    /// Mirrors `hot_apply_carries_tor_list_across_swap` above for
    /// `security.block_vpn` — the carry pipeline is list-agnostic
    /// (`CarriedState` carries `tor_list` and `vpn_list` identically, and
    /// `IpReputationChecker::new_with_carried` applies the same
    /// reuse-while-enabled rule to both), so the same proof applies to the
    /// VPN list: an unrelated settings change must not force a synchronous
    /// re-fetch of the X4BNet VPN list.
    ///
    /// Same network-free construction as the Tor test: an already-loaded
    /// (never `.refresh()`d) VPN list is carried in via
    /// `IpReputationChecker::new_with_carried`, which takes the REUSE
    /// branch, not the fetch branch.
    ///
    /// Also asserts `!Arc::ptr_eq(before, after)` for the same reason as
    /// the Tor test above: without it, a rebuild that silently no-op'd
    /// (e.g. the settings-read-failure branch keeping the OLD checker)
    /// would still pass the VPN-list assertion below, since the old
    /// checker trivially carries its own list forward unchanged.
    #[tokio::test]
    async fn hot_apply_carries_vpn_list_across_swap() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_settings(&state, &[
            ("security.ip_reputation_enabled", "true"),
            ("security.block_vpn", "true"),
        ]).await;

        let seed_list = Arc::new(sakka_security::ip_reputation::VpnList::new());
        let config = sakka_security::ip_reputation::IpReputationConfig {
            enabled: true,
            block_vpn: true,
            ..Default::default()
        };
        let carried = sakka_security::ip_reputation::CarriedState {
            vpn_list: Some(seed_list.clone()),
            ..Default::default()
        };
        let seeded = sakka_security::ip_reputation::IpReputationChecker::new_with_carried(&config, carried)
            .expect("vpn blocking alone activates the checker");
        let before = Arc::new(seeded);
        *state.ip_reputation.write().await = Some(before.clone());

        patch_instance(&state, &[("security.ip_reputation_threshold", serde_json::json!(50))]).await;

        let after = state.ip_reputation.read().await.clone().expect("rebuilt");
        assert!(!Arc::ptr_eq(&before, &after),
            "hot-apply must install a genuinely new checker, not silently no-op and keep the old one");
        let after_carried = after.carry_state();
        assert!(
            Arc::ptr_eq(&seed_list, after_carried.vpn_list.as_ref().unwrap()),
            "an unrelated settings PATCH must reuse the outgoing checker's VPN list, not re-fetch it"
        );
    }

    /// The DDoS case at the config level: PATCHing `geoip.blocked_countries`
    /// must reach the rebuilt config even with no MMDB configured. `GeoIpDb`
    /// enforcement given a config is `sakka-security`'s own concern (covered
    /// by its geoip tests); this only proves hot-apply's rebuild reads the
    /// freshly-patched value rather than whatever config the stale checker
    /// was built from — so no MMDB fixture is needed here.
    #[tokio::test]
    async fn hot_apply_applies_blocked_countries_config() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_settings(&state, &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ]).await;
        *state.ip_reputation.write().await =
            crate::serve::build_ip_reputation_checker(&state.pool).await.unwrap().map(Arc::new);
        let before = state.ip_reputation.read().await.clone().expect("checker built");

        patch_instance(&state, &[("geoip.blocked_countries", serde_json::json!("CN,RU"))]).await;

        let after = state.ip_reputation.read().await.clone().expect("still enabled via the provider key");
        assert!(!Arc::ptr_eq(&before, &after), "a blocked-countries change must trigger a rebuild too");

        let config = crate::serve::build_ip_reputation_config(&state.pool).await
            .unwrap()
            .expect("master switch is still on");
        assert_eq!(config.geoip_blocked_countries, vec!["CN".to_string(), "RU".to_string()]);
        assert!(config.geoip_path.is_none(), "no MMDB fixture needed for this test");
    }

    /// A provider call allowance is only useful if changing it takes effect
    /// on the plan the admin is actually on — an operator who upgrades
    /// their AbuseIPDB tier and then has to restart the server to stop
    /// being throttled to the free rate would reasonably call that broken.
    #[tokio::test]
    async fn hot_apply_applies_provider_call_quotas() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_settings(&state, &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ]).await;
        *state.ip_reputation.write().await =
            crate::serve::build_ip_reputation_checker(&state.pool).await.unwrap().map(Arc::new);
        let before = state.ip_reputation.read().await.clone().expect("checker built");

        patch_instance(&state, &[
            ("security.abuseipdb_daily_quota", serde_json::json!(50_000)),
            ("security.getipintel_minute_quota", serde_json::json!(500)),
        ]).await;

        let after = state.ip_reputation.read().await.clone().expect("still enabled via the provider key");
        assert!(!Arc::ptr_eq(&before, &after), "a quota change must trigger a rebuild");

        let config = crate::serve::build_ip_reputation_config(&state.pool).await
            .unwrap()
            .expect("master switch is still on");
        assert_eq!(config.abuseipdb_daily_quota, Some(50_000));
        assert_eq!(config.getipintel_minute_quota, Some(500));
    }

    /// Negative case: a PATCH that touches no `REPUTATION_KEYS` entry must
    /// not rebuild the checker at all — proving the trigger is scoped to
    /// exactly those keys, not "any instance PATCH".
    #[tokio::test]
    async fn patch_instance_settings_unrelated_key_does_not_touch_checker() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_settings(&state, &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ]).await;
        *state.ip_reputation.write().await =
            crate::serve::build_ip_reputation_checker(&state.pool).await.unwrap().map(Arc::new);
        let before = state.ip_reputation.read().await.clone().expect("checker built");

        patch_instance(&state, &[("site.title", serde_json::json!("Unrelated"))]).await;

        let after = state.ip_reputation.read().await.clone().expect("still present");
        assert!(Arc::ptr_eq(&before, &after), "a non-reputation key must not trigger a rebuild");
    }

    /// Hot-apply supersedes `SettingFlag::RestartRequired` for all eleven
    /// reputation/geoip keys — a restart flag next to a live hot-apply
    /// trigger would be a stale, misleading UI badge.
    #[test]
    fn reputation_keys_are_not_restart_required() {
        for key in REPUTATION_KEYS {
            let def = find(SettingScope::Instance, key)
                .unwrap_or_else(|| panic!("unknown manifest key '{key}'"));
            assert!(
                !def.has(SettingFlag::RestartRequired),
                "'{key}' is hot-applied now — must not also be RestartRequired",
            );
        }
    }

    /// The three reputation provider secrets
    /// (`security.abuseipdb_key`/`crowdsec_key`/`getipintel_email`) are
    /// `Secret`-flagged, so they never reach `patch_instance_settings` —
    /// `validate_patch` 400s a `Secret` key on the generic instance PATCH by
    /// design. Their only write path is `put_instance_secret`/
    /// `delete_instance_secret`, so hot-apply has to live there too, or
    /// rotating/clearing a provider credential silently requires a restart —
    /// the exact bug this feature exists to close, through a door the PATCH
    /// trigger alone can't reach.
    #[tokio::test]
    async fn put_and_delete_instance_secret_hot_apply_reputation_provider_keys() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_settings(&state, &[("security.ip_reputation_enabled", "true")]).await;
        // Master switch on but nothing configured yet -> no checker.
        *state.ip_reputation.write().await =
            crate::serve::build_ip_reputation_checker(&state.pool).await.unwrap().map(Arc::new);
        assert!(state.ip_reputation.read().await.is_none(), "precondition: enabled but unconfigured");

        put_instance_secret(
            State(state.clone()),
            Extension(admin_auth()),
            Path("security.abuseipdb_key".to_string()),
            Json(SecretBody { value: "test-key".to_string() }),
        ).await.unwrap();
        assert!(state.ip_reputation.read().await.is_some(), "PUTting the only provider key must hot-apply a checker");

        delete_instance_secret(
            State(state.clone()),
            Extension(admin_auth()),
            Path("security.abuseipdb_key".to_string()),
        ).await.unwrap();
        assert!(state.ip_reputation.read().await.is_none(), "DELETEing the only provider key must drop the checker again");
    }

    /// A settings-read failure during a hot-apply rebuild must never be
    /// mistaken for "the admin turned it off" — that would silently take
    /// the firewall offline while the triggering write still reports
    /// success. Closing the pool makes every subsequent query return an
    /// error (`sqlx::Error::PoolClosed`), the minimal way to force a real
    /// read failure against the in-memory sqlite test DB without touching
    /// any production code path.
    #[tokio::test]
    async fn rebuild_keeps_the_old_checker_on_a_settings_read_failure() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_settings(&state, &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ]).await;
        *state.ip_reputation.write().await =
            crate::serve::build_ip_reputation_checker(&state.pool).await.unwrap().map(Arc::new);
        let before = state.ip_reputation.read().await.clone().expect("checker built");

        state.pool.close().await;

        rebuild_ip_reputation(&state).await;

        let after = state.ip_reputation.read().await.clone()
            .expect("a settings-read failure must not drop the checker to None");
        assert!(
            Arc::ptr_eq(&before, &after),
            "a settings-read failure during rebuild must keep the exact old checker, not rebuild or drop it",
        );
    }

    /// A settings-read failure must leave `rebuild_requested` set, not
    /// consume it silently. The pass that just failed may have been
    /// servicing a DIFFERENT caller's already-committed write (coalescing
    /// collapses every pending caller into the same bit, so there is no
    /// way to tell whose `true` this was) — dropping the flag here would
    /// let that write sit committed-but-unenforced until some unrelated
    /// later rebuild happened to run, the exact "saved but not enforced"
    /// class this whole flag exists to close. Same failure injection as
    /// `rebuild_keeps_the_old_checker_on_a_settings_read_failure` above
    /// (`state.pool.close()`), checking the flag instead of the checker
    /// identity. Covers the failure path; `rebuild_ip_reputation_settles_the_flag_after_completing`
    /// below covers the success path — the two assert opposite flag states
    /// on purpose, for different scenarios, and do not conflict.
    #[tokio::test]
    async fn rebuild_ip_reputation_leaves_the_flag_set_on_a_settings_read_failure() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_settings(&state, &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ]).await;
        *state.ip_reputation.write().await =
            crate::serve::build_ip_reputation_checker(&state.pool).await.unwrap().map(Arc::new);

        state.pool.close().await;

        rebuild_ip_reputation(&state).await;

        assert!(
            state.rebuild_requested.load(std::sync::atomic::Ordering::Acquire),
            "a settings-read failure must leave the flag set — a write it may have been \
             covering is still owed, and dropping the flag here would silently lose it"
        );
    }

    /// `rebuild_ip_reputation` must serialize its entire read -> build ->
    /// swap sequence behind `state.ip_reputation_rebuild`, so two concurrent
    /// rebuilds (e.g. two admin PATCHes landing close together) can't
    /// interleave — otherwise a checker built from an OLDER database read
    /// could finish its swap AFTER one built from a NEWER read, permanently
    /// discarding whichever setting committed in between.
    ///
    /// Proves mutual exclusion directly and deterministically, not via a
    /// sleep-and-hope race: the test itself takes the rebuild mutex, then
    /// spawns a concurrent `rebuild_ip_reputation` call and asserts — via a
    /// bounded `timeout`, which can only elapse or succeed, never flake —
    /// that the call has NOT completed while the mutex is held. Because the
    /// mutex is exclusive, that assertion cannot spuriously pass: the
    /// spawned call literally cannot reach its swap until the guard is
    /// dropped, regardless of scheduling speed. Releasing the guard and then
    /// awaiting the same call with a generous timeout proves the lock is
    /// correctly released afterward (no deadlock) and the rebuild completes.
    ///
    /// `flavor = "multi_thread"` lets the spawned call actually run
    /// concurrently on another worker thread, matching how two real admin
    /// requests would race, rather than only interleaving cooperatively on
    /// one thread.
    #[tokio::test(flavor = "multi_thread")]
    async fn rebuild_ip_reputation_serializes_concurrent_calls() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_settings(&state, &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ]).await;

        // Simulate "a rebuild is already in flight" by holding the
        // serialization mutex ourselves, from the test task.
        let guard = state.ip_reputation_rebuild.lock().await;

        let state2 = state.clone();
        let mut handle = tokio::spawn(async move {
            rebuild_ip_reputation(&state2).await;
        });

        // Bounded wait, not a poll-and-hope race: as long as `guard` is
        // held, the spawned rebuild cannot acquire the mutex, so this can
        // never spuriously observe completion — it only ever times out,
        // deterministically, for as long as the guard lives.
        let still_blocked = tokio::time::timeout(std::time::Duration::from_millis(200), &mut handle).await;
        assert!(still_blocked.is_err(),
            "a concurrent rebuild must not complete while another rebuild holds the serialization mutex");

        drop(guard);

        let completed = tokio::time::timeout(std::time::Duration::from_secs(5), handle).await
            .expect("rebuild must complete promptly once the mutex is released");
        completed.expect("rebuild task must not panic");

        assert!(state.ip_reputation.read().await.is_some(),
            "the blocked rebuild must still have run to completion once unblocked");
    }

    /// The bug `state.rebuild_requested` exists to close: a caller commits
    /// its DB write, then calls `rebuild_ip_reputation`, and its own future
    /// is dropped while still queued on `ip_reputation_rebuild` — a client
    /// disconnect or reverse-proxy timeout cancelling the in-flight
    /// request. Before this flag existed, that committed write just sat in
    /// the DB, unreflected in the live checker, until some later,
    /// unrelated rebuild happened to run.
    ///
    /// Deterministic, not timing-based. The cancelled call's
    /// `store(true, Release)` happens in its own task before it ever tries
    /// to acquire the mutex (plain program order), so by the time this test
    /// confirms — via the same bounded-`timeout` technique as the test
    /// above — that the call is genuinely queued (not completed), the flag
    /// is already set. The test holds `guard` throughout, so the queued
    /// call cannot possibly make progress and complete on its own; only
    /// then does the test `abort()` it, dropping its future while it's
    /// still parked in the mutex's wait queue — literally the scenario
    /// being guarded against — and `.await`s the aborted handle to prove
    /// the drop has fully run (and really was a cancellation, not a
    /// completion) before proceeding. Because nothing consumed the flag in
    /// the meantime (the guard was never released while the cancelled call
    /// was alive), it survives the drop, so the next caller to reach the
    /// mutex — here, a plain direct call standing in for whichever request
    /// gets there next, possibly much later — still performs one more pass
    /// and picks up the cancelled call's already-committed change.
    #[tokio::test(flavor = "multi_thread")]
    async fn rebuild_ip_reputation_applies_change_from_a_request_cancelled_while_queued() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_settings(&state, &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
            ("security.ip_reputation_threshold", "10"),
        ]).await;
        *state.ip_reputation.write().await =
            crate::serve::build_ip_reputation_checker(&state.pool).await.unwrap().map(Arc::new);
        assert_eq!(state.ip_reputation.read().await.as_ref().unwrap().threshold(), 10, "precondition");

        // Simulate "a rebuild is already in flight" exactly like the
        // serialization test above.
        let guard = state.ip_reputation_rebuild.lock().await;

        // The DB write a real PATCH handler would already have committed
        // before calling `rebuild_ip_reputation` — the precondition the
        // whole design leans on.
        sakka_db::settings::set(&state.pool, "security.ip_reputation_threshold", "42").await.unwrap();

        let state2 = state.clone();
        let mut handle = tokio::spawn(async move {
            rebuild_ip_reputation(&state2).await;
        });

        // Confirm it's genuinely queued on the mutex, not completed, before
        // cancelling it.
        let still_blocked = tokio::time::timeout(std::time::Duration::from_millis(200), &mut handle).await;
        assert!(still_blocked.is_err(), "precondition: the call must be queued on the mutex, not completed");

        // Cancel it — stands in for the client disconnecting / the proxy
        // timing out while this request was still waiting for the mutex.
        handle.abort();
        let aborted = handle.await;
        assert!(
            aborted.is_err_and(|e| e.is_cancelled()),
            "the spawned call must have actually been cancelled, not completed, for this test to prove anything"
        );

        drop(guard);

        // Whichever task reaches the mutex next still owes one more pass —
        // stand in for that with a fresh, ordinary call.
        rebuild_ip_reputation(&state).await;

        let checker = state.ip_reputation.read().await.clone().expect("still enabled");
        assert_eq!(checker.threshold(), 42,
            "a request cancelled while queued on the mutex must not lose its already-committed DB write");
    }

    /// If the flag were ever left set after a rebuild pass consumed it —
    /// say, a bug that stored instead of swapping, or consumed it in the
    /// wrong order relative to the DB read — every subsequent call would
    /// perform an extra redundant pass forever, and (worse) a caller could
    /// spin hot against a failing DB. Proves the loop actually settles:
    /// once a call's own pass completes, the flag it set is gone, not
    /// stuck true.
    #[tokio::test]
    async fn rebuild_ip_reputation_settles_the_flag_after_completing() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        seed_settings(&state, &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ]).await;

        rebuild_ip_reputation(&state).await;
        assert!(
            !state.rebuild_requested.load(std::sync::atomic::Ordering::Acquire),
            "the flag must be fully drained once the rebuild it triggered has completed"
        );

        // A second, ordinary call still owes its OWN pass (every caller's
        // own `store` guarantees at least one), even though nothing changed
        // and the first call's flag was already drained — and must settle
        // again afterward rather than leaving anything pending.
        let before = state.ip_reputation.read().await.clone().expect("checker built");
        rebuild_ip_reputation(&state).await;
        let after = state.ip_reputation.read().await.clone().expect("still enabled");
        assert!(!Arc::ptr_eq(&before, &after),
            "a caller's own store must still trigger its own pass even with nothing new pending");
        assert!(
            !state.rebuild_requested.load(std::sync::atomic::Ordering::Acquire),
            "the flag must settle back to false after this call's own pass too, not stay stuck true"
        );
    }
}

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
mod parity_gates {
    use super::*;
    use crate::api::settings::tests_support::admin_state;

    // ── every legacy instance field has a manifest entry ────────────────

    /// Frozen copy of `UpdateSettings`' serde field names at the moment its
    /// fields moved into the settings manifest. If a field existed on the
    /// legacy struct, the manifest must carry it forever — dropping one
    /// here would silently un-migrate a setting no admin could then change.
    const LEGACY_UPDATE_SETTINGS_FIELDS: &[&str] = &[
        "title","description","default_theme","posts_per_page","locale","date_format",
        "default_license","default_visibility","base_url","editor_tinymist_lsp",
        "registration_open","default_role","invite_ttl_hours","admin_bar_style",
        "show_license_footer","show_license_badge","homepage_theme","custom_snippets",
        "nav_links","footer_text","logo_url","logo_position","logo_size","show_title",
        "crawler_policy","crawler_seo_index","crawler_ai_robots","crawler_ai_403",
        "crawler_ai_xrobots","crawler_honeypot","crawler_tarpit",
        "ip_reputation_enabled","ip_reputation_threshold","abuseipdb_key","crowdsec_url",
        "crowdsec_key","block_tor","block_vpn","getipintel_email","geoip_path",
        "geoip_blocked_countries","geoip_allowed_countries","mac_config",
        "media_convert_webp","media_convert_avif","media_convert_jxl","media_convert_quality",
        "media_convert_video_thumbnails","media_convert_video_normalize",
        "media_convert_video_optimize","media_convert_video_crf","media_convert_video_av1",
        "media_convert_video_max_height",
    ];

    #[test]
    fn every_legacy_field_has_a_manifest_entry() {
        for legacy in LEGACY_UPDATE_SETTINGS_FIELDS {
            assert!(
                MANIFEST.iter().any(|d| d.scope == SettingScope::Instance && d.legacy_field == Some(*legacy)),
                "legacy UpdateSettings field '{legacy}' has no Instance-scope manifest entry",
            );
        }
    }

    // ── every legacy space field has a manifest entry ───────────────────

    /// Frozen copy of the legacy per-space settings update's serde field
    /// names, at the moment they moved into the settings manifest under
    /// `SettingScope::Space`.
    const LEGACY_SPACE_UPDATE_FIELDS: &[&str] = &[
        "name","description","visibility","theme","default_visibility","default_license",
        "layout","sections","cover","cover_remix_id","cover_video","card_label",
        "accent_color","card_source","card_animation",
    ];

    #[test]
    fn every_legacy_space_field_has_a_manifest_entry() {
        for legacy in LEGACY_SPACE_UPDATE_FIELDS {
            assert!(
                MANIFEST.iter().any(|d| d.scope == SettingScope::Space && d.legacy_field == Some(*legacy)),
                "legacy space settings field '{legacy}' has no Space-scope manifest entry",
            );
        }
    }

    // ── every writable key round-trips through its scope ────────────────

    /// Every non-`Secret`, non-`Internal` manifest key, in every scope, must
    /// round-trip through its own scope's PATCH → GET: a value that can be
    /// written but never read back is a dead field, which is exactly the
    /// failure mode a manifest-driven settings API exists to make
    /// unrepresentable. One shared `AppState`; the space is seeded once and
    /// every space key is patched onto it in a single call, the way a real
    /// settings form would submit.
    ///
    /// Drives the real `patch_*_settings`/`get_*_settings` axum handlers —
    /// the same calling pattern `http_tests` above uses — rather than
    /// calling `validate_patch` + `apply_patch` + `read_scope` directly.
    /// `mod tests` already covers those engine functions in isolation; this
    /// manifest-wide sweep also has to catch a break in the handler wiring
    /// itself (validate → apply → audit → commit/build → fresh read) that a
    /// handful of hand-picked `http_tests` cases might not happen to exercise
    /// for every one of the manifest's keys.
    #[tokio::test]
    async fn every_writable_key_round_trips_through_its_scope() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        sakka_db::spaces::insert(&state.pool, &sakka_db::spaces::SpaceRow {
            slug: "parity-space".into(), name: "Parity Space".into(), description: None,
            theme: None, space_type: "blog".into(),
            layout: None, sections_json: None, cover: None,
            cover_remix_id: None,
            visibility: "public".into(), default_visibility: None,
            default_license: None, sort_order: 0, backend_name: None, git_remote: None,
            cover_video: None, card_label: None, accent_color: None,
            card_source: None, card_animation: None,
        }).await.unwrap();
        // Real, persisted users row — not the fabricated id-1
        // `tests_support::admin_auth()` fixture — because the instance and
        // space handlers below both write an `audit_log` row keyed to the
        // caller's id, and `audit_log.user_id` is `REFERENCES users(id)`
        // under `PRAGMA foreign_keys = ON`; a fabricated id would FK-fail
        // (silently, since the handlers swallow the audit error with `let _
        // =`). One caller identity drives all three scopes below — this gate
        // proves every key round-trips through its own scope, not who's
        // allowed to call which scope (that's `http_tests`' job).
        let auth_user = super::http_tests::real_admin_auth(&state).await;

        let mut instance_patch = serde_json::Map::new();
        let mut space_patch = serde_json::Map::new();
        let mut user_patch = serde_json::Map::new();

        for def in MANIFEST.iter() {
            if def.has(SettingFlag::Secret) || def.has(SettingFlag::Internal) {
                continue;
            }
            // Per-key overrides: `Json` keys need a value their own
            // `validate` function accepts, and `crawler.policy` must land
            // on "custom" specifically — every other `crawler.*` key swept
            // up below is rejected by `check_crawler_cross_field` unless
            // `crawler.policy == "custom"` is set in the same patch. The
            // space-scope card/media keys below carry their own `validate`
            // hooks (added alongside the `update_settings`/`SpaceSettingsUpdate`
            // deletion, porting `spaces.rs`'s legacy field checks) that the
            // generic `Str => "x"` sample would fail.
            let sample: serde_json::Value = match def.key {
                "site.custom_snippets" | "site.nav_links" | "sections" => serde_json::json!("[]"),
                // Smallest document its own `validate` hook (`mac_config` in
                // settings_manifest.rs) accepts: `roles`/`users` both carry
                // `#[serde(default)]`, so `{}` deserializes to
                // `MacConfig::default()`.
                "security.mac_config" => serde_json::json!("{}"),
                "crawler.policy" => serde_json::json!("custom"),
                "accent_color" => serde_json::json!("#21bc6b"),
                "card_source" => serde_json::json!("auto"),
                "card_animation" => serde_json::json!("drift"),
                "cover" | "cover_video" => serde_json::json!("photo.jpg"),
                _ => match def.ty {
                    SettingType::Bool => serde_json::json!(true),
                    SettingType::UInt { .. } => serde_json::json!(1),
                    SettingType::Int => serde_json::json!(1),
                    SettingType::Float { .. } => serde_json::json!(0.5),
                    SettingType::Str => serde_json::json!("x"),
                    SettingType::Enum { allowed } => serde_json::json!(
                        allowed.iter().find(|s| !s.is_empty()).copied().unwrap_or("")
                    ),
                    SettingType::Json => serde_json::json!("[]"),
                },
            };
            match def.scope {
                SettingScope::Instance => { instance_patch.insert(def.key.to_string(), sample); }
                SettingScope::Space => { space_patch.insert(def.key.to_string(), sample); }
                SettingScope::User => { user_patch.insert(def.key.to_string(), sample); }
            }
        }

        let total_keys = instance_patch.len() + space_patch.len() + user_patch.len();
        assert_eq!(
            total_keys, 96,
            "round-trip coverage drifted from 96 keys (57 instance + 15 space + 24 user); \
             a manifest key was added or removed — update this pin once the new count is confirmed intentional",
        );

        // --- instance ---
        let _ = patch_instance_settings(
            State(state.clone()), Extension(auth_user.clone()), Json(instance_patch.clone()),
        ).await.unwrap();
        let read = get_instance_settings(State(state.clone()), Extension(auth_user.clone())).await.unwrap();
        for (key, expected) in &instance_patch {
            assert_eq!(read.0.values.get(key), Some(expected), "instance key '{key}' did not round-trip");
        }
        // `base_url`/`editor.tinymist_lsp` are `Store::Toml` — confirm the
        // write landed on `sakka.toml` itself, not just that `read_scope`'s
        // own TOML reader agrees with itself.
        let config = SiteConfig::load(&state.project_dir).unwrap();
        assert_eq!(config.base_url, "x", "base_url must round-trip through sakka.toml directly");
        assert!(config.editor.tinymist_lsp, "editor.tinymist_lsp must round-trip through sakka.toml directly");

        // --- space ---
        let _ = patch_space_settings(
            State(state.clone()), Extension(auth_user.clone()),
            Path("parity-space".to_string()), Json(space_patch.clone()),
        ).await.unwrap();
        let read = get_space_settings(
            State(state.clone()), Extension(auth_user.clone()), Path("parity-space".to_string()),
        ).await.unwrap();
        for (key, expected) in &space_patch {
            assert_eq!(read.0.values.get(key), Some(expected), "space key '{key}' did not round-trip");
        }

        // --- user ---
        let _ = patch_user_settings(
            State(state.clone()), Extension(auth_user.clone()), Json(user_patch.clone()),
        ).await.unwrap();
        let read = get_user_settings(State(state), Extension(auth_user)).await.unwrap();
        for (key, expected) in &user_patch {
            assert_eq!(read.0.values.get(key), Some(expected), "user key '{key}' did not round-trip");
        }
    }

    // ── secrets never appear on any read surface ────────────────────────

    /// Every `Secret`-flagged key, seeded with a distinctive value, checked
    /// absent from the two read surfaces a caller can reach without going
    /// through the write-only secrets endpoints. `export_settings`'s
    /// surface is deliberately excluded here — see
    /// `secrets_never_appear_in_export` below.
    #[tokio::test]
    async fn secrets_never_appear_in_any_read_surface() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let secret_defs: Vec<_> = MANIFEST.iter().filter(|d| d.has(SettingFlag::Secret)).collect();
        assert_eq!(secret_defs.len(), 4, "secret-flagged manifest key count drifted — update this pin if intentional");
        for def in &secret_defs {
            sakka_db::settings::set(&state.pool, def.key, &format!("sekrit-{}", def.key)).await.unwrap();
        }

        // Surface 1: the scoped settings API's own instance read, at its
        // most permissive (`include_private = true` — what an authenticated
        // admin sees).
        let scope = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
        let scope_dump = serde_json::to_string(&scope.values).unwrap();
        for def in &secret_defs {
            assert!(scope.values.get(def.key).is_none(), "'{}' leaked into read_scope(Instance).values", def.key);
        }
        assert!(!scope_dump.contains("sekrit-"), "a secret value leaked into read_scope values: {scope_dump}");

        // Surface 2: the legacy public `GET /settings` handler's
        // runtime_settings — still live, still the SPA's login-page data
        // source, and reachable by anonymous callers.
        let resp = crate::api::settings::get_settings(State(state.clone()), axum::http::HeaderMap::new())
            .await.unwrap();
        let runtime_dump = serde_json::to_string(&resp.0.runtime_settings).unwrap();
        for def in &secret_defs {
            assert!(resp.0.runtime_settings.get(def.key).is_none(),
                "'{}' leaked into get_settings' runtime_settings", def.key);
        }
        assert!(!runtime_dump.contains("sekrit-"),
            "a secret value leaked into get_settings runtime_settings: {runtime_dump}");
    }

    /// Regression test for a settings-export disclosure bug: `export_settings`
    /// (in `settings.rs`) used to dump `sakka_db::settings::get_all`
    /// unfiltered, so every `Secret`-flagged key's raw value was present in
    /// the exported JSON. Export v2 filters every `Secret`/`Internal`-flagged
    /// manifest key out of `settings` — this test pins that filtering so the
    /// disclosure can never silently come back. Also covers `export_settings`'s
    /// `extra` map (everything the manifest doesn't declare, restored to the
    /// export after an earlier v2 cut dropped that data's breadth entirely) —
    /// a secret must stay absent from that map too, not just `settings`, so
    /// the whole-document check below serializes the full `SettingsExport`
    /// rather than only `.settings`.
    #[tokio::test]
    async fn secrets_never_appear_in_export() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;

        let secret_defs: Vec<_> = MANIFEST.iter().filter(|d| d.has(SettingFlag::Secret)).collect();
        for def in &secret_defs {
            sakka_db::settings::set(&state.pool, def.key, &format!("sekrit-{}", def.key)).await.unwrap();
        }

        let export = crate::api::settings::export_settings(State(state.clone())).await.unwrap();
        for def in &secret_defs {
            assert!(export.0.settings.get(def.key).is_none(), "'{}' leaked into export_settings.settings", def.key);
            assert!(export.0.infra.get(def.key).is_none(), "'{}' leaked into export_settings.infra", def.key);
            assert!(export.0.extra.get(def.key).is_none(), "'{}' leaked into export_settings.extra", def.key);
        }
        // Whole-document check: serializes the full `SettingsExport`, not
        // just `.settings`, so a leak into `.infra`/`.extra` (or a field
        // added later this test doesn't yet know to check by name) still
        // fails it.
        let dump = serde_json::to_string(&export.0).unwrap();
        assert!(!dump.contains("sekrit-"), "a secret value leaked into the export: {dump}");
    }

    // ── restart-flagged keys are exactly the TOML keys ──────────────────

    #[test]
    fn restart_flagged_keys_are_exactly_the_toml_keys() {
        let restart_keys: std::collections::BTreeSet<&str> = MANIFEST.iter()
            .filter(|d| d.has(SettingFlag::RestartRequired))
            .map(|d| d.key)
            .collect();
        let expected: std::collections::BTreeSet<&str> =
            ["base_url", "editor.tinymist_lsp"].into_iter().collect();
        assert_eq!(restart_keys, expected, "RestartRequired must apply to exactly the two Store::Toml keys");
    }

    // ── AdminPrivate is Instance-only ────────────────────────────────────

    /// `AdminPrivate` is the third instance-only access flag, alongside
    /// `Secret`/`RestartRequired` (see `settings_manifest.rs`'s own
    /// `secrets_and_restart_are_instance_only_and_toml_is_flagged`, which
    /// doesn't cover it). `read_scope`'s `include_private` gate only exists
    /// on the `Instance` branch — a Space or User key flagged `AdminPrivate`
    /// would have no code path enforcing it at all.
    #[test]
    fn admin_private_is_instance_only() {
        for d in MANIFEST {
            if d.has(SettingFlag::AdminPrivate) {
                assert_eq!(d.scope, SettingScope::Instance, "{}", d.key);
            }
        }
    }

    // ── decode never fails, even on garbage ──────────────────────────────

    /// `decode` (this module's read-side counterpart to `coerce`) must
    /// never fail: a value written before a field was type-tightened, or
    /// written by a path that bypasses `coerce` entirely — as this test
    /// does, writing straight to `user_preferences` — still has to come
    /// back over the wire as something, rather than 500 the whole scope.
    /// Exercises both numeric fallback arms (`UInt`, `Float`) since they're
    /// separate match arms in `decode`.
    #[tokio::test]
    async fn user_scope_read_falls_back_to_string_on_undecodable_values() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let user_id = sakka_db::users::create(
            &state.pool, "garbage-prefs-user",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        ).await.unwrap();

        // font-size is UInt, split-ratio is Float — "not-a-number" parses as neither.
        sakka_db::user_preferences::set(&state.pool, user_id, "font-size", "not-a-number").await.unwrap();
        sakka_db::user_preferences::set(&state.pool, user_id, "split-ratio", "not-a-number").await.unwrap();

        let s = read_scope(&state, ScopeRef::User(user_id), false).await.unwrap();
        assert_eq!(s.values["font-size"], serde_json::json!("not-a-number"));
        assert_eq!(s.values["split-ratio"], serde_json::json!("not-a-number"));
    }

    // ── wire shape omits secrets_set, never nulls it ─────────────────────

    /// `PatchResponse` flattens `ScopeSettings` via `#[serde(flatten)]`, and
    /// `ScopeSettings::secrets_set` is `#[serde(skip_serializing_if =
    /// "Option::is_none")]`. Confirm the actual serialized wire shape omits
    /// the `secrets_set` key entirely rather than emitting it as `null` — a
    /// `flatten` + `skip_serializing_if` interaction that's easy to get
    /// subtly wrong, and that a Rust-side `.is_none()` assertion alone
    /// can't catch.
    #[tokio::test]
    async fn user_scope_wire_shape_omits_secrets_set_key_entirely() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let user_id = sakka_db::users::create(
            &state.pool, "wire-shape-user",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        ).await.unwrap();
        let auth_user = AuthUser { id: user_id, username: "wire-shape-user".to_string(), role: "author".to_string() };

        let get_resp = get_user_settings(State(state.clone()), Extension(auth_user.clone())).await.unwrap();
        let get_json = serde_json::to_value(&get_resp.0).unwrap();
        assert!(
            get_json.as_object().unwrap().get("secrets_set").is_none(),
            "GET /settings/user wire shape must omit 'secrets_set' entirely, not serialize it as null: {get_json}",
        );

        let mut patch = serde_json::Map::new();
        patch.insert("vim-mode".to_string(), serde_json::json!(true));
        let patch_resp = patch_user_settings(State(state), Extension(auth_user), Json(patch)).await.unwrap();
        let patch_json = serde_json::to_value(&patch_resp.0).unwrap();
        assert!(
            patch_json.as_object().unwrap().get("secrets_set").is_none(),
            "PATCH /settings/user wire shape must omit 'secrets_set' entirely, not serialize it as null: {patch_json}",
        );
    }
}
