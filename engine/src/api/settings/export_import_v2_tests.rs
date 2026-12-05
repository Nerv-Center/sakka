use super::tests_support::{admin_auth, admin_state};
use super::*;

#[tokio::test]
async fn export_v2_excludes_all_secret_keys_and_includes_infra() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    let secret_defs: Vec<_> = MANIFEST
        .iter()
        .filter(|d| {
            d.scope == SettingScope::Instance
                && (d.has(SettingFlag::Secret) || d.has(SettingFlag::Internal))
        })
        .collect();
    assert_eq!(
        secret_defs.len(),
        4,
        "secret/internal manifest key count drifted — update this pin if intentional"
    );
    for def in &secret_defs {
        sakka_db::settings::set(&state.pool, def.key, &format!("sekrit-{}", def.key))
            .await
            .unwrap();
    }
    sakka_db::settings::set(&state.pool, "site.title", "Public Title")
        .await
        .unwrap();
    // A real, non-manifest KV key (migration-seeded by 0024_layout.sql,
    // same shape as `site.font_url`/`home.sections`/the component-config
    // keys) — proves `extra` carries the breadth `settings` deliberately
    // excludes, rather than that breadth silently vanishing from backups.
    sakka_db::settings::set(&state.pool, "layout.max_width", "800")
        .await
        .unwrap();

    let export = export_settings(axum::extract::State(state))
        .await
        .unwrap()
        .0;
    assert_eq!(export.version, 2);

    for def in &secret_defs {
        assert!(
            !export.settings.contains_key(def.key),
            "'{}' leaked into export.settings",
            def.key
        );
        assert!(
            !export.infra.contains_key(def.key),
            "'{}' leaked into export.infra",
            def.key
        );
        assert!(
            !export.extra.contains_key(def.key),
            "'{}' leaked into export.extra",
            def.key
        );
    }
    // Whole-document check, not just `.settings`: a leak into `.infra`
    // or `.extra` would slip past the per-map assertions above but must
    // still fail this.
    let dump = serde_json::to_string(&export).unwrap();
    assert!(
        !dump.contains("sekrit-"),
        "a secret value leaked into the export: {dump}"
    );

    assert_eq!(
        export.settings.get("site.title").map(String::as_str),
        Some("Public Title")
    );
    assert_eq!(
        export.extra.get("layout.max_width").map(String::as_str),
        Some("800"),
        "a non-manifest KV key must be carried through export in `extra`"
    );

    // admin_state's sakka.toml sets base_url and omits [editor], so
    // tinymist_lsp falls back to EditorConfig::default() (true).
    assert_eq!(
        export.infra.get("base_url").map(String::as_str),
        Some("http://localhost")
    );
    assert_eq!(
        export.infra.get("editor.tinymist_lsp").map(String::as_str),
        Some("true")
    );
}

#[tokio::test]
async fn v2_import_round_trips_kv_and_toml_values() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    sakka_db::settings::set(&state.pool, "site.title", "Original Title")
        .await
        .unwrap();
    sakka_db::settings::set(&state.pool, "layout.max_width", "800")
        .await
        .unwrap();
    {
        let mut config = SiteConfig::load(&state.project_dir).unwrap();
        config.base_url = "https://export-test.example".to_string();
        config.save(&state.project_dir).unwrap();
    }

    let export = export_settings(axum::extract::State(state.clone()))
        .await
        .unwrap()
        .0;
    assert_eq!(
        export.settings.get("site.title").map(String::as_str),
        Some("Original Title")
    );
    assert_eq!(
        export.infra.get("base_url").map(String::as_str),
        Some("https://export-test.example")
    );
    assert_eq!(
        export.extra.get("layout.max_width").map(String::as_str),
        Some("800")
    );

    // Wipe all three values so the import below has something to restore.
    sakka_db::settings::set(&state.pool, "site.title", "Wiped")
        .await
        .unwrap();
    sakka_db::settings::set(&state.pool, "layout.max_width", "0")
        .await
        .unwrap();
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
        home: None,
    };
    let result = import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(payload),
    )
    .await
    .unwrap();
    assert_eq!(result.0.skipped_secrets, 0);
    assert_eq!(
        result.0.imported,
        export.settings.len() + export.infra.len() + export.extra.len()
    );

    assert_eq!(
        sakka_db::settings::get(&state.pool, "site.title")
            .await
            .unwrap()
            .as_deref(),
        Some("Original Title"),
        "KV value must be restored by the v2 import",
    );
    let config = SiteConfig::load(&state.project_dir).unwrap();
    assert_eq!(
        config.base_url, "https://export-test.example",
        "TOML value must be restored by the v2 import"
    );
    assert_eq!(
        sakka_db::settings::get(&state.pool, "layout.max_width")
            .await
            .unwrap()
            .as_deref(),
        Some("800"),
        "a non-manifest key carried in `extra` must survive an export -> wipe -> import round trip",
    );
}

/// `default_role` was removed, but every v2 export made before then lists
/// it under `settings`. Such a backup still restores: the retired key is
/// skipped and everything else is written.
#[tokio::test]
async fn v2_import_restores_an_old_export_that_lists_default_role() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::settings::set(&state.pool, "site.title", "Backed Up Title")
        .await
        .unwrap();
    let mut export = export_settings(axum::extract::State(state.clone()))
        .await
        .unwrap()
        .0;
    export
        .settings
        .insert("default_role".to_string(), "author".to_string());
    sakka_db::settings::set(&state.pool, "site.title", "Changed Since")
        .await
        .unwrap();

    let result = import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(SettingsImport {
            version: EXPORT_VERSION,
            settings: export.settings.clone(),
            infra: export.infra.clone(),
            extra: export.extra.clone(),
            home: None,
        }),
    )
    .await
    .expect("an old export that lists default_role must restore");
    assert_eq!(
        result.0.imported,
        export.settings.len() - 1 + export.infra.len() + export.extra.len(),
        "the retired key is not counted as imported"
    );

    assert_eq!(
        sakka_db::settings::get(&state.pool, "site.title")
            .await
            .unwrap()
            .as_deref(),
        Some("Backed Up Title")
    );
    assert_eq!(
        sakka_db::settings::get(&state.pool, "default_role")
            .await
            .unwrap(),
        None,
        "the retired key must not be written back"
    );
}

/// Imported values get the same checks as `PATCH /settings/instance`. A
/// refused value refuses the whole import: the error names each key with
/// its reason, and neither the settings table nor sakka.toml changes.
#[tokio::test]
async fn v2_import_refuses_invalid_values_and_changes_nothing() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let mut export = export_settings(axum::extract::State(state.clone()))
        .await
        .unwrap()
        .0;
    export
        .settings
        .insert("invite_ttl_hours".to_string(), "0".to_string());
    export
        .settings
        .insert("site.title".to_string(), "Should Not Persist".to_string());
    export
        .infra
        .insert("base_url".to_string(), "example.com".to_string());
    let kv_before = sakka_db::settings::get_all(&state.pool).await.unwrap();
    let base_url_before = SiteConfig::load(&state.project_dir).unwrap().base_url;

    let err = import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(SettingsImport {
            version: EXPORT_VERSION,
            settings: export.settings,
            infra: export.infra,
            extra: export.extra,
            home: None,
        }),
    )
    .await
    .unwrap_err();

    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    let base_url = "'base_url': must be an absolute URL that starts with http:// or https://";
    let invite_ttl = "'invite_ttl_hours': expected uint (1..=8760)";
    assert_eq!(
        err.1,
        format!("invalid setting value(s): {base_url}; {invite_ttl}")
    );
    assert_eq!(
        sakka_db::settings::get_all(&state.pool).await.unwrap(),
        kv_before,
        "a refused import must not write any setting"
    );
    assert_eq!(
        SiteConfig::load(&state.project_dir).unwrap().base_url,
        base_url_before,
        "a refused import must not touch sakka.toml"
    );
}

/// An empty value is written back unchecked: exports carry it for a setting
/// that was never set (`site.posts_per_page` is seeded empty), and writing
/// it back restores "not set".
#[tokio::test]
async fn v2_import_writes_an_empty_value_back_unchecked() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::settings::set(&state.pool, "site.posts_per_page", "25")
        .await
        .unwrap();
    let mut settings = HashMap::new();
    settings.insert("site.posts_per_page".to_string(), String::new());

    let result = import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(SettingsImport {
            version: EXPORT_VERSION,
            settings,
            infra: HashMap::new(),
            extra: HashMap::new(),
            home: None,
        }),
    )
    .await
    .expect("an empty value restores \"not set\"");
    assert_eq!(result.0.imported, 1);

    assert_eq!(
        sakka_db::settings::get(&state.pool, "site.posts_per_page")
            .await
            .unwrap()
            .as_deref(),
        Some("")
    );
}

/// An imported value is stored in the form PATCH would store it, e.g. a
/// base URL without its trailing slash.
#[tokio::test]
async fn v2_import_stores_values_the_way_patch_does() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let mut infra = HashMap::new();
    infra.insert(
        "base_url".to_string(),
        "https://restored.example/".to_string(),
    );

    let result = import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(SettingsImport {
            version: EXPORT_VERSION,
            settings: HashMap::new(),
            infra,
            extra: HashMap::new(),
            home: None,
        }),
    )
    .await
    .unwrap();
    assert_eq!(result.0.imported, 1);

    let toml = std::fs::read_to_string(state.project_dir.join("sakka.toml")).unwrap();
    assert!(
        toml.contains(
            "base_url = \"https://restored.example\"
"
        ),
        "sakka.toml must store the URL without its trailing slash:
{toml}"
    );
}

/// v1 files get the same value checks for the settings the manifest
/// declares; keys it does not declare still pass through.
#[tokio::test]
async fn v1_import_refuses_an_invalid_value_of_a_known_setting() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let kv_before = sakka_db::settings::get_all(&state.pool).await.unwrap();
    let mut settings = HashMap::new();
    settings.insert("invite_ttl_hours".to_string(), "0".to_string());
    settings.insert("site.title".to_string(), "Should Not Persist".to_string());

    let err = import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(SettingsImport {
            version: 1,
            settings,
            infra: HashMap::new(),
            extra: HashMap::new(),
            home: None,
        }),
    )
    .await
    .unwrap_err();

    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    assert_eq!(
        err.1,
        "invalid setting value(s): 'invite_ttl_hours': expected uint (1..=8760)"
    );
    assert_eq!(
        sakka_db::settings::get_all(&state.pool).await.unwrap(),
        kv_before
    );
}

#[tokio::test]
async fn v2_import_rejects_unknown_key_and_writes_nothing() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    // `site.title` is migration-seeded (empty string), not absent — capture
    // the baseline rather than assuming `None`, so this proves "unchanged
    // by the rejected import" rather than "happens to still be unset".
    let title_before = sakka_db::settings::get(&state.pool, "site.title")
        .await
        .unwrap();

    let mut settings = HashMap::new();
    settings.insert("nope".to_string(), "x".to_string());
    settings.insert("site.title".to_string(), "Should Not Persist".to_string());
    let payload = SettingsImport {
        version: EXPORT_VERSION,
        settings,
        infra: HashMap::new(),
        extra: HashMap::new(),
        home: None,
    };

    let err = import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(payload),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    assert!(
        err.1.contains("nope"),
        "error must name the offending key: {}",
        err.1
    );

    assert!(
        sakka_db::settings::get(&state.pool, "nope")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        sakka_db::settings::get(&state.pool, "site.title")
            .await
            .unwrap(),
        title_before,
        "no partial import: a valid key alongside a rejected one must not be written",
    );
}

#[tokio::test]
async fn v2_import_rejects_secret_key_and_writes_nothing() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let title_before = sakka_db::settings::get(&state.pool, "site.title")
        .await
        .unwrap();

    let mut settings = HashMap::new();
    settings.insert("security.abuseipdb_key".to_string(), "k".to_string());
    settings.insert("site.title".to_string(), "Should Not Persist".to_string());
    let payload = SettingsImport {
        version: EXPORT_VERSION,
        settings,
        infra: HashMap::new(),
        extra: HashMap::new(),
        home: None,
    };

    let err = import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(payload),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    assert!(
        err.1.contains("security.abuseipdb_key"),
        "error must name the offending key: {}",
        err.1
    );

    assert!(
        sakka_db::settings::get(&state.pool, "security.abuseipdb_key")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        sakka_db::settings::get(&state.pool, "site.title")
            .await
            .unwrap(),
        title_before,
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
    let title_before = sakka_db::settings::get(&state.pool, "site.title")
        .await
        .unwrap();

    let mut settings = HashMap::new();
    settings.insert("base_url".to_string(), "https://x".to_string());
    let payload = SettingsImport {
        version: EXPORT_VERSION,
        settings,
        infra: HashMap::new(),
        extra: HashMap::new(),
        home: None,
    };

    let err = import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(payload),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    assert!(
        err.1.contains("base_url"),
        "error must name the offending key: {}",
        err.1
    );
    assert!(
        err.1.contains("wrong part of the file"),
        "error should say the key is in the wrong part of the file: {}",
        err.1
    );

    assert!(
        sakka_db::settings::get(&state.pool, "base_url")
            .await
            .unwrap()
            .is_none(),
        "a Store::Toml key must never be written as an inert orphan KV row",
    );
    assert_eq!(
        sakka_db::settings::get(&state.pool, "site.title")
            .await
            .unwrap(),
        title_before,
        "no partial import: a bystander key must be unchanged by the rejected import",
    );
}

#[tokio::test]
async fn v2_import_rejects_unknown_infra_key() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    let mut infra = HashMap::new();
    infra.insert("not.a.toml.key".to_string(), "x".to_string());
    let payload = SettingsImport {
        version: EXPORT_VERSION,
        settings: HashMap::new(),
        infra,
        extra: HashMap::new(),
        home: None,
    };

    let err = import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        axum::extract::State(state),
        Extension(admin_auth()),
        Json(payload),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    assert!(
        err.1.contains("not.a.toml.key"),
        "error must name the offending infra key: {}",
        err.1
    );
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
    let title_before = sakka_db::settings::get(&state.pool, "site.title")
        .await
        .unwrap();

    let mut settings = HashMap::new();
    settings.insert("site.title".to_string(), "Should Not Persist".to_string());
    let mut infra = HashMap::new();
    infra.insert("not.a.toml.key".to_string(), "x".to_string());
    let payload = SettingsImport {
        version: EXPORT_VERSION,
        settings,
        infra,
        extra: HashMap::new(),
        home: None,
    };

    let err = import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(payload),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    assert!(
        err.1.contains("not.a.toml.key"),
        "error must name the offending infra key: {}",
        err.1
    );

    assert_eq!(
        sakka_db::settings::get(&state.pool, "site.title")
            .await
            .unwrap(),
        title_before,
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
        version: EXPORT_VERSION,
        settings: HashMap::new(),
        infra: HashMap::new(),
        extra,
        home: None,
    };

    let result = import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(payload),
    )
    .await
    .unwrap();
    assert_eq!(
        result.0.imported, 1,
        "only the non-secret extra key counts as imported"
    );
    assert_eq!(result.0.skipped_secrets, 1);

    assert!(
        sakka_db::settings::get(&state.pool, "security.abuseipdb_key")
            .await
            .unwrap()
            .is_none(),
        "a secret key inside `extra` must be stripped rather than written",
    );
    assert_eq!(
        sakka_db::settings::get(&state.pool, "layout.max_width")
            .await
            .unwrap()
            .as_deref(),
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
    let payload = SettingsImport {
        version: 1,
        settings,
        infra: HashMap::new(),
        extra: HashMap::new(),
        home: None,
    };

    let result = import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(payload),
    )
    .await
    .unwrap();
    assert_eq!(
        result.0.imported, 1,
        "only the non-secret key counts as imported"
    );
    assert_eq!(result.0.skipped_secrets, 1);

    assert!(
        sakka_db::settings::get(&state.pool, "security.abuseipdb_key")
            .await
            .unwrap()
            .is_none(),
        "v1 import must strip secret keys rather than write them",
    );
    assert_eq!(
        sakka_db::settings::get(&state.pool, "site.title")
            .await
            .unwrap()
            .as_deref(),
        Some("V1 Title"),
    );
}

#[tokio::test]
async fn v1_import_tolerates_unknown_keys() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    let mut settings = HashMap::new();
    settings.insert("totally.unknown.junk".to_string(), "value".to_string());
    let payload = SettingsImport {
        version: 1,
        settings,
        infra: HashMap::new(),
        extra: HashMap::new(),
        home: None,
    };

    let result = import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(payload),
    )
    .await
    .unwrap();
    assert_eq!(
        result.0.imported, 1,
        "unknown keys are legacy-tolerated, not rejected"
    );
    assert_eq!(result.0.skipped_secrets, 0);

    assert_eq!(
        sakka_db::settings::get(&state.pool, "totally.unknown.junk")
            .await
            .unwrap()
            .as_deref(),
        Some("value"),
    );
}

#[test]
fn settings_import_deserializes_v1_payload_without_infra_field() {
    let json = r#"{"version":1,"settings":{"site.title":"Legacy"}}"#;
    let parsed: SettingsImport = serde_json::from_str(json).unwrap();
    assert_eq!(parsed.version, 1);
    assert!(
        parsed.infra.is_empty(),
        "a v1 payload has no infra field — must default to empty, not fail to parse"
    );
    assert!(
        parsed.extra.is_empty(),
        "a v1 payload has no extra field — must default to empty, not fail to parse"
    );
}

/// A v2 export produced before `extra` existed has no `extra` field
/// either — the same "old payload, new optional field" shape as the v1
/// case above, but for a v2-versioned payload instead of a v1 one.
#[test]
fn settings_import_deserializes_pre_extra_v2_payload() {
    let json = r#"{"version":2,"settings":{"site.title":"Legacy"},"infra":{"base_url":"http://old.example"}}"#;
    let parsed: SettingsImport = serde_json::from_str(json).unwrap();
    assert_eq!(parsed.version, 2);
    assert_eq!(
        parsed.infra.get("base_url").map(String::as_str),
        Some("http://old.example")
    );
    assert!(
        parsed.extra.is_empty(),
        "a pre-extra v2 payload has no extra field — must default to empty, not fail to parse"
    );
}

#[tokio::test]
async fn import_settings_rejects_unrecognized_version() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let title_before = sakka_db::settings::get(&state.pool, "site.title")
        .await
        .unwrap();

    let mut settings = HashMap::new();
    settings.insert("site.title".to_string(), "x".to_string());
    let payload = SettingsImport {
        version: 3,
        settings,
        infra: HashMap::new(),
        extra: HashMap::new(),
        home: None,
    };

    let err = import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(payload),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    assert_eq!(
        sakka_db::settings::get(&state.pool, "site.title")
            .await
            .unwrap(),
        title_before,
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
    sakka_db::settings::set(&state.pool, "security.ip_reputation_enabled", "true")
        .await
        .unwrap();
    sakka_db::settings::set(&state.pool, "security.abuseipdb_key", "test-key")
        .await
        .unwrap();
    *state.ip_reputation.write().await = crate::serve::build_ip_reputation_checker(&state.pool)
        .await
        .unwrap()
        .map(Arc::new);
    assert!(
        state.ip_reputation.read().await.is_some(),
        "precondition: checker built"
    );

    let mut settings = HashMap::new();
    settings.insert(
        "security.ip_reputation_enabled".to_string(),
        "false".to_string(),
    );
    let payload = SettingsImport {
        version: EXPORT_VERSION,
        settings,
        infra: HashMap::new(),
        extra: HashMap::new(),
        home: None,
    };

    let _ = import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(payload),
    )
    .await
    .unwrap();

    assert!(
        state.ip_reputation.read().await.is_none(),
        "import must hot-apply the reputation settings it just wrote, dropping the checker like the PATCH handler does",
    );
}

/// Every build loads the site default and homepage themes from `themes/`,
/// so an import naming a theme without a folder is refused as a whole, in
/// v1 and v2, and writes nothing.
#[tokio::test]
async fn import_refuses_a_theme_setting_naming_a_missing_theme() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    std::fs::create_dir_all(state.project_dir.join("themes/harbour")).unwrap();

    for version in [1, EXPORT_VERSION] {
        for key in ["site.default_theme", "site.homepage_theme"] {
            let kv_before = sakka_db::settings::get_all(&state.pool).await.unwrap();
            let settings = HashMap::from([
                (key.to_string(), "missing".to_string()),
                ("site.title".to_string(), "Should Not Persist".to_string()),
            ]);

            let err = import_settings(
                crate::api::settings::tests_support::import_headers(&state).await,
                axum::extract::State(state.clone()),
                Extension(admin_auth()),
                Json(SettingsImport {
                    version,
                    settings,
                    infra: HashMap::new(),
                    extra: HashMap::new(),
                    home: None,
                }),
            )
            .await
            .unwrap_err();

            assert_eq!(
                err.0,
                axum::http::StatusCode::BAD_REQUEST,
                "v{version} {key}"
            );
            assert_eq!(
                err.1,
                format!("'{key}': Theme 'missing' does not exist"),
                "v{version} {key}"
            );
            assert_eq!(
                sakka_db::settings::get_all(&state.pool).await.unwrap(),
                kv_before,
                "v{version} {key}: a refused import must not write any setting"
            );
        }
    }

    // A theme with a folder imports.
    let settings = HashMap::from([("site.homepage_theme".to_string(), "harbour".to_string())]);
    let _ = import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(SettingsImport {
            version: EXPORT_VERSION,
            settings,
            infra: HashMap::new(),
            extra: HashMap::new(),
            home: None,
        }),
    )
    .await
    .unwrap();
    assert_eq!(
        sakka_db::settings::get(&state.pool, "site.homepage_theme")
            .await
            .unwrap()
            .as_deref(),
        Some("harbour")
    );
}
