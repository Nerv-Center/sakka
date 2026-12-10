use super::*;
use crate::api::settings::tests_support::admin_state;

// ── every legacy instance field has a manifest entry ────────────────

/// Frozen copy of `UpdateSettings`' serde field names at the moment its
/// fields moved into the settings manifest. If a field existed on the
/// legacy struct, the manifest must carry it until the setting itself is
/// removed — dropping one here by accident would silently un-migrate a
/// setting no admin could then change. Removed on purpose since:
/// `default_role` (self-registered accounts are always regular users).
const LEGACY_UPDATE_SETTINGS_FIELDS: &[&str] = &[
    "title",
    "description",
    "default_theme",
    "posts_per_page",
    "locale",
    "date_format",
    "default_license",
    "default_visibility",
    "base_url",
    "editor_tinymist_lsp",
    "registration_open",
    "invite_ttl_hours",
    "admin_bar_style",
    "show_license_footer",
    "show_license_badge",
    "homepage_theme",
    "custom_snippets",
    "nav_links",
    "footer_text",
    "logo_url",
    "logo_position",
    "logo_size",
    "show_title",
    "crawler_policy",
    "crawler_seo_index",
    "crawler_ai_robots",
    "crawler_ai_403",
    "crawler_ai_xrobots",
    "crawler_honeypot",
    "crawler_tarpit",
    "ip_reputation_enabled",
    "ip_reputation_threshold",
    "abuseipdb_key",
    "crowdsec_url",
    "crowdsec_key",
    "block_tor",
    "block_vpn",
    "getipintel_email",
    "geoip_path",
    "geoip_blocked_countries",
    "geoip_allowed_countries",
    "mac_config",
    "media_convert_webp",
    "media_convert_avif",
    "media_convert_jxl",
    "media_convert_quality",
    "media_convert_video_thumbnails",
    "media_convert_video_normalize",
    "media_convert_video_optimize",
    "media_convert_video_crf",
    "media_convert_video_av1",
    "media_convert_video_max_height",
];

#[test]
fn every_legacy_field_has_a_manifest_entry() {
    for legacy in LEGACY_UPDATE_SETTINGS_FIELDS {
        assert!(
            MANIFEST
                .iter()
                .any(|d| d.scope == SettingScope::Instance && d.legacy_field == Some(*legacy)),
            "legacy UpdateSettings field '{legacy}' has no Instance-scope manifest entry",
        );
    }
}

// ── every legacy space field has a manifest entry ───────────────────

/// Frozen copy of the legacy per-space settings update's serde field
/// names, at the moment they moved into the settings manifest under
/// `SettingScope::Space`.
const LEGACY_SPACE_UPDATE_FIELDS: &[&str] = &[
    "name",
    "description",
    "visibility",
    "theme",
    "default_visibility",
    "default_license",
    "layout",
    "sections",
    "cover",
    "cover_remix_id",
    "cover_video",
    "card_label",
    "accent_color",
    "card_source",
    "card_animation",
];

#[test]
fn every_legacy_space_field_has_a_manifest_entry() {
    for legacy in LEGACY_SPACE_UPDATE_FIELDS {
        assert!(
            MANIFEST
                .iter()
                .any(|d| d.scope == SettingScope::Space && d.legacy_field == Some(*legacy)),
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
    // The theme settings must name a theme with a folder; the generic
    // `Str` sample below is "x".
    std::fs::create_dir_all(state.project_dir.join("themes/x")).unwrap();
    std::fs::create_dir_all(state.project_dir.join("media")).unwrap();
    std::fs::write(
        state.project_dir.join("media/photo.jpg"),
        crate::compiler_process::tests::support::test_png(64, 64),
    )
    .unwrap();

    sakka_db::spaces::insert(
        &state.pool,
        &sakka_db::spaces::SpaceRow {
            slug: "parity-space".into(),
            name: "Parity Space".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: None,
            visibility: "public".parse().unwrap(),
            default_visibility: None,
            default_license: None,
            sort_order: 0,
            backend_name: None,
            git_remote: None,
            cover_video: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
        },
    )
    .await
    .unwrap();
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
            // `base_url` must be an absolute http(s) URL with a host name.
            "base_url" => serde_json::json!("https://parity.example"),
            // `zero_or_min_allowance` takes 0 or at least 1 MiB; the
            // generic `UInt => 1` sample is below the minimum.
            "media.upload.default_allowance_bytes" => serde_json::json!(1_048_576),
            _ => match def.ty {
                SettingType::Bool => serde_json::json!(true),
                SettingType::UInt { .. } => serde_json::json!(1),
                SettingType::Int => serde_json::json!(1),
                SettingType::Float { .. } => serde_json::json!(0.5),
                SettingType::Str => serde_json::json!("x"),
                SettingType::Enum { allowed } => serde_json::json!(
                    allowed
                        .iter()
                        .find(|s| !s.is_empty())
                        .copied()
                        .unwrap_or("")
                ),
                SettingType::Json => serde_json::json!("[]"),
            },
        };
        match def.scope {
            SettingScope::Instance => {
                instance_patch.insert(def.key.to_string(), sample);
            }
            SettingScope::Space => {
                space_patch.insert(def.key.to_string(), sample);
            }
            SettingScope::User => {
                user_patch.insert(def.key.to_string(), sample);
            }
        }
    }

    let total_keys = instance_patch.len() + space_patch.len() + user_patch.len();
    assert_eq!(
        total_keys, 99,
        "round-trip coverage drifted from 99 keys (59 instance + 15 space + 25 user); \
         a manifest key was added or removed — update this pin once the new count is confirmed intentional",
    );

    // --- instance ---
    let _ = patch_instance_settings(
        crate::api::settings_scoped::test_headers_for(&state, auth_user.id).await,
        State(state.clone()),
        Extension(auth_user.clone()),
        Json(instance_patch.clone()),
    )
    .await
    .unwrap();
    let read = get_instance_settings(State(state.clone()), Extension(auth_user.clone()))
        .await
        .unwrap();
    for (key, expected) in &instance_patch {
        assert_eq!(
            read.0.settings.values.get(key),
            Some(expected),
            "instance key '{key}' did not round-trip"
        );
    }
    // `base_url`/`editor.tinymist_lsp` are `Store::Toml` — confirm the
    // write landed on `sakka.toml` itself, not just that `read_scope`'s
    // own TOML reader agrees with itself.
    let config = SiteConfig::load(&state.project_dir).unwrap();
    assert_eq!(
        config.base_url, "https://parity.example",
        "base_url must round-trip through sakka.toml directly"
    );
    assert!(
        config.editor.tinymist_lsp,
        "editor.tinymist_lsp must round-trip through sakka.toml directly"
    );

    // --- space ---
    let _ = patch_space_settings(
        State(state.clone()),
        Extension(auth_user.clone()),
        Path("parity-space".to_string()),
        Json(space_patch.clone()),
    )
    .await
    .unwrap();
    let read = get_space_settings(
        State(state.clone()),
        Extension(auth_user.clone()),
        Path("parity-space".to_string()),
    )
    .await
    .unwrap();
    for (key, expected) in &space_patch {
        assert_eq!(
            read.0.values.get(key),
            Some(expected),
            "space key '{key}' did not round-trip"
        );
    }

    // --- user ---
    let authority = crate::api::settings_scoped::test_user_write(&state, auth_user.clone()).await;
    let _ = patch_user_settings(State(state.clone()), authority, Json(user_patch.clone()))
        .await
        .unwrap();
    let read = get_user_settings(State(state), Extension(auth_user))
        .await
        .unwrap();
    for (key, expected) in &user_patch {
        assert_eq!(
            read.0.values.get(key),
            Some(expected),
            "user key '{key}' did not round-trip"
        );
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

    let secret_defs: Vec<_> = MANIFEST
        .iter()
        .filter(|d| d.has(SettingFlag::Secret))
        .collect();
    assert_eq!(
        secret_defs.len(),
        4,
        "secret-flagged manifest key count drifted — update this pin if intentional"
    );
    for def in &secret_defs {
        sakka_db::settings::set(&state.pool, def.key, &format!("sekrit-{}", def.key))
            .await
            .unwrap();
    }

    // Surface 1: the scoped settings API's own instance read, at its
    // most permissive (`include_private = true` — what an authenticated
    // admin sees).
    let scope = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
    let scope_dump = serde_json::to_string(&scope.values).unwrap();
    for def in &secret_defs {
        assert!(
            scope.values.get(def.key).is_none(),
            "'{}' leaked into read_scope(Instance).values",
            def.key
        );
    }
    assert!(
        !scope_dump.contains("sekrit-"),
        "a secret value leaked into read_scope values: {scope_dump}"
    );

    // Surface 2: the legacy public `GET /settings` handler's
    // runtime_settings — still live, still the SPA's login-page data
    // source, and reachable by anonymous callers.
    let resp = crate::api::settings::get_settings(
        State(state.clone()),
        axum::http::HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();
    let runtime_dump = serde_json::to_string(&resp.0.runtime_settings).unwrap();
    for def in &secret_defs {
        assert!(
            !resp.0.runtime_settings.contains_key(def.key),
            "'{}' leaked into get_settings' runtime_settings",
            def.key
        );
    }
    assert!(
        !runtime_dump.contains("sekrit-"),
        "a secret value leaked into get_settings runtime_settings: {runtime_dump}"
    );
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

    let secret_defs: Vec<_> = MANIFEST
        .iter()
        .filter(|d| d.has(SettingFlag::Secret))
        .collect();
    for def in &secret_defs {
        sakka_db::settings::set(&state.pool, def.key, &format!("sekrit-{}", def.key))
            .await
            .unwrap();
    }

    let export = crate::api::settings::export_settings(State(state.clone()))
        .await
        .unwrap();
    for def in &secret_defs {
        assert!(
            !export.0.settings.contains_key(def.key),
            "'{}' leaked into export_settings.settings",
            def.key
        );
        assert!(
            !export.0.infra.contains_key(def.key),
            "'{}' leaked into export_settings.infra",
            def.key
        );
        assert!(
            !export.0.extra.contains_key(def.key),
            "'{}' leaked into export_settings.extra",
            def.key
        );
    }
    // Whole-document check: serializes the full `SettingsExport`, not
    // just `.settings`, so a leak into `.infra`/`.extra` (or a field
    // added later this test doesn't yet know to check by name) still
    // fails it.
    let dump = serde_json::to_string(&export.0).unwrap();
    assert!(
        !dump.contains("sekrit-"),
        "a secret value leaked into the export: {dump}"
    );
}

// ── restart-flagged keys are the ones read only at startup ──────────

/// `base_url` feeds the passkey relying party, CORS and the public base
/// URL, all set up at startup. The other `Store::Toml` key,
/// `editor.tinymist_lsp`, is read on every editor connection.
#[test]
fn restart_flagged_keys_are_the_ones_read_only_at_startup() {
    let restart_keys: std::collections::BTreeSet<&str> = MANIFEST
        .iter()
        .filter(|d| d.has(SettingFlag::RestartRequired))
        .map(|d| d.key)
        .collect();
    let expected: std::collections::BTreeSet<&str> = ["base_url"].into_iter().collect();
    assert_eq!(restart_keys, expected);
}

// ── AdminPrivate is Instance-only ────────────────────────────────────

/// `AdminPrivate` is the third instance-only access flag, alongside
/// `Secret`/`RestartRequired` (see `settings_manifest.rs`'s own
/// `secrets_and_restart_are_instance_only`, which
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
        &state.pool,
        "garbage-prefs-user",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();

    // font-size is UInt, split-ratio is Float — "not-a-number" parses as neither.
    sakka_db::user_preferences::set(&state.pool, user_id, "font-size", "not-a-number")
        .await
        .unwrap();
    sakka_db::user_preferences::set(&state.pool, user_id, "split-ratio", "not-a-number")
        .await
        .unwrap();

    let s = read_scope(&state, ScopeRef::User(user_id), false)
        .await
        .unwrap();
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
        &state.pool,
        "wire-shape-user",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let auth_user = AuthUser {
        id: user_id,
        username: "wire-shape-user".to_string(),
        role: "author".to_string(),
    };

    let get_resp = get_user_settings(State(state.clone()), Extension(auth_user.clone()))
        .await
        .unwrap();
    let get_json = serde_json::to_value(&get_resp.0).unwrap();
    assert!(
        get_json.as_object().unwrap().get("secrets_set").is_none(),
        "GET /settings/user wire shape must omit 'secrets_set' entirely, not serialize it as null: {get_json}",
    );

    let mut patch = serde_json::Map::new();
    patch.insert("vim-mode".to_string(), serde_json::json!(true));
    let authority = crate::api::settings_scoped::test_user_write(&state, auth_user).await;
    let patch_resp = patch_user_settings(State(state), authority, Json(patch))
        .await
        .unwrap();
    let patch_json = serde_json::to_value(&patch_resp.0).unwrap();
    assert!(
        patch_json.as_object().unwrap().get("secrets_set").is_none(),
        "PATCH /settings/user wire shape must omit 'secrets_set' entirely, not serialize it as null: {patch_json}",
    );
}
