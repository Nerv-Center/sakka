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

use axum::extract::{Path, State};
use axum::{Extension, Json};
use sakka_content::config::SiteConfig;

use super::ApiError;
use super::access::{can_customize_space, user_space_role};
use super::auth::AuthUser;
use super::settings_manifest::{
    MANIFEST, SettingDef, SettingFlag, SettingScope, SettingType, Store, ValidatedEntry, find,
    validate_patch,
};
use crate::serve::{AppState, CrawlerCache};

mod reputation;

use reputation::REPUTATION_KEYS;
pub(crate) use reputation::rebuild_ip_reputation;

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
    let (kv, config) = load_instance_stores(state).await?;
    Ok(instance_scope(&kv, &config, include_private))
}

/// The instance scope as an admin reads it, plus the restart-required
/// settings whose stored value the running server has not loaded, from one
/// read of the stores.
async fn read_instance_with_restart(state: &AppState) -> Result<PatchResponse, ApiError> {
    let (kv, config) = load_instance_stores(state).await?;
    Ok(PatchResponse {
        settings: instance_scope(&kv, &config, true),
        restart_required: RestartSettings::read(&kv, &config)
            .differing_from(&state.startup_settings),
        build_id: None,
    })
}

async fn load_instance_stores(
    state: &AppState,
) -> Result<(HashMap<String, String>, SiteConfig), ApiError> {
    let kv = sakka_db::settings::get_all(&state.pool).await?;
    let config = SiteConfig::load(&state.project_dir)?;
    Ok((kv, config))
}

fn instance_scope(
    kv: &HashMap<String, String>,
    config: &SiteConfig,
    include_private: bool,
) -> ScopeSettings {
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
        if let Some(raw) = instance_value(def, kv, config) {
            values.insert(def.key.to_string(), decode(&def.ty, &raw));
        }
    }

    ScopeSettings {
        values,
        secrets_set: Some(secrets_set),
    }
}

/// An instance setting's stored value in its canonical string encoding.
fn instance_value(
    def: &SettingDef,
    kv: &HashMap<String, String>,
    config: &SiteConfig,
) -> Option<String> {
    match def.store {
        Store::Kv => kv.get(def.key).cloned(),
        Store::Toml => toml_field(def.key, config),
        // `settings_manifest::stores_match_scopes` guarantees an
        // Instance-scope entry is never SpaceColumn/UserPref-backed.
        Store::SpaceColumn | Store::UserPref => None,
    }
}

/// The stored value of every `SettingFlag::RestartRequired` instance
/// setting, keyed by manifest key (`None`: not set). `AppState` keeps the
/// values the process loaded at startup; a stored value that differs is
/// saved but not in use until the next restart.
#[derive(Debug)]
pub struct RestartSettings(HashMap<&'static str, Option<String>>);

impl RestartSettings {
    /// Reads the values from the loaded instance stores.
    pub fn read(kv: &HashMap<String, String>, config: &SiteConfig) -> Self {
        Self(
            restart_required_defs()
                .map(|def| (def.key, instance_value(def, kv, config)))
                .collect(),
        )
    }

    /// The keys whose value differs from `loaded`, in manifest order.
    pub fn differing_from(&self, loaded: &Self) -> Vec<String> {
        restart_required_defs()
            .filter(|def| self.0.get(def.key) != loaded.0.get(def.key))
            .map(|def| def.key.to_string())
            .collect()
    }
}

fn restart_required_defs() -> impl Iterator<Item = &'static SettingDef> {
    MANIFEST
        .iter()
        .filter(|d| d.scope == SettingScope::Instance && d.has(SettingFlag::RestartRequired))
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

/// Persist an already-validated PATCH onto whichever store(s) back `scope`.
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
) -> Result<(), ApiError> {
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
/// the pure `validate_patch`. After the write, a saved crawler setting
/// reaches the crawler observer and the crawler cache at once.
async fn apply_instance(
    state: &AppState,
    mut entries: Vec<ValidatedEntry>,
) -> Result<(), ApiError> {
    check_crawler_cross_field(state, &entries).await?;
    check_theme_settings(state, &entries).await?;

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

    let mut kv_entries: Vec<(&str, &str)> = Vec::new();
    let mut toml_entries: Vec<&ValidatedEntry> = Vec::new();
    for entry in &entries {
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
    if entries
        .iter()
        .any(|e| CrawlerCache::SETTINGS.contains(&e.def.key))
    {
        state.reload_crawler_cache().await;
    }
    Ok(())
}

async fn check_theme_settings(
    state: &AppState,
    entries: &[ValidatedEntry],
) -> Result<(), ApiError> {
    check_theme_values(
        &state.project_dir,
        &entries
            .iter()
            .map(|entry| (entry.def.key, entry.value.as_deref()))
            .collect::<Vec<_>>(),
    )
    .await
}

/// The site default and homepage theme settings must name a theme with a
/// folder under `themes/`: every build loads both, so a missing one would
/// fail each later build. An empty value means unset and is always allowed.
/// Other keys are ignored. Checks instance PATCHes and settings imports.
pub(crate) async fn check_theme_values(
    project_dir: &std::path::Path,
    values: &[(&str, Option<&str>)],
) -> Result<(), ApiError> {
    for &(key, value) in values {
        let theme = match (key, value) {
            (_, None | Some("")) => continue,
            ("site.default_theme", Some(value)) => {
                sakka_content::config::effective_default_theme(Some(value))
            }
            ("site.homepage_theme", Some(value)) => value,
            _ => continue,
        };
        if !crate::site_themes::theme_exists(&project_dir.join("themes"), theme).await {
            return Err(ApiError::bad_request(format!(
                "'{key}': Theme '{theme}' does not exist"
            )));
        }
    }
    Ok(())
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
) -> Result<(), ApiError> {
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
    // Checked before the loop below writes anything: a space theme must
    // name a theme with a folder, and an empty value clears it.
    if let Some(theme) = entries
        .iter()
        .find(|entry| entry.def.key == "theme")
        .and_then(|entry| entry.value.as_deref())
        .filter(|theme| !theme.is_empty())
    {
        crate::api::theme_assignments_handler::require_theme(&state.project_dir, theme).await?;
    }

    for entry in &entries {
        let value = &entry.value;
        match entry.def.key {
            // `theme` isn't a `spaces` column — it lives in
            // `theme_assignments` under scope `space.{slug}`, exactly like
            // `spaces.rs`'s `update_settings` handler (`resolve_space_theme`
            // is the one place both sides agree on that scope string).
            "theme" => {
                let scope = format!("space.{slug}");
                match value.as_deref() {
                    Some(v) if !v.is_empty() => {
                        sakka_db::theme_assignments::set(&state.pool, &scope, v).await?
                    }
                    _ => {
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
    Ok(())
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
) -> Result<(), ApiError> {
    let mut prefs = HashMap::with_capacity(entries.len());
    for entry in entries {
        if let Some(v) = entry.value {
            prefs.insert(entry.def.key.to_string(), v);
        }
    }
    sakka_db::user_preferences::set_batch(&state.pool, user_id, &prefs).await?;
    Ok(())
}

// ── HTTP handlers (instance + user + space scope) ───────────────────────

/// A PATCH response, and the `GET /api/settings/instance` response: the
/// freshly re-read scope (never an echo of the request body — a patch can be
/// partial, coerced, or cross-field-adjusted, so the caller must see what's
/// actually now stored) plus `restart_required` and `build_id`.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
pub struct PatchResponse {
    #[serde(flatten)]
    pub settings: ScopeSettings,
    /// Instance scope: every `RestartRequired` setting whose stored value
    /// differs from the value the running server loaded at startup, so a
    /// settings UI can say which saved settings wait for a restart. Empty
    /// for user and space scope.
    pub restart_required: Vec<String>,
    /// The rebuild this save requested, to follow with `GET
    /// /api/build/{id}`. Absent when the save requested none, or when too
    /// many rebuilds are tracked to track this one; it runs either way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build_id: Option<String>,
}

/// `GET /api/settings/instance` — Admin-gated by route policy (`policy.rs`),
/// so `include_private = true` unconditionally: every caller that reaches
/// this handler has already been proven an admin by the `enforce_policy`
/// middleware. Like the PATCH response, it lists the saved settings that
/// wait for a restart, so a page load still shows them.
pub async fn get_instance_settings(
    State(state): State<Arc<AppState>>,
    Extension(_auth_user): Extension<AuthUser>,
) -> Result<Json<PatchResponse>, ApiError> {
    Ok(Json(read_instance_with_restart(&state).await?))
}

/// `PATCH /api/settings/instance` — Admin-gated. Validates the patch against
/// the manifest, applies it, audits the write (mirroring `settings.rs`'s
/// `update_settings` handler it replaces), then returns a fresh read with
/// the restart list rather than echoing the request.
///
/// When the patch touches any `REPUTATION_KEYS` entry, also calls
/// `rebuild_ip_reputation` so the running `IpReputationChecker` picks up the
/// change. This covers every *non-secret* intel setting (master switch,
/// threshold, tor/vpn, country rules) — the three provider-key secrets hot-
/// apply through `put_instance_secret`/`delete_instance_secret` instead,
/// since they never reach this handler.
///
/// When the patch touches a `SettingFlag::RebuildRequired` key, also
/// requests a background rebuild, so the public pages show the new value,
/// and names it in `build_id` for a page that shows the build result.
pub async fn patch_instance_settings(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(patch): Json<serde_json::Map<String, serde_json::Value>>,
) -> Result<Json<PatchResponse>, ApiError> {
    let entries = validate_patch(SettingScope::Instance, &patch).map_err(ApiError::bad_request)?;
    if entries
        .iter()
        .any(|entry| entry.def.has(SettingFlag::OperatorOnly))
    {
        crate::api::operator_access::require(&state.pool, &auth_user).await?;
    }
    let touches_reputation = entries.iter().any(|e| REPUTATION_KEYS.contains(&e.def.key));
    let rebuilds_site = entries
        .iter()
        .any(|e| e.def.has(SettingFlag::RebuildRequired));
    apply_patch(&state, ScopeRef::Instance, entries).await?;

    if touches_reputation {
        rebuild_ip_reputation(&state).await;
    }
    let build = if rebuilds_site {
        state.build_queue.build_background_tracked()
    } else {
        None
    };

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

    let mut response = read_instance_with_restart(&state).await?;
    response.build_id = build.map(|operation| operation.id);
    Ok(Json(response))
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
    apply_patch(&state, ScopeRef::User(auth_user.id), entries).await?;

    let settings = read_scope(&state, ScopeRef::User(auth_user.id), false).await?;
    Ok(Json(PatchResponse {
        settings,
        restart_required: Vec::new(),
        build_id: None,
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
    read_scope(&state, ScopeRef::Space(&space), false).await?;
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
    apply_patch(&state, ScopeRef::Space(&space), entries).await?;

    // Space settings (theme, name, sections, cover, ...) shape the rendered
    // static site — persisting them to the DB alone would leave the public
    // site stale. Mirrors `spaces.rs`'s `update_settings` legacy handler:
    // commit the change, then kick a background rebuild, before auditing.
    state
        .commit_queue
        .commit(format!("Update space settings {}", space))
        .await;
    let build = state.build_queue.build_background_tracked();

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
        restart_required: Vec::new(),
        build_id: build.map(|operation| operation.id),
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
