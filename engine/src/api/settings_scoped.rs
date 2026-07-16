//! GET-side assembly for the scoped settings API: turns the manifest plus
//! whichever store backs each setting (`Kv`, `Toml`, `SpaceColumn`,
//! `UserPref`) into one typed, scope-filtered response.
//!
//! `decode` here is the read-side dual of `settings_manifest::coerce`:
//! `coerce` turns an incoming JSON value into the canonical string a store
//! persists; `decode` turns that canonical string back into a JSON value on
//! the way out. Unlike `coerce`, `decode` never fails — a value that
//! predates a later type tightening, or was written by a path that bypassed
//! validation, still has to come back over the wire rather than 500 the
//! whole scope, so undecodable data degrades to a JSON string instead of
//! being rejected.

use std::collections::HashMap;

use sakka_content::config::SiteConfig;

use super::settings_manifest::{SettingFlag, SettingScope, SettingType, Store, MANIFEST};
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
#[derive(Debug, serde::Serialize)]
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
fn toml_field(key: &str, config: &SiteConfig) -> Option<String> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::settings::tests_support::admin_state;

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
}
