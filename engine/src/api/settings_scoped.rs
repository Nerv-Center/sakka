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

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::{Extension, Json};
use sakka_content::config::SiteConfig;

use super::ApiError;
use super::auth::AuthUser;
use super::settings_manifest::{
    MANIFEST, SettingDef, SettingFlag, SettingScope, SettingType, Store, ValidatedEntry, find,
    validate_patch,
};
use super::write_authority::WriteAuthority;
use crate::serve::{AppState, CrawlerCache};

mod admin_write;
mod instance_apply;
mod private_change;
mod reputation;
mod space_apply;
pub(super) mod space_files;

pub(crate) use admin_write::{begin_current_admin_write, begin_home_portal_publication};
use space_apply::{apply_space_fields, check_space_theme};

#[cfg(test)]
use instance_apply::apply_instance;
use instance_apply::{apply_instance_authorized, prepare_instance};
pub(crate) use instance_apply::{apply_toml_field, check_theme_values};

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
    /// In the answer to a read of a space's settings only: what making the
    /// space private would change about where its files are stored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub private_change: Option<private_change::PrivateChange>,
    /// The number of private files of the space, in the answer to a read of
    /// its settings by somebody who may switch them, and in the answer to a
    /// save that made the others public.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub private_files: Option<i64>,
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
    let config = crate::site_config::load(&state.project_dir).await?;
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
        private_change: None,
        private_files: None,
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
        private_change: None,
        private_files: None,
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
        private_change: None,
        private_files: None,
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
/// for store-level tests. Requests write through the authorized paths:
/// `apply_instance_authorized`, `apply_space_authorized` and `apply_user`.
///
/// `entries` must come from `settings_manifest::validate_patch` called with
/// the *same* `scope` — this function trusts the invariants that validation
/// already established (every canonical string really does parse as its
/// declared type; `value: None` only ever occurs for a non-`Required` `Space`
/// key) rather than re-checking them.
#[cfg(test)]
pub async fn apply_patch(
    state: &AppState,
    scope: ScopeRef<'_>,
    entries: Vec<ValidatedEntry>,
) -> Result<(), ApiError> {
    match scope {
        ScopeRef::Instance => apply_instance(state, entries).await,
        ScopeRef::Space(slug) => apply_space(state, slug, entries).await,
        ScopeRef::User(_) => Err(ApiError::forbidden("User writes require current authority")),
    }
}

/// The direct persistence path remains for store-level tests; production
/// requests use `apply_space_authorized` and its current-authority lock.
#[cfg(test)]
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
    check_space_theme(state, &entries).await?;
    let theme = apply_space_fields(&mut row, &entries)?;
    let scope = format!("space.{slug}");
    match theme {
        sakka_db::spaces::authorized_write::ThemeChange::Unchanged => {}
        sakka_db::spaces::authorized_write::ThemeChange::Set(value) => {
            sakka_db::theme_assignments::set(&state.pool, &scope, &value).await?;
        }
        sakka_db::spaces::authorized_write::ThemeChange::Clear => {
            sakka_db::theme_assignments::delete(&state.pool, &scope).await?;
        }
    }
    sakka_db::spaces::update(&state.pool, slug, &row).await?;
    Ok(())
}

/// User scope: every entry's canonical string goes straight into the acting
/// user's `user_preferences`, under its credential write. `validate_patch`
/// never emits `value: None` for `User` scope (the null-clears-an-override
/// branch is scope-gated to `Space`), so no entry is ever skipped here — the
/// `if let Some` is a defensive read of that invariant, not an expected no-op
/// path. User settings never require a restart.
async fn apply_user(
    write: &mut sakka_db::authorized::Authorized,
    entries: Vec<ValidatedEntry>,
) -> Result<(), ApiError> {
    let mut prefs = HashMap::with_capacity(entries.len());
    for entry in entries {
        if let Some(v) = entry.value {
            prefs.insert(entry.def.key.to_string(), v);
        }
    }
    sakka_db::user_preferences::set_batch(write, &prefs).await?;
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
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(patch): Json<serde_json::Map<String, serde_json::Value>>,
) -> Result<Json<PatchResponse>, ApiError> {
    crate::api::mutation::run(state.clone(), move |operation| async move {
        let entries =
            validate_patch(SettingScope::Instance, &patch).map_err(ApiError::bad_request)?;
        let requires_operator = entries
            .iter()
            .any(|entry| entry.def.has(SettingFlag::OperatorOnly));
        let touches_reputation = entries.iter().any(|e| REPUTATION_KEYS.contains(&e.def.key));
        let rebuilds_site = entries
            .iter()
            .any(|e| e.def.has(SettingFlag::RebuildRequired));
        let entries = prepare_instance(&state, entries).await?;
        let mut writer =
            begin_current_admin_write(&state, &auth_user, &headers, requires_operator).await?;
        operation
            .enlist(writer.record_filesystem_mutation(operation.id()).await?)
            .await?;
        let effects = apply_instance_authorized(&state, entries, &mut writer, &operation).await?;
        writer
            .audit(sakka_db::audit::actions::SETTINGS_UPDATE, None, None, None)
            .await?;
        // A lost commit acknowledgement is not proof of rollback. Confirm the
        // receipt before publishing runtime changes or reading the saved pair.
        if let Err(error) = writer.commit().await
            && crate::mutation_store::recovery::settle_owned(&state.pool, operation.id()).await
                == sakka_db::filesystem_mutations::Outcome::Aborted
        {
            return Err(error.into());
        }
        // Keep the original gate through the refresh and KV/TOML snapshot.
        // Rejoining the queue can time out behind the next writer after saving.
        effects.apply(&state).await;
        let response = read_instance_with_restart(&state).await;
        operation.finish(Ok::<_, anyhow::Error>(())).await?;

        if touches_reputation {
            rebuild_ip_reputation(&state).await;
        }
        let build = if rebuilds_site {
            state.build_queue.build_background_tracked()
        } else {
            None
        };

        let mut response = response?;
        response.build_id = build.map(|operation| operation.id);
        Ok(Json(response))
    })
    .await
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
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(key): Path<String>,
    Json(body): Json<SecretBody>,
) -> Result<Json<ScopeSettings>, ApiError> {
    ensure_settable_secret(&key)?;
    let requires_operator =
        find(SettingScope::Instance, &key).is_some_and(|def| def.has(SettingFlag::OperatorOnly));
    let mut writer =
        begin_current_admin_write(&state, &auth_user, &headers, requires_operator).await?;
    writer.set(&key, &body.value).await?;
    writer
        .audit(
            sakka_db::audit::actions::SETTINGS_UPDATE,
            Some("setting"),
            Some(&key),
            None,
        )
        .await?;
    writer.commit().await?;

    if REPUTATION_KEYS.contains(&key.as_str()) {
        rebuild_ip_reputation(&state).await;
    }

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
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(key): Path<String>,
) -> Result<Json<ScopeSettings>, ApiError> {
    ensure_settable_secret(&key)?;
    let requires_operator =
        find(SettingScope::Instance, &key).is_some_and(|def| def.has(SettingFlag::OperatorOnly));
    let mut writer =
        begin_current_admin_write(&state, &auth_user, &headers, requires_operator).await?;
    writer.delete(&key).await?;
    writer
        .audit(
            sakka_db::audit::actions::SETTINGS_UPDATE,
            Some("setting"),
            Some(&key),
            None,
        )
        .await?;
    writer.commit().await?;

    if REPUTATION_KEYS.contains(&key.as_str()) {
        rebuild_ip_reputation(&state).await;
    }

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
    authority: WriteAuthority,
    Json(patch): Json<serde_json::Map<String, serde_json::Value>>,
) -> Result<Json<PatchResponse>, ApiError> {
    let entries = validate_patch(SettingScope::User, &patch).map_err(ApiError::bad_request)?;
    let mut write = authority.begin(&state).await?;
    apply_user(&mut write, entries).await?;
    write.commit().await?;

    let settings = read_scope(&state, ScopeRef::User(authority.user().id), false).await?;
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
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
) -> Result<Json<ScopeSettings>, ApiError> {
    let mut settings = read_scope(&state, ScopeRef::Space(&space), false).await?;
    settings.private_change = Some(private_change::read(&state, &space).await?);
    settings.private_files = space_files::count_private(&state, &auth_user, &space).await?;
    Ok(Json(settings))
}

/// `PATCH /api/settings/space/{space}` — SpaceAdmin-gated. Validates the
/// patch against the manifest, applies it with its
/// `audit::actions::SPACE_UPDATE` row in the same transaction, triggers the
/// commit/rebuild pipeline (mirroring `spaces.rs`'s `update_settings`
/// handler — the legacy per-space settings endpoint this one parallels,
/// including its persist-then-commit-then-rebuild ordering), then returns a
/// fresh `read_scope`. A cover change requires space administration before
/// its media lookup. A missing space answers 404 before anything is written. Space settings
/// never require a restart, but the response shape stays `PatchResponse` for
/// consistency with the instance/user endpoints.
pub async fn patch_space_settings_authorized(
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
    Query(query): Query<space_files::SpaceSaveQuery>,
    Json(patch): Json<serde_json::Map<String, serde_json::Value>>,
) -> Result<Json<PatchResponse>, ApiError> {
    let entries = validate_patch(SettingScope::Space, &patch).map_err(ApiError::bad_request)?;
    let cover = entries
        .iter()
        .find(|entry| entry.def.key == "cover")
        .and_then(|entry| entry.value.as_deref());
    let visibility = entries
        .iter()
        .find(|entry| entry.def.key == "visibility")
        .and_then(|entry| entry.value.as_deref())
        .map(str::parse::<sakka_content::content::space_visibility::SpaceVisibility>)
        .transpose()
        .map_err(ApiError::bad_request)?;
    let mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;
    if let Some(cover) = cover {
        // Check the writer before inspecting a cover. The settings writer
        // rechecks current authority in its transaction before saving.
        crate::api::require_space_admin(&state.pool, &auth_user, &space)
            .await
            .map_err(|error| match error.status() {
                StatusCode::FORBIDDEN => {
                    ApiError::forbidden("Space administrator permission required")
                }
                StatusCode::NOT_FOUND => ApiError::not_found(format!("space '{space}' not found")),
                _ => error,
            })?;
        let stored = sakka_db::spaces::get(&state.pool, &space)
            .await?
            .ok_or_else(|| ApiError::not_found(format!("space '{space}' not found")))?;
        if stored.cover.as_deref() != Some(cover) {
            crate::api::access::require_cover_allowed(
                &state,
                &auth_user,
                &space,
                visibility.or(Some(stored.visibility)),
                Some(cover),
            )
            .await?;
        }
    }
    read_scope(&state, ScopeRef::Space(&space), false).await?;
    let (rebuild, private_files) = apply_space_authorized(
        &state, &auth_user, &headers, &space, &query, entries, mutation,
    )
    .await?;

    // Space settings (theme, name, sections, cover, ...) shape the rendered
    // static site — persisting them to the DB alone would leave the public
    // site stale. Mirrors `spaces.rs`'s `update_settings` legacy handler:
    // commit the change, then kick a background rebuild.
    state
        .commit_queue
        .commit(format!("Update space settings {}", space))
        .await;
    let build = rebuild.request_tracked();

    let _sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    let mut settings = read_scope(&state, ScopeRef::Space(&space), false).await?;
    settings.private_files = private_files;
    Ok(Json(PatchResponse {
        settings,
        restart_required: Vec::new(),
        build_id: build.map(|operation| operation.id),
    }))
}

#[cfg(test)]
pub async fn patch_space_settings(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
    Json(patch): Json<serde_json::Map<String, serde_json::Value>>,
) -> Result<Json<PatchResponse>, ApiError> {
    let mut headers = HeaderMap::new();
    if auth_user.id != 0 {
        let token = sakka_auth::generate_token();
        sakka_db::sessions::create(&state.pool, &token, auth_user.id, 3600).await?;
        headers.insert(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {token}").parse().unwrap(),
        );
    }
    patch_space_settings_authorized(
        headers,
        State(state),
        Extension(auth_user),
        Path(space),
        Query(Default::default()),
        Json(patch),
    )
    .await
}

async fn apply_space_authorized(
    state: &AppState,
    auth_user: &AuthUser,
    headers: &HeaderMap,
    slug: &str,
    query: &space_files::SpaceSaveQuery,
    entries: Vec<ValidatedEntry>,
    mutation: crate::mutation_store::WriteGate,
) -> Result<(crate::builder::RebuildOnChange, Option<i64>), ApiError> {
    use sakka_db::grant_authority::GrantActor;
    use sakka_db::spaces::authorized_write::{BeginSpaceWrite, ThemeChange};

    check_space_theme(state, &entries).await?;
    let hash = if auth_user.id == 0 {
        None
    } else {
        Some(
            super::presented_credential_hash(headers, state.is_https)
                .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?,
        )
    };
    let actor = match hash.as_deref() {
        Some(presenting_hash) => GrantActor::Personal {
            user_id: auth_user.id,
            presenting_hash,
        },
        None => GrantActor::GlobalToken,
    };
    let local = crate::api::media::destination::local_storages(&state.project_dir).await;
    let before = crate::builder::change_counters(&state.pool).await;
    let mut writer =
        match sakka_db::spaces::authorized_write::begin_authorized_write(&state.pool, actor, slug)
            .await?
        {
            BeginSpaceWrite::Granted(writer) => writer,
            BeginSpaceWrite::CredentialRevoked => {
                return Err(ApiError(
                    StatusCode::UNAUTHORIZED,
                    "Credential revoked".into(),
                ));
            }
            BeginSpaceWrite::DeniedPublic => {
                return Err(ApiError::forbidden(
                    "Space administrator permission required",
                ));
            }
            BeginSpaceWrite::HiddenOrMissing => {
                return Err(ApiError::not_found(format!("space '{slug}' not found")));
            }
        };
    if entries
        .iter()
        .any(|entry| entry.def.has(SettingFlag::Presentation))
        && !writer.can_customize().await?
    {
        return Err(ApiError::forbidden(
            "Space customization is disabled by the instance administrator",
        ));
    }
    if !writer
        .check_layout_change(
            entries
                .iter()
                .any(|entry| matches!(entry.def.key, "layout" | "sections")),
        )
        .await?
    {
        return Err(ApiError::conflict(
            "This space has a published Portal. Edit its layout in Portal.",
        ));
    }
    let mut row = writer.row().clone();
    let theme: ThemeChange = apply_space_fields(&mut row, &entries)?;
    writer.leave_remote_storage_when_made_private(&mut row, local)?;
    space_files::apply(query, &mut writer, &row)?;
    // A space made private closes the publication gate in this save; only a
    // build opens it again. The save runs in a task the request does not
    // own, so a dropped request cannot come between its commit and the
    // build request, and the build is armed only once the save committed.
    let (queue, pool) = (state.build_queue.clone(), state.pool.clone());
    let actor_id = auth_user.account_id();
    let saved = crate::api::mutation::run_owned(async move {
        let private_files = match writer.save(&row, theme, actor_id).await {
            Ok(private_files) => private_files,
            Err(error) => {
                drop(mutation);
                crate::builder::build_if_changed_since(&queue, &pool, before).await;
                return Err(ApiError::from(error));
            }
        };
        drop(mutation);
        let mut rebuild = crate::builder::RebuildOnChange::new(&queue);
        rebuild.changed();
        Ok::<_, ApiError>((rebuild, private_files))
    })
    .await?;
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause(
        "space-scope-committed",
        &format!("{}:{slug}", state.project_dir.display()),
    )
    .await;
    Ok(saved)
}

#[cfg(test)]
mod inflight_admin_tests;
#[cfg(test)]
mod inflight_space_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) async fn test_headers_for(state: &AppState, user_id: i64) -> HeaderMap {
    let mut user = sakka_db::users::find_by_id(&state.pool, user_id)
        .await
        .unwrap();
    if user.is_none() && user_id == 1 {
        let created = sakka_db::users::create(
            &state.pool,
            "fixture-operator",
            "test-hash",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        assert_eq!(created, user_id);
        user = sakka_db::users::find_by_id(&state.pool, user_id)
            .await
            .unwrap();
    }
    let user = user.expect("direct settings handler test needs a real admin user");
    assert_eq!(user.role, "admin");
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &token, user_id, 3600)
        .await
        .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    );
    headers
}

/// The credential write of `user` presenting a fresh session of its own, as
/// the router hands it to a user-scope handler.
#[cfg(test)]
pub(crate) async fn test_user_write(state: &AppState, user: AuthUser) -> WriteAuthority {
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &token, user.id, 3600)
        .await
        .unwrap();
    let hash = sakka_auth::sha256_hex(&token);
    WriteAuthority::for_test(user, Some(hash), super::policy::AuthLevel::Auth, None)
}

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
