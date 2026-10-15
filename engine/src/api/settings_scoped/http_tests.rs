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
