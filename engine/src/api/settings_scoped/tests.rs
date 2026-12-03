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
    sakka_db::settings::set(&state.pool, "security.abuseipdb_key", "sk-123")
        .await
        .unwrap();
    sakka_db::settings::set(&state.pool, "site.posts_per_page", "12")
        .await
        .unwrap();
    let s = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
    assert!(s.values.get("security.abuseipdb_key").is_none());
    assert!(s.secrets_set.as_ref().unwrap()["security.abuseipdb_key"]);
    assert_eq!(s.values["site.posts_per_page"], serde_json::json!(12));
}

#[tokio::test]
async fn instance_read_hides_private_without_flag() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::settings::set(&state.pool, "registration_open", "true")
        .await
        .unwrap();
    let s = read_scope(&state, ScopeRef::Instance, false).await.unwrap();
    assert!(
        s.values.get("registration_open").is_none(),
        "registration_open must be absent when include_private=false"
    );
}

#[tokio::test]
async fn instance_read_shows_private_with_flag() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::settings::set(&state.pool, "registration_open", "true")
        .await
        .unwrap();
    let s = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
    assert_eq!(
        s.values.get("registration_open"),
        Some(&serde_json::json!(true))
    );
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
    sakka_db::settings::set(&state.pool, "site.show_license_footer", "yes")
        .await
        .unwrap();
    let s = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
    assert_eq!(
        s.values["site.show_license_footer"],
        serde_json::json!("yes")
    );
}

#[tokio::test]
async fn instance_read_internal_key_never_exposed_even_with_private_flag() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::settings::set(&state.pool, "crawler.canary_secret", "topsecret")
        .await
        .unwrap();
    let s = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
    assert!(s.values.get("crawler.canary_secret").is_none());
    assert!(
        !s.secrets_set
            .as_ref()
            .unwrap()
            .contains_key("crawler.canary_secret"),
        "Internal keys must not leak even an 'is it set' existence flag"
    );
}

#[tokio::test]
async fn instance_read_secret_present_but_empty_counts_as_unset() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::settings::set(&state.pool, "security.abuseipdb_key", "")
        .await
        .unwrap();
    let s = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
    assert!(!s.secrets_set.as_ref().unwrap()["security.abuseipdb_key"]);
}

#[tokio::test]
async fn instance_read_secret_never_written_is_false_not_absent() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let s = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
    let secrets_set = s.secrets_set.as_ref().unwrap();
    assert!(
        secrets_set.contains_key("security.crowdsec_key"),
        "never-written secret still gets a map entry"
    );
    assert!(!secrets_set["security.crowdsec_key"]);
}

// ── space scope ─────────────────────────────────────────────────

#[tokio::test]
async fn space_read_not_found_returns_404() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let err = read_scope(&state, ScopeRef::Space("nope"), false)
        .await
        .unwrap_err();
    assert_eq!(err.status(), axum::http::StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn space_read_none_columns_absent_required_name_present() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::spaces::insert(
        &state.pool,
        &sakka_db::spaces::SpaceRow {
            slug: "blog".into(),
            name: "Blog".into(),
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

    let s = read_scope(&state, ScopeRef::Space("blog"), false)
        .await
        .unwrap();
    assert_eq!(s.values["name"], serde_json::json!("Blog"));
    assert_eq!(s.values["visibility"], serde_json::json!("public"));
    assert!(
        s.values.get("description").is_none(),
        "NULL column must be absent, not null"
    );
    assert!(
        s.values.get("theme").is_none(),
        "no assignment -> theme absent"
    );
    assert!(s.values.get("cover_remix_id").is_none());
    assert!(s.secrets_set.is_none());
}

#[tokio::test]
async fn space_read_theme_from_assignment_and_typed_columns() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::spaces::insert(
        &state.pool,
        &sakka_db::spaces::SpaceRow {
            slug: "photos".into(),
            name: "Photos".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections_json: Some("[]".into()),
            cover: None,
            cover_remix_id: Some(7),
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
    sakka_db::theme_assignments::set(&state.pool, "space.photos", "dark")
        .await
        .unwrap();

    let s = read_scope(&state, ScopeRef::Space("photos"), false)
        .await
        .unwrap();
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
        &state.pool,
        "prefs-user",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::user_preferences::set(&state.pool, user_id, "vim-mode", "true")
        .await
        .unwrap();
    sakka_db::user_preferences::set(&state.pool, user_id, "junk-key", "x")
        .await
        .unwrap();

    let s = read_scope(&state, ScopeRef::User(user_id), false)
        .await
        .unwrap();
    assert_eq!(s.values.get("vim-mode"), Some(&serde_json::json!(true)));
    assert!(
        s.values.get("junk-key").is_none(),
        "unknown stored keys are not settings"
    );
    assert_eq!(s.values.len(), 1);
    assert!(s.secrets_set.is_none());
}

#[tokio::test]
async fn user_read_empty_when_no_prefs_set() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let user_id = sakka_db::users::create(
        &state.pool,
        "fresh-user",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let s = read_scope(&state, ScopeRef::User(user_id), false)
        .await
        .unwrap();
    assert!(s.values.is_empty());
}

// ── apply engine (PATCH write side) ───────────────────────────────

#[tokio::test]
async fn geoip_path_round_trips() {
    // The dead-field regression: a value that can be written but never read
    // back. A value written through the scoped PATCH API must come back out
    // through the scoped GET API.
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    let entries = patch_of(
        SettingScope::Instance,
        &[("geoip.mmdb_path", serde_json::json!("/tmp/geo.mmdb"))],
    );
    apply_patch(&state, ScopeRef::Instance, entries)
        .await
        .unwrap();

    let s = read_scope(&state, ScopeRef::Instance, true).await.unwrap();
    assert_eq!(
        s.values["geoip.mmdb_path"],
        serde_json::json!("/tmp/geo.mmdb")
    );
}

#[tokio::test]
async fn toml_keys_write_config() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    let entries = patch_of(
        SettingScope::Instance,
        &[("base_url", serde_json::json!("https://x.example"))],
    );
    apply_patch(&state, ScopeRef::Instance, entries)
        .await
        .unwrap();

    let config = SiteConfig::load(&state.project_dir).unwrap();
    assert_eq!(config.base_url, "https://x.example");
}

/// A mixed patch must not let the `Kv` batch and the `Toml` save step on
/// each other — each store gets exactly the keys it owns.
#[tokio::test]
async fn toml_and_kv_keys_in_one_patch_both_persist() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    let entries = patch_of(
        SettingScope::Instance,
        &[
            ("base_url", serde_json::json!("https://mixed.example")),
            ("site.title", serde_json::json!("Mixed Patch")),
        ],
    );
    apply_patch(&state, ScopeRef::Instance, entries)
        .await
        .unwrap();

    let config = SiteConfig::load(&state.project_dir).unwrap();
    assert_eq!(config.base_url, "https://mixed.example");
    assert_eq!(
        sakka_db::settings::get(&state.pool, "site.title")
            .await
            .unwrap()
            .as_deref(),
        Some("Mixed Patch"),
    );
}

#[tokio::test]
async fn space_null_clears_override_and_theme_hits_assignments() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::spaces::insert(
        &state.pool,
        &sakka_db::spaces::SpaceRow {
            slug: "blog".into(),
            name: "Blog".into(),
            description: Some("Old desc".into()),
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

    // `null` clears a plain Option<String> column back to NULL.
    let entries = patch_of(
        SettingScope::Space,
        &[("description", serde_json::Value::Null)],
    );
    apply_patch(&state, ScopeRef::Space("blog"), entries)
        .await
        .unwrap();
    let row = sakka_db::spaces::get(&state.pool, "blog")
        .await
        .unwrap()
        .unwrap();
    assert!(
        row.description.is_none(),
        "null must clear description to NULL"
    );

    // `theme` isn't a spaces column — a non-null value hits theme_assignments.
    std::fs::create_dir_all(state.project_dir.join("themes/plain")).unwrap();
    let entries = patch_of(
        SettingScope::Space,
        &[("theme", serde_json::json!("plain"))],
    );
    apply_patch(&state, ScopeRef::Space("blog"), entries)
        .await
        .unwrap();
    assert_eq!(
        sakka_db::theme_assignments::get(&state.pool, "space.blog")
            .await
            .unwrap(),
        Some("plain".to_string()),
    );
    // The row's own `theme` column must stay untouched (still NULL) —
    // confirms the write really went to theme_assignments, not the row.
    let row = sakka_db::spaces::get(&state.pool, "blog")
        .await
        .unwrap()
        .unwrap();
    assert!(row.theme.is_none());

    // `theme: null` deletes the assignment row entirely.
    let entries = patch_of(SettingScope::Space, &[("theme", serde_json::Value::Null)]);
    apply_patch(&state, ScopeRef::Space("blog"), entries)
        .await
        .unwrap();
    assert_eq!(
        sakka_db::theme_assignments::get(&state.pool, "space.blog")
            .await
            .unwrap(),
        None,
        "null must delete the theme_assignments row",
    );
}

/// A space's `theme` setting must name a theme with a folder under
/// `themes/`, like an assignment made on the theme page. A refused patch
/// keeps the stored assignment; an empty value clears it.
#[tokio::test]
async fn space_theme_must_name_an_existing_theme() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    std::fs::create_dir_all(state.project_dir.join("themes/harbour")).unwrap();
    sakka_db::spaces::insert(
        &state.pool,
        &sakka_db::spaces::SpaceRow {
            slug: "blog".into(),
            name: "Blog".into(),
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
    let assigned = || async {
        sakka_db::theme_assignments::get(&state.pool, "space.blog")
            .await
            .unwrap()
    };
    let patch = |theme: &str| {
        apply_patch(
            &state,
            ScopeRef::Space("blog"),
            patch_of(SettingScope::Space, &[("theme", serde_json::json!(theme))]),
        )
    };

    patch("harbour").await.unwrap();
    assert_eq!(assigned().await.as_deref(), Some("harbour"));

    let err = patch("missing").await.unwrap_err();
    assert_eq!(err.status(), axum::http::StatusCode::BAD_REQUEST);
    assert_eq!(err.1, "Theme 'missing' does not exist");
    assert_eq!(assigned().await.as_deref(), Some("harbour"));

    patch("").await.unwrap();
    assert_eq!(
        assigned().await,
        None,
        "an empty theme clears the assignment"
    );
}

#[tokio::test]
async fn crawler_flags_require_custom_policy() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    // A crawler.* flag with no crawler.policy in the patch, and none
    // stored yet either — rejected.
    let entries = patch_of(
        SettingScope::Instance,
        &[("crawler.seo_index", serde_json::json!(true))],
    );
    let err = apply_patch(&state, ScopeRef::Instance, entries)
        .await
        .unwrap_err();
    assert_eq!(err.status(), axum::http::StatusCode::BAD_REQUEST);
    assert!(
        sakka_db::settings::get(&state.pool, "crawler.seo_index")
            .await
            .unwrap()
            .is_none(),
        "a rejected patch must not persist anything",
    );

    // The same flag alongside crawler.policy = "custom" in the same
    // patch is accepted.
    let entries = patch_of(
        SettingScope::Instance,
        &[
            ("crawler.seo_index", serde_json::json!(true)),
            ("crawler.policy", serde_json::json!("custom")),
        ],
    );
    apply_patch(&state, ScopeRef::Instance, entries)
        .await
        .unwrap();
    assert_eq!(
        sakka_db::settings::get(&state.pool, "crawler.seo_index")
            .await
            .unwrap()
            .as_deref(),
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
    sakka_db::settings::set(&state.pool, "crawler.policy", "custom")
        .await
        .unwrap();

    let entries = patch_of(
        SettingScope::Instance,
        &[("crawler.tarpit", serde_json::json!(true))],
    );
    apply_patch(&state, ScopeRef::Instance, entries)
        .await
        .unwrap();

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

    let entries = patch_of(
        SettingScope::Instance,
        &[("site.custom_snippets", serde_json::json!(snippets))],
    );
    apply_patch(&state, ScopeRef::Instance, entries)
        .await
        .unwrap();

    let stored = sakka_db::settings::get(&state.pool, "site.custom_snippets")
        .await
        .unwrap()
        .unwrap();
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

    let entries = patch_of(
        SettingScope::Instance,
        &[("site.custom_snippets", serde_json::json!(snippets))],
    );
    apply_patch(&state, ScopeRef::Instance, entries)
        .await
        .unwrap();

    let stored = sakka_db::settings::get(&state.pool, "site.custom_snippets")
        .await
        .unwrap()
        .unwrap();
    let parsed: Vec<serde_json::Value> = serde_json::from_str(&stored).unwrap();
    assert_eq!(
        parsed.len(),
        2,
        "js snippets are kept once allow_custom_js is true"
    );
}

#[tokio::test]
async fn space_apply_not_found_returns_404() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let entries = patch_of(
        SettingScope::Space,
        &[("description", serde_json::json!("hi"))],
    );
    let err = apply_patch(&state, ScopeRef::Space("nope"), entries)
        .await
        .unwrap_err();
    assert_eq!(err.status(), axum::http::StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn space_apply_name_and_visibility_plain_assign() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::spaces::insert(
        &state.pool,
        &sakka_db::spaces::SpaceRow {
            slug: "blog".into(),
            name: "Blog".into(),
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

    let entries = patch_of(
        SettingScope::Space,
        &[
            ("name", serde_json::json!("New Name")),
            ("visibility", serde_json::json!("private")),
        ],
    );
    apply_patch(&state, ScopeRef::Space("blog"), entries)
        .await
        .unwrap();

    let row = sakka_db::spaces::get(&state.pool, "blog")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.name, "New Name");
    assert_eq!(row.visibility.as_str(), "private");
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
    sakka_db::spaces::insert(
        &state.pool,
        &sakka_db::spaces::SpaceRow {
            slug: "blog".into(),
            name: "Blog".into(),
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

    let entries = vec![ValidatedEntry {
        def: find(SettingScope::Space, "visibility").unwrap(),
        value: None,
    }];
    let err = apply_patch(&state, ScopeRef::Space("blog"), entries)
        .await
        .unwrap_err();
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
    sakka_db::spaces::insert(
        &state.pool,
        &sakka_db::spaces::SpaceRow {
            slug: "blog".into(),
            name: "Blog".into(),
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

    let mut m = serde_json::Map::new();
    m.insert("theme".into(), serde_json::json!("some-theme"));
    m.insert("visibility".into(), serde_json::Value::Null);
    let err = validate_patch(SettingScope::Space, &m).unwrap_err();
    assert!(err.contains("visibility"), "{err}");

    // Nothing persisted: validation rejected the whole patch before
    // apply_space (and its in-loop theme_assignments write) ever ran.
    assert_eq!(
        sakka_db::theme_assignments::get(&state.pool, "space.blog")
            .await
            .unwrap(),
        None
    );
    let row = sakka_db::spaces::get(&state.pool, "blog")
        .await
        .unwrap()
        .unwrap();
    assert!(row.theme.is_none());
    assert_eq!(row.visibility.as_str(), "public");
}

#[tokio::test]
async fn space_apply_cover_remix_id_round_trips() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::spaces::insert(
        &state.pool,
        &sakka_db::spaces::SpaceRow {
            slug: "photos".into(),
            name: "Photos".into(),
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

    let entries = patch_of(
        SettingScope::Space,
        &[("cover_remix_id", serde_json::json!(42))],
    );
    apply_patch(&state, ScopeRef::Space("photos"), entries)
        .await
        .unwrap();
    let row = sakka_db::spaces::get(&state.pool, "photos")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.cover_remix_id, Some(42));

    let entries = patch_of(
        SettingScope::Space,
        &[("cover_remix_id", serde_json::Value::Null)],
    );
    apply_patch(&state, ScopeRef::Space("photos"), entries)
        .await
        .unwrap();
    let row = sakka_db::spaces::get(&state.pool, "photos")
        .await
        .unwrap()
        .unwrap();
    assert!(row.cover_remix_id.is_none());
}

#[tokio::test]
async fn user_scope_apply_round_trips() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let user_id = sakka_db::users::create(
        &state.pool,
        "prefs-user",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();

    let entries = patch_of(
        SettingScope::User,
        &[
            ("vim-mode", serde_json::json!(true)),
            ("font-size", serde_json::json!(16)),
        ],
    );
    let authority = test_user_write(
        &state,
        AuthUser {
            id: user_id,
            username: "prefs-user".into(),
            role: "author".into(),
        },
    )
    .await;
    let mut write = authority.begin(&state).await.unwrap();
    apply_user(&mut write, entries).await.unwrap();
    write.commit().await.unwrap();

    let s = read_scope(&state, ScopeRef::User(user_id), false)
        .await
        .unwrap();
    assert_eq!(s.values["vim-mode"], serde_json::json!(true));
    assert_eq!(s.values["font-size"], serde_json::json!(16));
}
