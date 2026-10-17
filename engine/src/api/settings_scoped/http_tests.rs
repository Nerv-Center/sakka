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
async fn patch_instance(
    state: &Arc<AppState>,
    pairs: &[(&str, serde_json::Value)],
) -> PatchResponse {
    patch_instance_settings(
        State(state.clone()),
        Extension(admin_auth()),
        Json(patch_body(pairs)),
    )
    .await
    .unwrap()
    .0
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
        &state.pool,
        "author-user",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    AuthUser {
        id: user_id,
        username: "author-user".to_string(),
        role: "author".to_string(),
    }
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
        &state.pool,
        "real-admin",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    AuthUser {
        id: user_id,
        username: "real-admin".to_string(),
        role: "admin".to_string(),
    }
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
    )
    .await
    .unwrap();

    assert_eq!(
        resp.0.settings.values["site.title"],
        serde_json::json!("New")
    );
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
        Json(patch_body(&[(
            "site.default_visibility",
            serde_json::json!(""),
        )])),
    )
    .await
    .unwrap();

    assert_eq!(
        resp.0.settings.values["site.default_visibility"],
        serde_json::json!("")
    );

    // A genuine second GET (not just the PATCH's own re-read) confirms
    // the empty value is durably stored, not merely tolerated in the
    // PATCH response.
    let read = get_instance_settings(State(state), Extension(admin_auth()))
        .await
        .unwrap();
    assert_eq!(
        read.0.values["site.default_visibility"],
        serde_json::json!(""),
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
    )
    .await
    .unwrap();

    assert_eq!(resp.0.restart_required, vec!["base_url".to_string()]);
    assert_eq!(
        resp.0.settings.values["base_url"],
        serde_json::json!("https://x")
    );
}

#[tokio::test]
async fn patch_instance_settings_bad_key_rejected_with_400() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    let err = patch_instance_settings(
        State(state),
        Extension(admin_auth()),
        Json(patch_body(&[("not.a.real.key", serde_json::json!("x"))])),
    )
    .await
    .unwrap_err();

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
    )
    .await
    .unwrap();

    let log = sakka_db::audit::list(&state.pool, 10, 0).await.unwrap();
    assert!(
        log.iter()
            .any(|e| e.action == sakka_db::audit::actions::SETTINGS_UPDATE
                && e.user_id == Some(admin_id)),
        "instance PATCH must write a settings.update audit entry for the acting admin",
    );
}

#[tokio::test]
async fn get_instance_settings_includes_private_keys_and_secrets_set() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::settings::set(&state.pool, "registration_open", "true")
        .await
        .unwrap();

    let resp = get_instance_settings(State(state), Extension(admin_auth()))
        .await
        .unwrap();

    assert_eq!(
        resp.0.values.get("registration_open"),
        Some(&serde_json::json!(true)),
        "instance GET is Admin-gated, so include_private=true — AdminPrivate keys must show"
    );
    assert!(
        resp.0.secrets_set.is_some(),
        "instance GET must carry the secrets-set fingerprint map"
    );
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
    sakka_db::settings::set(&state.pool, "security.mac_config", custom)
        .await
        .unwrap();

    // Surface 1: the legacy `GET /settings` handler's `runtime_settings`
    // — the exact field `SecuritySettings.vue`'s `loadSettings` reads.
    let headers = bearer_for(&state, "mac-config-reader", sakka_db::users::Role::Admin).await;
    let legacy = crate::api::settings::get_settings(State(state.clone()), headers)
        .await
        .unwrap();
    assert_eq!(
        legacy
            .0
            .runtime_settings
            .get("security.mac_config")
            .map(String::as_str),
        Some(custom),
        "an authenticated admin must read the real stored MAC policy back, not see it stripped to absent",
    );

    // Surface 2: the scoped instance GET (`AdminPrivate` + `include_private
    // = true`, the same gate `registration_open` uses).
    let scoped = get_instance_settings(State(state), Extension(admin_auth()))
        .await
        .unwrap();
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
        Json(patch_body(&[(
            "security.mac_config",
            serde_json::json!(custom),
        )])),
    )
    .await
    .unwrap();
    assert_eq!(
        resp.0.settings.values["security.mac_config"],
        serde_json::json!(custom)
    );

    let read = get_instance_settings(State(state.clone()), Extension(admin_auth()))
        .await
        .unwrap();
    assert_eq!(
        read.0.values["security.mac_config"],
        serde_json::json!(custom),
        "a genuine second GET must reflect the PATCHed value, not just the PATCH's own echo"
    );

    let err = patch_instance_settings(
        State(state),
        Extension(admin_auth()),
        Json(patch_body(&[(
            "security.mac_config",
            serde_json::json!("not valid json"),
        )])),
    )
    .await
    .unwrap_err();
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
    )
    .await
    .unwrap();

    assert_eq!(resp.0.settings.values["vim-mode"], serde_json::json!(true));
    assert!(
        resp.0.restart_required.is_empty(),
        "user settings never require a restart"
    );

    // Persisted under the caller's own id — not fabricated, not another user's row.
    let stored = sakka_db::user_preferences::get(&state.pool, user_id, "vim-mode")
        .await
        .unwrap();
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
        Json(patch_body(&[
            ("word-wrap", serde_json::json!("1")),
            ("vim-mode", serde_json::json!("0")),
        ])),
    )
    .await
    .unwrap();

    assert_eq!(resp.0.settings.values["word-wrap"], serde_json::json!("1"));
    assert_eq!(resp.0.settings.values["vim-mode"], serde_json::json!("0"));

    // A genuine second GET (not just the PATCH's own re-read) confirms
    // the legacy strings are durably stored, not merely tolerated in the
    // PATCH response.
    let read = get_user_settings(State(state), Extension(auth_user))
        .await
        .unwrap();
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
    )
    .await
    .unwrap_err();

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
    )
    .await
    .unwrap();

    let log = sakka_db::audit::list(&state.pool, 10, 0).await.unwrap();
    assert!(
        log.is_empty(),
        "user-scope PATCH must not audit — parity with today's preferences endpoint"
    );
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

    let get_resp = get_user_settings(State(state.clone()), Extension(auth_user.clone()))
        .await
        .unwrap();
    assert!(
        get_resp.0.secrets_set.is_none(),
        "user scope GET must never carry secrets_set"
    );

    let patch_resp = patch_user_settings(
        State(state),
        Extension(auth_user),
        Json(patch_body(&[("vim-mode", serde_json::json!(true))])),
    )
    .await
    .unwrap();
    assert!(
        patch_resp.0.settings.secrets_set.is_none(),
        "user scope PATCH response must never carry secrets_set"
    );
}

// ── space scope ────────────────────────────────────────────────

/// Seed a space DB row with a couple of pre-set nullable columns so a
/// later patch has something meaningful to overwrite/clear.
async fn seed_space(state: &AppState, slug: &str) {
    sakka_db::spaces::insert(
        &state.pool,
        &sakka_db::spaces::SpaceRow {
            slug: slug.into(),
            name: slug.into(),
            description: Some("Old desc".into()),
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: Some("CC-BY".into()),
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
    )
    .await
    .unwrap();

    assert_eq!(
        resp.0.settings.values["description"],
        serde_json::json!("d")
    );
    assert!(
        resp.0.settings.values.get("default_license").is_none(),
        "null-cleared default_license must be absent from the response, not JSON null"
    );
    assert!(
        resp.0.restart_required.is_empty(),
        "space settings never require a restart"
    );

    // Re-read (not just an echo of the PATCH response) confirms persistence.
    let read = get_space_settings(
        State(state),
        Extension(admin_auth()),
        Path("blog".to_string()),
    )
    .await
    .unwrap();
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
    sakka_db::spaces::insert(
        &state.pool,
        &sakka_db::spaces::SpaceRow {
            slug: "blog".into(),
            name: "blog".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: Some(99),
            visibility: "public".into(),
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

    let resp = patch_space_settings(
        State(state.clone()),
        Extension(admin_auth()),
        Path("blog".to_string()),
        Json(patch_body(&[("cover_remix_id", serde_json::json!(0))])),
    )
    .await
    .unwrap();

    assert!(
        resp.0.settings.values.get("cover_remix_id").is_none(),
        "cover_remix_id: 0 must clear, not echo back Some(0)"
    );

    // Direct row read: the column itself must be NULL, not the integer 0.
    let row = sakka_db::spaces::get(&state.pool, "blog")
        .await
        .unwrap()
        .unwrap();
    assert!(
        row.cover_remix_id.is_none(),
        "cover_remix_id column must be NULL after a 0 patch, matching the legacy \
         handler's `<= 0 => None` contract"
    );

    // Genuine second GET (not just the PATCH's own re-read) confirms the
    // clear is durably stored, not merely reflected in the PATCH response.
    let read = get_space_settings(
        State(state),
        Extension(admin_auth()),
        Path("blog".to_string()),
    )
    .await
    .unwrap();
    assert!(
        read.0.values.get("cover_remix_id").is_none(),
        "cleared cover_remix_id must be absent from the scoped GET, not JSON 0"
    );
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

    assert!(
        !tmp.path().join(".git").exists(),
        "no commit has been enqueued yet — the repo must not exist before the PATCH"
    );

    let _ = patch_space_settings(
        State(state),
        Extension(admin_auth()),
        Path("blog".to_string()),
        Json(patch_body(&[(
            "description",
            serde_json::json!("triggers rebuild"),
        )])),
    )
    .await
    .unwrap();

    assert!(
        tmp.path().join(".git").exists(),
        "space settings PATCH must enqueue a commit — the site otherwise silently \
         never picks up the change (commit_queue.commit(..).await only returns after \
         the queue's flush loop has actually run against project_dir)"
    );
}

#[tokio::test]
async fn get_space_settings_unknown_space_404() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let err = get_space_settings(
        State(state),
        Extension(admin_auth()),
        Path("nope".to_string()),
    )
    .await
    .unwrap_err();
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
    )
    .await
    .unwrap_err();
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
    )
    .await
    .unwrap();

    let log = sakka_db::audit::list(&state.pool, 10, 0).await.unwrap();
    assert!(
        log.iter()
            .any(|e| e.action == sakka_db::audit::actions::SPACE_UPDATE
                && e.user_id == Some(admin_id)
                && e.resource_type.as_deref() == Some("space")
                && e.resource_id.as_deref() == Some("blog")),
        "space PATCH must write a space.update audit entry scoped to the space slug, \
         mirroring the legacy PUT /spaces/{{slug}}/settings handler",
    );
}

#[tokio::test]
async fn space_scope_responses_never_populate_secrets_set() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    seed_space(&state, "blog").await;

    let get_resp = get_space_settings(
        State(state.clone()),
        Extension(admin_auth()),
        Path("blog".to_string()),
    )
    .await
    .unwrap();
    assert!(
        get_resp.0.secrets_set.is_none(),
        "space scope GET must never carry secrets_set"
    );

    let patch_resp = patch_space_settings(
        State(state),
        Extension(admin_auth()),
        Path("blog".to_string()),
        Json(patch_body(&[("description", serde_json::json!("x"))])),
    )
    .await
    .unwrap();
    assert!(
        patch_resp.0.settings.secrets_set.is_none(),
        "space scope PATCH response must never carry secrets_set"
    );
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
        Json(SecretBody {
            value: "sk-super-secret".to_string(),
        }),
    )
    .await
    .unwrap();

    assert_eq!(
        resp.0.secrets_set.as_ref().unwrap()["security.abuseipdb_key"],
        true
    );
    assert!(
        resp.0.values.get("security.abuseipdb_key").is_none(),
        "the secret value must never appear in `values`"
    );

    let stored = sakka_db::settings::get(&state.pool, "security.abuseipdb_key")
        .await
        .unwrap();
    assert_eq!(
        stored.as_deref(),
        Some("sk-super-secret"),
        "the raw KV row must equal the PUT input value exactly"
    );
}

#[tokio::test]
async fn delete_instance_secret_clears_value_and_kv_row() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::settings::set(&state.pool, "security.abuseipdb_key", "sk-to-delete")
        .await
        .unwrap();

    let resp = delete_instance_secret(
        State(state.clone()),
        Extension(admin_auth()),
        Path("security.abuseipdb_key".to_string()),
    )
    .await
    .unwrap();

    assert_eq!(
        resp.0.secrets_set.as_ref().unwrap()["security.abuseipdb_key"],
        false
    );
    assert!(
        sakka_db::settings::get(&state.pool, "security.abuseipdb_key")
            .await
            .unwrap()
            .is_none(),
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
        Json(SecretBody {
            value: "nope".to_string(),
        }),
    )
    .await
    .unwrap_err();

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
        Json(SecretBody {
            value: "x".to_string(),
        }),
    )
    .await
    .unwrap_err();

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
        Json(SecretBody {
            value: "x".to_string(),
        }),
    )
    .await
    .unwrap_err();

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

    let err = delete_instance_secret(
        State(state.clone()),
        Extension(admin_auth()),
        Path("site.title".to_string()),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);

    let err = delete_instance_secret(
        State(state.clone()),
        Extension(admin_auth()),
        Path("not.a.real.key".to_string()),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);

    let err = delete_instance_secret(
        State(state),
        Extension(admin_auth()),
        Path("crawler.canary_secret".to_string()),
    )
    .await
    .unwrap_err();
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
        Json(SecretBody {
            value: "{}".to_string(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    assert!(err.1.contains("not a secret"), "{}", err.1);

    let err = delete_instance_secret(
        State(state.clone()),
        Extension(admin_auth()),
        Path("security.mac_config".to_string()),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    assert!(err.1.contains("not a secret"), "{}", err.1);

    assert!(
        sakka_db::settings::get(&state.pool, "security.mac_config")
            .await
            .unwrap()
            .is_none(),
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
        Json(SecretBody {
            value: secret_value.to_string(),
        }),
    )
    .await
    .unwrap();

    let serialized = serde_json::to_value(&resp.0).unwrap();
    let stringified = serde_json::to_string(&serialized).unwrap();
    assert!(
        !stringified.contains(secret_value),
        "the secret value must never appear anywhere in the serialized response: {stringified}"
    );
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
        Json(SecretBody {
            value: secret_value.to_string(),
        }),
    )
    .await
    .unwrap();

    let log = sakka_db::audit::list(&state.pool, 10, 0).await.unwrap();
    let entry = log.iter().find(|e| {
        e.action == sakka_db::audit::actions::SETTINGS_UPDATE && e.user_id == Some(admin_id)
    });
    assert!(
        entry.is_some(),
        "PUT must write a settings.update audit entry for the acting admin"
    );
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
    assert!(
        !row_debug.contains(secret_value),
        "audit row must never contain the secret value: {row_debug}"
    );
}

#[tokio::test]
async fn delete_instance_secret_audits_the_write() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::settings::set(&state.pool, "security.abuseipdb_key", "sk-to-delete")
        .await
        .unwrap();
    let auth_user = real_admin_auth(&state).await;
    let admin_id = auth_user.id;

    let _ = delete_instance_secret(
        State(state.clone()),
        Extension(auth_user),
        Path("security.abuseipdb_key".to_string()),
    )
    .await
    .unwrap();

    let log = sakka_db::audit::list(&state.pool, 10, 0).await.unwrap();
    let entry = log.iter().find(|e| {
        e.action == sakka_db::audit::actions::SETTINGS_UPDATE && e.user_id == Some(admin_id)
    });
    assert!(
        entry.is_some(),
        "DELETE must write a settings.update audit entry for the acting admin"
    );
    let entry = entry.unwrap();
    assert_eq!(entry.resource_type.as_deref(), Some("setting"));
    assert_eq!(
        entry.resource_id.as_deref(),
        Some("security.abuseipdb_key"),
        "DELETE must record which key was cleared, for incident attribution"
    );
}

mod reputation;
