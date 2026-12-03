use super::*;

#[test]
fn keys_unique_per_scope() {
    let mut seen = std::collections::HashSet::new();
    for d in MANIFEST {
        assert!(
            seen.insert((d.scope, d.key)),
            "duplicate manifest key: {:?} {}",
            d.scope,
            d.key
        );
    }
}
#[test]
fn presentation_policy_covers_exactly_the_customizable_space_fields() {
    let actual: std::collections::BTreeSet<_> = MANIFEST
        .iter()
        .filter(|d| d.has(SettingFlag::Presentation))
        .map(|d| d.key)
        .collect();
    let expected = std::collections::BTreeSet::from([
        "name",
        "description",
        "theme",
        "layout",
        "sections",
        "cover",
        "cover_remix_id",
        "cover_video",
        "card_label",
        "accent_color",
        "card_source",
        "card_animation",
    ]);
    assert_eq!(actual, expected);
    assert!(
        actual
            .iter()
            .all(|key| { find(SettingScope::Space, key).is_some() })
    );
}
#[test]
fn secrets_and_restart_are_instance_only() {
    for d in MANIFEST {
        if d.has(SettingFlag::Secret) || d.has(SettingFlag::RestartRequired) {
            assert_eq!(d.scope, SettingScope::Instance, "{}", d.key);
        }
    }
}
/// Only the instance PATCH reads `RebuildRequired`; a space PATCH rebuilds
/// for every key and a user PATCH never does, so the flag elsewhere would
/// mean nothing.
#[test]
fn rebuild_flag_is_instance_only() {
    for d in MANIFEST {
        if d.has(SettingFlag::RebuildRequired) {
            assert_eq!(d.scope, SettingScope::Instance, "{}", d.key);
        }
    }
}
/// The write-only secrets endpoints (`put_instance_secret` /
/// `delete_instance_secret` in `settings_scoped.rs`) always call
/// `sakka_db::settings::set`/`delete` directly rather than dispatching on
/// `def.store` the way `apply_instance` does — a future `Secret`-flagged
/// key backed by anything other than `Kv` would silently read/write the
/// wrong place with no compiler or runtime signal. Pin the invariant here
/// so adding such a key fails this test instead.
#[test]
fn secret_flagged_keys_are_kv_backed() {
    for d in MANIFEST {
        if d.has(SettingFlag::Secret) {
            assert_eq!(
                d.store,
                Store::Kv,
                "{} must be Store::Kv for the secrets endpoints",
                d.key
            );
        }
    }
}
#[test]
fn stores_match_scopes() {
    for d in MANIFEST {
        let ok = match d.scope {
            SettingScope::Instance => matches!(d.store, Store::Kv | Store::Toml),
            SettingScope::Space => d.store == Store::SpaceColumn,
            SettingScope::User => d.store == Store::UserPref,
        };
        assert!(ok, "{} store/scope mismatch", d.key);
    }
}
#[test]
fn dual_scope_keys_link_to_real_instance_keys() {
    let pairs: Vec<_> = MANIFEST
        .iter()
        .filter_map(|d| d.inherits_instance.map(|i| (d.key, i)))
        .collect();
    assert_eq!(pairs.len(), 3);
    for (k, inst) in pairs {
        assert!(
            find(SettingScope::Instance, inst).is_some(),
            "{k} inherits missing instance key {inst}"
        );
    }
}
#[test]
fn user_prefs_cover_the_known_frontend_keys() {
    for k in [
        "sidebar-side",
        "split-ratio",
        "vim-mode",
        "autosave-interval",
        "paste-mode",
        "admin-theme-mode",
        "editor-theme-override",
        "editor_fab_visible",
    ] {
        assert!(
            find(SettingScope::User, k).is_some(),
            "missing user pref {k}"
        );
    }
}

#[test]
fn paste_mode_is_a_user_enum_in_the_editor_section() {
    let paste_mode = find(SettingScope::User, "paste-mode").expect("paste-mode entry");
    assert_eq!(paste_mode.section, "editor");
    assert_eq!(paste_mode.store, Store::UserPref);
    match paste_mode.ty {
        SettingType::Enum { allowed } => assert_eq!(allowed, &["formatted", "plain"]),
        other => panic!("paste-mode has unexpected type: {other:?}"),
    }
}

#[test]
fn unknown_key_rejected() {
    let mut m = serde_json::Map::new();
    m.insert("nope".into(), serde_json::json!(true));
    let err = validate_patch(SettingScope::Instance, &m).unwrap_err();
    assert!(err.contains("unknown setting"), "{err}");
}

#[test]
fn secret_via_patch_rejected() {
    let mut m = serde_json::Map::new();
    m.insert("security.abuseipdb_key".into(), serde_json::json!("k"));
    assert!(
        validate_patch(SettingScope::Instance, &m)
            .unwrap_err()
            .contains("secrets endpoint")
    );
}

#[test]
fn internal_key_rejected() {
    let mut m = serde_json::Map::new();
    m.insert("crawler.canary_secret".into(), serde_json::json!("x"));
    let err = validate_patch(SettingScope::Instance, &m).unwrap_err();
    assert!(err.contains("not writable"), "{err}");
}

/// Self-registered accounts are always regular users, so the old
/// `default_role` setting is gone: a PATCH that still sets it is refused
/// like any other unknown key.
#[test]
fn removed_default_role_is_an_unknown_key() {
    let mut m = serde_json::Map::new();
    m.insert("default_role".into(), serde_json::json!("admin"));
    let err = validate_patch(SettingScope::Instance, &m).unwrap_err();
    assert!(err.contains("unknown setting 'default_role'"), "{err}");
}

#[test]
fn enum_and_uint_bounds_enforced() {
    let mut m = serde_json::Map::new();
    m.insert("site.admin_bar_style".into(), serde_json::json!("root"));
    assert!(validate_patch(SettingScope::Instance, &m).is_err());

    m.clear();
    m.insert("media.convert.quality".into(), serde_json::json!(256));
    assert!(validate_patch(SettingScope::Instance, &m).is_err());

    m.clear();
    m.insert("media.convert.quality".into(), serde_json::json!(255));
    let v = validate_patch(SettingScope::Instance, &m).unwrap();
    assert_eq!(v[0].value, Some("255".to_string()));
}

#[test]
fn bool_accepts_json_bool_and_string() {
    let mut m = serde_json::Map::new();
    m.insert("registration_open".into(), serde_json::json!(true));
    let v = validate_patch(SettingScope::Instance, &m).unwrap();
    assert_eq!(v[0].value, Some("true".to_string()));

    m.clear();
    m.insert("registration_open".into(), serde_json::json!("true"));
    let v = validate_patch(SettingScope::Instance, &m).unwrap();
    assert_eq!(v[0].value, Some("true".to_string()));
}

/// Regression test: `EditorSettingsDialog.vue`'s toggles (e.g.
/// `word-wrap`) write/read '1'/'0', and existing `user_preferences` rows
/// already store those strings from the legacy preferences endpoint.
/// `coerce`'s Bool arm must accept them verbatim rather than 400 the
/// whole PATCH — but still reject any other string.
#[test]
fn bool_accepts_editor_dialog_legacy_1_0_strings() {
    let mut m = serde_json::Map::new();
    m.insert("word-wrap".into(), serde_json::json!("1"));
    let v = validate_patch(SettingScope::User, &m).unwrap();
    assert_eq!(v[0].value, Some("1".to_string()));

    m.clear();
    m.insert("word-wrap".into(), serde_json::json!("0"));
    let v = validate_patch(SettingScope::User, &m).unwrap();
    assert_eq!(v[0].value, Some("0".to_string()));

    m.clear();
    m.insert("word-wrap".into(), serde_json::json!("2"));
    assert!(validate_patch(SettingScope::User, &m).is_err());
}

#[test]
fn null_clears_space_override_but_not_required() {
    let mut m = serde_json::Map::new();
    m.insert("description".into(), serde_json::Value::Null);
    let v = validate_patch(SettingScope::Space, &m).unwrap();
    assert!(v[0].value.is_none());
    m.clear();
    m.insert("name".into(), serde_json::Value::Null);
    assert!(validate_patch(SettingScope::Space, &m).is_err()); // Required
}

/// `security.mac_config` moved off `Secret` onto `AdminPrivate` — its
/// JSON-shape check now runs as an ordinary manifest `validate` hook
/// instead of only inside the write-only secrets endpoint. Pins that the
/// hook still accepts real `MacConfig` documents and still rejects
/// garbage with the exact sanitized message the endpoint used to return
/// (no serde parse detail leaked into the error).
#[test]
fn mac_config_validator_accepts_valid_and_rejects_invalid_with_sanitized_message() {
    let mut m = serde_json::Map::new();
    m.insert(
        "security.mac_config".into(),
        serde_json::json!("not valid json"),
    );
    let err = validate_patch(SettingScope::Instance, &m).unwrap_err();
    assert_eq!(err, "'security.mac_config': invalid mac_config JSON");

    m.clear();
    m.insert("security.mac_config".into(), serde_json::json!("{}"));
    assert!(
        validate_patch(SettingScope::Instance, &m).is_ok(),
        "empty MacConfig document must be accepted"
    );

    m.clear();
    m.insert(
        "security.mac_config".into(),
        serde_json::json!(r#"{"roles":{"admin":{"wan":{"allowed":true,"mfa":"required"}}}}"#),
    );
    assert!(
        validate_patch(SettingScope::Instance, &m).is_ok(),
        "a real MacConfig document must be accepted"
    );
}

#[test]
fn json_validator_runs() {
    let mut m = serde_json::Map::new();
    m.insert("site.nav_links".into(), serde_json::json!("{not json"));
    assert!(validate_patch(SettingScope::Instance, &m).is_err());

    m.clear();
    m.insert("site.nav_links".into(), serde_json::json!("[]"));
    assert!(validate_patch(SettingScope::Instance, &m).is_ok());
}

#[test]
fn default_allowance_accepts_zero_and_one_megabyte() {
    for value in [0, 1_048_576] {
        let mut m = serde_json::Map::new();
        m.insert(
            "media.upload.default_allowance_bytes".into(),
            serde_json::json!(value),
        );
        assert!(
            validate_patch(SettingScope::Instance, &m).is_ok(),
            "default allowance {value} should be accepted"
        );
    }
}

#[test]
fn default_allowance_rejects_just_below_one_megabyte() {
    let mut m = serde_json::Map::new();
    m.insert(
        "media.upload.default_allowance_bytes".into(),
        serde_json::json!(1_048_575),
    );
    let error = validate_patch(SettingScope::Instance, &m).unwrap_err();
    assert!(
        error.contains("must be 0 or at least 1048576 bytes"),
        "{error}"
    );
}

#[test]
fn default_allowance_checks_numeric_strings_like_numbers() {
    let mut m = serde_json::Map::new();
    m.insert(
        "media.upload.default_allowance_bytes".into(),
        serde_json::json!("1048576"),
    );
    assert!(validate_patch(SettingScope::Instance, &m).is_ok());
    m.insert(
        "media.upload.default_allowance_bytes".into(),
        serde_json::json!("1"),
    );
    let error = validate_patch(SettingScope::Instance, &m).unwrap_err();
    assert!(
        error.contains("must be 0 or at least 1048576 bytes"),
        "{error}"
    );
}

#[test]
fn default_allowance_rejects_one_byte() {
    let mut m = serde_json::Map::new();
    m.insert(
        "media.upload.default_allowance_bytes".into(),
        serde_json::json!(1),
    );
    let error = validate_patch(SettingScope::Instance, &m).unwrap_err();
    assert!(
        error.contains("must be 0 or at least 1048576 bytes"),
        "{error}"
    );
}

#[test]
fn wrong_scope_rejected() {
    let mut m = serde_json::Map::new();
    m.insert("site.title".into(), serde_json::json!("Hello"));
    let err = validate_patch(SettingScope::User, &m).unwrap_err();
    assert!(err.contains("unknown setting"), "{err}");
}

// Not in the brief's Step-1 list, but Float and Int are otherwise
// untouched by every test above — and NaN/infinite rejection (an
// explicit coercion requirement) has no coverage without this.
#[test]
fn float_bounds_and_nan_rejected() {
    let mut m = serde_json::Map::new();
    m.insert("split-ratio".into(), serde_json::json!(50));
    let v = validate_patch(SettingScope::User, &m).unwrap();
    assert_eq!(v[0].value, Some("50".to_string()));

    m.clear();
    m.insert("split-ratio".into(), serde_json::json!(150));
    assert!(validate_patch(SettingScope::User, &m).is_err());

    m.clear();
    m.insert("split-ratio".into(), serde_json::json!("NaN"));
    assert!(validate_patch(SettingScope::User, &m).is_err());
}

#[test]
fn int_accepts_json_number_and_numeric_string() {
    let mut m = serde_json::Map::new();
    m.insert("cover_remix_id".into(), serde_json::json!(5));
    let v = validate_patch(SettingScope::Space, &m).unwrap();
    assert_eq!(v[0].value, Some("5".to_string()));

    m.clear();
    m.insert("cover_remix_id".into(), serde_json::json!("-3"));
    let v = validate_patch(SettingScope::Space, &m).unwrap();
    assert_eq!(v[0].value, Some("-3".to_string()));
}

// ── space-scope field validators (ported from spaces.rs's legacy
//    check_sections/check_card_identity/check_card_source/
//    validate_media_filename as part of the update_settings/
//    SpaceSettingsUpdate deletion) ──────────────────────────────────

/// Regression: before these `validate` hooks existed, `cover`/`cover_video`
/// had no shape check on the scoped Space PATCH path at all — a
/// space-admin (or a hijacked space-admin session) could write a
/// path-traversal payload straight into the `spaces` table via
/// `PATCH /settings/space/{slug}`, even though the legacy
/// `PUT /spaces/{slug}/settings` handler always rejected it.
#[test]
fn cover_rejects_path_traversal_and_accepts_safe_filenames() {
    let mut m = serde_json::Map::new();
    m.insert("cover".into(), serde_json::json!("../../etc/passwd"));
    let err = validate_patch(SettingScope::Space, &m).unwrap_err();
    assert!(err.contains("cover"), "{err}");

    m.clear();
    m.insert(
        "cover_video".into(),
        serde_json::json!("..\\..\\windows\\win.ini"),
    );
    assert!(validate_patch(SettingScope::Space, &m).is_err());

    m.clear();
    m.insert("cover".into(), serde_json::json!("poster.jpg"));
    assert!(validate_patch(SettingScope::Space, &m).is_ok());

    // Empty is a no-op (space scope's clear-to-inherit convention) — the
    // legacy handlers never even called `validate_media_filename` for it.
    m.clear();
    m.insert("cover".into(), serde_json::json!(""));
    assert!(validate_patch(SettingScope::Space, &m).is_ok());
}

#[test]
fn card_label_rejects_over_length() {
    let mut m = serde_json::Map::new();
    m.insert("card_label".into(), serde_json::json!("x".repeat(41)));
    assert!(validate_patch(SettingScope::Space, &m).is_err());

    m.clear();
    m.insert("card_label".into(), serde_json::json!("x".repeat(40)));
    assert!(validate_patch(SettingScope::Space, &m).is_ok());
}

#[test]
fn accent_color_requires_hex_shape_or_empty() {
    let mut m = serde_json::Map::new();
    m.insert("accent_color".into(), serde_json::json!("not-a-color"));
    assert!(validate_patch(SettingScope::Space, &m).is_err());

    m.clear();
    m.insert("accent_color".into(), serde_json::json!("#21bc6b"));
    assert!(validate_patch(SettingScope::Space, &m).is_ok());

    m.clear();
    m.insert("accent_color".into(), serde_json::json!("#fff"));
    assert!(validate_patch(SettingScope::Space, &m).is_ok());

    m.clear();
    m.insert("accent_color".into(), serde_json::json!(""));
    assert!(validate_patch(SettingScope::Space, &m).is_ok());
}

#[test]
fn card_source_and_animation_reject_unknown_values() {
    let mut m = serde_json::Map::new();
    m.insert("card_source".into(), serde_json::json!("garbage"));
    assert!(validate_patch(SettingScope::Space, &m).is_err());
    m.clear();
    m.insert("card_source".into(), serde_json::json!("OG")); // case-sensitive
    assert!(validate_patch(SettingScope::Space, &m).is_err());
    m.clear();
    m.insert("card_source".into(), serde_json::json!("og"));
    assert!(validate_patch(SettingScope::Space, &m).is_ok());

    m.clear();
    m.insert("card_animation".into(), serde_json::json!("nonexistent-fx"));
    assert!(validate_patch(SettingScope::Space, &m).is_err());
    m.clear();
    m.insert("card_animation".into(), serde_json::json!("aurora"));
    assert!(validate_patch(SettingScope::Space, &m).is_ok());
}

/// Regression: `sections` used to only check "is this a JSON-encoded
/// array" (`json_array`, still shared with the unrelated instance-scope
/// `site.custom_snippets`/`site.nav_links` keys) — an unknown section
/// type or an out-of-range prop would pass straight through to
/// `sections_json`, the exact class of bug `spaces.rs`'s `check_sections`
/// was written to close for the legacy handlers.
#[test]
fn sections_rejects_unknown_type_and_accepts_known_ones() {
    let mut m = serde_json::Map::new();
    m.insert(
        "sections".into(),
        serde_json::json!(r#"[{"type":"post_carousel"}]"#),
    );
    let err = validate_patch(SettingScope::Space, &m).unwrap_err();
    assert!(err.contains("sections"), "{err}");

    m.clear();
    m.insert(
        "sections".into(),
        serde_json::json!(r#"[{"type":"post_grid","limit":0}]"#),
    );
    assert!(
        validate_patch(SettingScope::Space, &m).is_err(),
        "limit=0 is out of range"
    );

    m.clear();
    m.insert(
        "sections".into(),
        serde_json::json!(r#"[{"type":"masthead"}]"#),
    );
    assert!(validate_patch(SettingScope::Space, &m).is_ok());

    m.clear();
    m.insert("sections".into(), serde_json::json!("[]"));
    assert!(
        validate_patch(SettingScope::Space, &m).is_ok(),
        "empty sections array is valid"
    );
}

#[test]
fn manifest_meta_json_roundtrips() {
    let json = manifest_meta_json();
    let entries = json
        .as_array()
        .expect("manifest_meta_json returns a JSON array");
    assert_eq!(entries.len(), MANIFEST.len());

    // One spot-check per scope.
    let site_title = entries
        .iter()
        .find(|e| e["key"] == "site.title")
        .expect("site.title present");
    assert_eq!(site_title["scope"], "instance");
    assert_eq!(site_title["section"], "general");
    assert_eq!(site_title["type"]["kind"], "str");
    assert_eq!(site_title["legacy_field"], "title");
    assert!(
        site_title.get("inherits_instance").is_none(),
        "no inherits_instance for an instance key"
    );

    let space_theme = entries
        .iter()
        .find(|e| e["scope"] == "space" && e["key"] == "theme")
        .expect("space theme present");
    assert_eq!(space_theme["section"], "space");
    assert_eq!(space_theme["inherits_instance"], "site.default_theme");
    assert_eq!(space_theme["legacy_field"], "theme");

    let user_vim = entries
        .iter()
        .find(|e| e["scope"] == "user" && e["key"] == "vim-mode")
        .expect("user vim-mode present");
    assert_eq!(user_vim["section"], "editor");
    assert_eq!(user_vim["type"]["kind"], "bool");
    assert!(
        user_vim.get("legacy_field").is_none(),
        "user prefs have no legacy_field"
    );

    // u64::MAX is the "unbounded" sentinel - it must NOT round-trip as a
    // JSON number (see manifest_meta_json's doc comment). A zero `min` is
    // the type's own floor and is omitted too.
    let posts_per_page = entries
        .iter()
        .find(|e| e["key"] == "site.posts_per_page")
        .expect("site.posts_per_page present");
    assert_eq!(posts_per_page["type"]["kind"], "uint");
    assert!(
        posts_per_page["type"].get("max").is_none(),
        "u64::MAX bound must be omitted, got {:?}",
        posts_per_page["type"]
    );
    assert!(
        posts_per_page["type"].get("min").is_none(),
        "a zero min must be omitted, got {:?}",
        posts_per_page["type"]
    );

    // A real lower bound is kept, so the client can name the range.
    let invite_ttl = entries
        .iter()
        .find(|e| e["key"] == "invite_ttl_hours")
        .expect("invite_ttl_hours present");
    assert_eq!(
        invite_ttl["type"],
        serde_json::json!({ "kind": "uint", "min": 1, "max": 8760 })
    );

    // A real (non-sentinel) bound is always kept, including u32::MAX -
    // it fits an f64 exactly, unlike u64::MAX.
    let max_height = entries
        .iter()
        .find(|e| e["key"] == "media.convert.video.max_height")
        .expect("max_height present");
    assert_eq!(max_height["type"]["max"], u64::from(u32::MAX));

    // Float bounds are always both present (no sentinel-omission rule for Float).
    let split_ratio = entries
        .iter()
        .find(|e| e["key"] == "split-ratio")
        .expect("split-ratio present");
    assert_eq!(split_ratio["type"]["kind"], "float");
    assert_eq!(split_ratio["type"]["min"], 0.0);
    assert_eq!(split_ratio["type"]["max"], 100.0);

    // flags serialize to their wire strings.
    let canary = entries
        .iter()
        .find(|e| e["key"] == "crawler.canary_secret")
        .expect("canary present");
    let flags: Vec<&str> = canary["flags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap())
        .collect();
    assert_eq!(flags, vec!["secret", "internal"]);
}

#[test]
fn uint_max_is_f64_exact_or_sentinel() {
    // f64 (every JS/TS consumer's number type) represents integers exactly
    // only up to 2^53; a UInt max in (2^53, u64::MAX) would silently lose
    // precision on the wire instead of round-tripping, so every bound must
    // either be the omitted u64::MAX sentinel or fit in that exact range.
    const MAX_SAFE_INTEGER: u64 = 1 << 53;
    for d in MANIFEST {
        if let SettingType::UInt { min, max } = d.ty {
            assert!(
                max == u64::MAX || max <= MAX_SAFE_INTEGER,
                "{}: UInt max {max} is neither the u64::MAX sentinel nor <= 2^53 (f64-exact)",
                d.key
            );
            assert!(min <= max, "{}: UInt min {min} is above max {max}", d.key);
        }
    }
}
