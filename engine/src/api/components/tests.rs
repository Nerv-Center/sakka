//! Regression coverage for component configuration and public fixtures.

use super::*;
use crate::api::components::fixtures::spoiler_fixture;

// Direct handler tests supply a current operator credential; the router test
// separately covers revocation while the request body is still in flight.
async fn update_config(
    State(state): State<Arc<AppState>>,
    name: Path<String>,
    theme: axum::extract::Query<ThemeQuery>,
    body: Json<ComponentConfigPatch>,
) -> Result<Json<ComponentConfigState>, ApiError> {
    let username = format!("component-test-{}", sakka_auth::generate_token());
    let actor_id = sakka_db::users::create(
        &state.pool,
        &username,
        "test-hash",
        sakka_db::users::Role::Admin,
    )
    .await?;
    sakka_db::operators::grant(&state.pool, actor_id).await?;
    let headers = crate::api::settings_scoped::test_headers_for(&state, actor_id).await;
    super::update_config(
        State(state),
        Extension(crate::api::auth::AuthUser {
            id: actor_id,
            username,
            role: "admin".into(),
        }),
        headers,
        name,
        theme,
        body,
    )
    .await
}

// ── resolve_key: the chrome cascade ─────────────────────────────────────

fn cards_depth_kd() -> &'static KeyDef {
    find_component("cards")
        .unwrap()
        .keys
        .iter()
        .find(|k| k.key == "depth")
        .unwrap()
}

#[test]
fn resolve_key_db_wins_over_manifest() {
    let db = serde_json::json!({ "depth": "elevated" });
    let mut m = std::collections::BTreeMap::new();
    m.insert("depth".to_string(), "flat".to_string());
    assert_eq!(resolve_key(cards_depth_kd(), &db, Some(&m)), "elevated");
}

#[test]
fn resolve_key_manifest_fills_gap() {
    let db = serde_json::json!({});
    let mut m = std::collections::BTreeMap::new();
    m.insert("depth".to_string(), "flat".to_string());
    assert_eq!(resolve_key(cards_depth_kd(), &db, Some(&m)), "flat");
}

#[test]
fn resolve_key_invalid_manifest_value_falls_to_builtin() {
    let db = serde_json::json!({});
    let mut m = std::collections::BTreeMap::new();
    m.insert("depth".to_string(), "bogus".to_string());
    assert_eq!(resolve_key(cards_depth_kd(), &db, Some(&m)), "subtle");
}

#[test]
fn resolve_key_builtin_when_nothing_set() {
    assert_eq!(
        resolve_key(cards_depth_kd(), &serde_json::json!({}), None),
        "subtle"
    );
}

// ── handler-level: sources + partial writes + reset ─────────────────────
// (Harness — make_state / no_theme — lives further down with
// the original round-trip tests.)

fn theme_q(theme: &str) -> axum::extract::Query<ThemeQuery> {
    axum::extract::Query(ThemeQuery {
        theme: Some(theme.to_string()),
    })
}

#[tokio::test]
async fn config_state_layers_and_resets() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // The theme ships cards depth=flat in its manifest.
    let dir = state.project_dir.join("themes").join("zine");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("theme.toml"),
        "[components.cards]\ndepth = \"flat\"\n",
    )
    .unwrap();

    // Theme + builtin legs visible.
    let Json(st) = get_config(State(state.clone()), Path("cards".into()), theme_q("zine"))
        .await
        .unwrap();
    assert_eq!(st.values["depth"], "flat");
    assert_eq!(st.sources["depth"], ComponentSource::Theme);
    assert_eq!(st.sources["borders"], ComponentSource::Builtin);
    assert_eq!(st.inherited["depth"], "flat");

    // Instance override wins; inherited still shows the reset target.
    let Json(st) = update_config(
        State(state.clone()),
        Path("cards".into()),
        theme_q("zine"),
        Json(ComponentConfigPatch {
            set: HashMap::from([("depth".to_string(), "elevated".to_string())]),
            reset: vec![],
        }),
    )
    .await
    .unwrap();
    assert_eq!(st.values["depth"], "elevated");
    assert_eq!(st.sources["depth"], ComponentSource::Instance);
    assert_eq!(st.inherited["depth"], "flat");

    // Reset returns the key to the theme leg and deletes the empty row.
    let Json(st) = update_config(
        State(state.clone()),
        Path("cards".into()),
        theme_q("zine"),
        Json(ComponentConfigPatch {
            set: HashMap::new(),
            reset: vec!["depth".into()],
        }),
    )
    .await
    .unwrap();
    assert_eq!(st.values["depth"], "flat");
    assert_eq!(st.sources["depth"], ComponentSource::Theme);
    let row = sakka_db::theme_configs::get(&state.pool, "zine", "component", "cards")
        .await
        .unwrap();
    assert!(
        row.is_none(),
        "an override row with no keys left is deleted"
    );
}

#[tokio::test]
async fn update_config_rejects_unknown_and_invalid() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let err = update_config(
        State(state.clone()),
        Path("cards".into()),
        theme_q("vanilla-base"),
        Json(ComponentConfigPatch {
            set: HashMap::from([("bogus".to_string(), "x".to_string())]),
            reset: vec![],
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);

    let err = update_config(
        State(state.clone()),
        Path("cards".into()),
        theme_q("vanilla-base"),
        Json(ComponentConfigPatch {
            set: HashMap::from([("depth".to_string(), "nonsense".to_string())]),
            reset: vec![],
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);

    let err = update_config(
        State(state),
        Path("cards".into()),
        theme_q("vanilla-base"),
        Json(ComponentConfigPatch {
            set: HashMap::new(),
            reset: vec!["bogus".into()],
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

#[test]
fn test_registry_contains_spoiler() {
    assert!(find_component("spoiler").is_some());
}

#[test]
fn test_registry_contains_carousel() {
    assert!(find_component("carousel").is_some());
}

#[test]
fn test_registry_contains_compare() {
    assert!(find_component("compare").is_some());
}

#[test]
fn test_compare_keys_complete() {
    let def = find_component("compare").unwrap();
    let keys: Vec<_> = def.keys.iter().map(|k| k.key).collect();
    assert!(keys.contains(&"handle_color"));
    assert!(keys.contains(&"handle_width"));
    assert!(keys.contains(&"show_labels"));
}

#[test]
fn test_registry_unknown_returns_none() {
    assert!(find_component("nonexistent").is_none());
}

#[test]
fn test_spoiler_keys_complete() {
    let def = find_component("spoiler").unwrap();
    let keys: Vec<_> = def.keys.iter().map(|k| k.key).collect();
    assert!(keys.contains(&"blur_amount"));
    assert!(keys.contains(&"mosaic_block_size"));
    assert!(keys.contains(&"censor_blur"));
    assert!(keys.contains(&"placeholder_bg"));
    assert!(keys.contains(&"placeholder_fg"));
    assert!(keys.contains(&"reveal_label"));
    assert!(keys.contains(&"placeholder_pattern"));
    assert!(keys.contains(&"placeholder_image"));
}

#[test]
fn test_text_validation() {
    let kind = ValueKind::Text { max_len: 200 };
    assert!(kind.validate("⚠ Spoiler — click to reveal"));
    assert!(kind.validate(""));
    assert!(kind.validate(&"x".repeat(200)));
    assert!(!kind.validate(&"x".repeat(201)));
}

#[test]
fn test_enum_validation() {
    let kind = ValueKind::Enum {
        variants: &["none", "stripes", "crosshatch", "dots", "image"],
    };
    assert!(kind.validate("none"));
    assert!(kind.validate("stripes"));
    assert!(kind.validate("image"));
    assert!(!kind.validate("invalid"));
    assert!(!kind.validate(""));
    assert!(!kind.validate("NONE"));
}

#[test]
fn test_data_url_or_empty_validation() {
    let kind = ValueKind::DataUrlOrEmpty;
    assert!(kind.validate(""));
    assert!(kind.validate("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="));
    assert!(!kind.validate("data:text/plain;base64,aGVsbG8=")); // not image
    assert!(!kind.validate("javascript:alert(1)"));
    assert!(!kind.validate("url(evil)"));
}

#[test]
fn test_pattern_to_css_none() {
    assert_eq!(pattern_to_css("none", ""), "none");
}

#[test]
fn test_pattern_to_css_stripes() {
    let css = pattern_to_css("stripes", "");
    assert!(css.contains("repeating-linear-gradient"));
}

#[test]
fn test_pattern_to_css_image_empty_falls_back_to_none() {
    assert_eq!(pattern_to_css("image", ""), "none");
}

#[test]
fn test_integer_validation() {
    let kind = ValueKind::Integer { min: 1, max: 30 };
    assert!(kind.validate("10"));
    assert!(kind.validate("1"));
    assert!(kind.validate("30"));
    assert!(!kind.validate("0"));
    assert!(!kind.validate("31"));
    assert!(!kind.validate("abc"));
    assert!(!kind.validate("10px"));
    assert!(!kind.validate("10; } </style><script>alert(1)</script>"));
}

#[test]
fn test_hex_color_validation() {
    let kind = ValueKind::HexColor;
    assert!(kind.validate("#111"));
    assert!(kind.validate("#111111"));
    assert!(kind.validate("#fff"));
    assert!(kind.validate("#FFFFFF"));
    assert!(!kind.validate("red"));
    assert!(!kind.validate("#gg0000"));
    assert!(!kind.validate("#11111")); // 5 hex digits — invalid
    assert!(!kind.validate("111111")); // missing #
    assert!(!kind.validate("#111111; background: url(evil)"));
}

#[test]
fn test_every_registry_key_has_a_valid_default() {
    // Ensures no key was added to the registry with a default that
    // fails its own validation — would be caught immediately here.
    for comp in COMPONENTS {
        for kd in comp.keys {
            assert!(
                kd.kind.validate(kd.default),
                "component '{}' key '{}' has invalid default '{}'",
                comp.name,
                kd.key,
                kd.default
            );
        }
    }
}

#[test]
fn test_json_string_map_validation() {
    let kind = ValueKind::JsonStringMap { max_len: 4000 };
    assert!(kind.validate(r#"{"en":"Spoiler","ja":"ネタバレ"}"#));
    assert!(kind.validate("{}"));
    assert!(!kind.validate("not-json"));
    assert!(!kind.validate(r#"{"en": 42}"#)); // value not a string
    assert!(!kind.validate(r#"["array"]"#)); // not an object
}

#[test]
fn test_float_validation() {
    let kind = ValueKind::Float { min: 0.0, max: 8.0 };
    assert!(kind.validate("0"));
    assert!(kind.validate("1.5"));
    assert!(kind.validate("8.0"));
    assert!(!kind.validate("-0.1"));
    assert!(!kind.validate("8.1"));
    assert!(!kind.validate("abc"));
}

#[test]
fn test_list_components_includes_all() {
    let Json(list) = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(list_components());
    let names: Vec<_> = list.iter().map(|c| c.name.as_str()).collect();
    assert!(names.contains(&"spoiler"), "must list spoiler");
    assert!(names.contains(&"compare"), "must list compare");
    assert!(names.contains(&"carousel"), "must list carousel");
    assert!(names.contains(&"figure"), "must list figure");
}

/// The admin page shows only the name, label and icon of each component.
#[test]
fn component_list_carries_only_name_label_and_icon() {
    let Json(list) = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(list_components());
    let first = serde_json::to_value(&list[0]).unwrap();
    let mut keys: Vec<_> = first.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["icon", "label", "name"]);
}

/// No public element uses the Buttons settings yet, so the admin doesn't offer
/// them: the list leaves Buttons out and its config can't be read or saved.
#[test]
fn buttons_are_not_offered() {
    let Json(list) = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(list_components());
    assert!(!list.iter().any(|c| c.name == "buttons"));
    assert!(find_component("buttons").is_none());
}

// ── Handler-level round-trip tests ──────────────────────────────

use tempfile::TempDir;

async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
    let pool = sakka_db::test_support::pool().await;
    Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
}

/// Wrap an old-style flat body as a set-only patch.
fn set_patch(body: HashMap<String, String>) -> Json<ComponentConfigPatch> {
    Json(ComponentConfigPatch {
        set: body,
        reset: vec![],
    })
}

fn no_theme() -> axum::extract::Query<ThemeQuery> {
    axum::extract::Query(ThemeQuery { theme: None })
}

#[tokio::test]
async fn get_config_returns_defaults_for_compare() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let Json(config) = get_config(State(state), Path("compare".into()), no_theme())
        .await
        .expect("get compare config");

    assert_eq!(config.values.get("handle_color").unwrap(), "#ffffff");
    assert_eq!(config.values.get("handle_width").unwrap(), "3");
    assert_eq!(config.values.get("show_labels").unwrap(), "true");
}

#[tokio::test]
async fn get_config_returns_defaults_for_spoiler() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let Json(config) = get_config(State(state), Path("spoiler".into()), no_theme())
        .await
        .expect("get spoiler config");

    assert_eq!(config.values.get("blur_amount").unwrap(), "10");
    assert!(config.values.contains_key("reveal_preset"));
    assert!(config.values.contains_key("reveal_icon"));
    assert!(config.values.contains_key("reveal_translations"));
}

#[tokio::test]
async fn get_config_unknown_component_returns_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let err = get_config(State(state), Path("nonexistent".into()), no_theme())
        .await
        .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn update_config_persists_and_returns_new_values() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let mut body = HashMap::new();
    body.insert("handle_width".into(), "5".into());

    let Json(result) = update_config(
        State(state.clone()),
        Path("compare".into()),
        no_theme(),
        set_patch(body),
    )
    .await
    .expect("update compare config");

    assert_eq!(result.values.get("handle_width").unwrap(), "5");

    // Re-read to confirm persistence
    let Json(config) = get_config(State(state), Path("compare".into()), no_theme())
        .await
        .expect("re-read compare config");
    assert_eq!(config.values.get("handle_width").unwrap(), "5");
}

#[tokio::test]
async fn update_config_rejects_invalid_hex_color() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let mut body = HashMap::new();
    body.insert("handle_color".into(), "not-a-color".into());

    let err = update_config(
        State(state),
        Path("compare".into()),
        no_theme(),
        set_patch(body),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn update_config_rejects_out_of_range_integer() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let mut body = HashMap::new();
    body.insert("handle_width".into(), "99".into());

    let err = update_config(
        State(state),
        Path("compare".into()),
        no_theme(),
        set_patch(body),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn update_config_rejects_unknown_key() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let mut body = HashMap::new();
    body.insert("nonexistent_key".into(), "value".into());

    let err = update_config(
        State(state),
        Path("compare".into()),
        no_theme(),
        set_patch(body),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn update_spoiler_preset_and_translations_persist() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let translations = r#"{"en":"Custom label","fr":"Etiquette"}"#;
    let mut body = HashMap::new();
    body.insert("reveal_preset".into(), "custom".into());
    body.insert("reveal_translations".into(), translations.into());

    let Json(result) = update_config(
        State(state.clone()),
        Path("spoiler".into()),
        no_theme(),
        set_patch(body),
    )
    .await
    .expect("update spoiler config");

    assert_eq!(result.values.get("reveal_preset").unwrap(), "custom");
    assert_eq!(
        result.values.get("reveal_translations").unwrap(),
        translations
    );

    // Re-read
    let Json(config) = get_config(State(state), Path("spoiler".into()), no_theme())
        .await
        .expect("re-read spoiler config");
    assert_eq!(config.values.get("reveal_preset").unwrap(), "custom");
    assert_eq!(
        config.values.get("reveal_translations").unwrap(),
        translations
    );
}

#[tokio::test]
async fn update_spoiler_rejects_invalid_preset() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let mut body = HashMap::new();
    body.insert("reveal_preset".into(), "nonexistent".into());

    let err = update_config(
        State(state),
        Path("spoiler".into()),
        no_theme(),
        set_patch(body),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

// Regression: fix(engine) XSS — reveal_label must be HTML-escaped in fixture
#[tokio::test]
async fn regression_spoiler_fixture_escapes_reveal_label() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    // Store a malicious reveal_label directly in the DB
    // (bypassing validation — simulates a compromised admin)
    // Store a JSON blob with a malicious reveal_label
    sakka_db::theme_configs::set(
        &state.pool,
        "vanilla-base",
        "component",
        "spoiler",
        &serde_json::json!({"reveal_label": r#"<img src=x onerror=alert(1)>"#}),
    )
    .await
    .unwrap();

    let resp = spoiler_fixture(&state, None).await.unwrap();
    let body_bytes = axum::body::to_bytes(resp.into_body(), 1_000_000)
        .await
        .unwrap();
    let html = String::from_utf8_lossy(&body_bytes);

    // The raw <img> tag must NOT appear unescaped
    assert!(
        !html.contains(r#"<img src=x onerror=alert(1)>"#),
        "spoiler fixture must HTML-escape reveal_label — raw <img> found in output"
    );
    // Escaped form must appear instead
    assert!(
        html.contains("&lt;img") || html.contains("&lt;"),
        "spoiler fixture must contain HTML-escaped entities"
    );
}

#[tokio::test]
async fn update_spoiler_rejects_invalid_translations_json() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let mut body = HashMap::new();
    body.insert("reveal_translations".into(), "not-json".into());

    let err = update_config(
        State(state),
        Path("spoiler".into()),
        no_theme(),
        set_patch(body),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

// ── Shape + Button component registry tests ──────────────────────

#[test]
fn test_registry_contains_shape() {
    let def = find_component("shape").unwrap();
    let keys: Vec<_> = def.keys.iter().map(|k| k.key).collect();
    assert_eq!(keys, vec!["preset"]);
}

#[test]
fn test_shape_preset_validates() {
    let def = find_component("shape").unwrap();
    let preset = def.keys.iter().find(|k| k.key == "preset").unwrap();
    assert!(preset.kind.validate("sharp"));
    assert!(preset.kind.validate("soft"));
    assert!(preset.kind.validate("rounded"));
    assert!(!preset.kind.validate("pill"));
    assert!(!preset.kind.validate(""));
}

#[test]
fn test_cards_no_longer_has_shape() {
    let def = find_component("cards").unwrap();
    let keys: Vec<_> = def.keys.iter().map(|k| k.key).collect();
    assert!(
        !keys.contains(&"shape"),
        "cards.shape should be removed — use global shape component"
    );
    assert!(keys.contains(&"depth"));
    assert!(keys.contains(&"borders"));
    assert!(keys.contains(&"image_style"));
}

fn publish_preview_assets(output: &std::path::Path, files: &[&str]) {
    let generation = crate::publication::BuildGeneration::begin(output).unwrap();
    std::fs::write(generation.path().join("index.html"), "published homepage").unwrap();
    let assets = generation.path().join("static/preview");
    std::fs::create_dir_all(&assets).unwrap();
    for filename in files {
        std::fs::write(assets.join(filename), b"fixture asset").unwrap();
    }
    generation.publish().unwrap();
}

async fn fixture_html(state: Arc<AppState>, name: &str) -> String {
    let response = fixture(State(state), Path(name.to_string())).await.unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1_000_000)
        .await
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn fixture_images_follow_active_generation_and_ignore_legacy_output() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    publish_preview_assets(&state.output_dir, &["venus.jpg"]);
    let legacy = state.output_dir.join("static/preview");
    std::fs::create_dir_all(&legacy).unwrap();
    std::fs::write(legacy.join("goyo.jpg"), b"legacy only").unwrap();

    let html = fixture_html(state.clone(), "carousel").await;
    assert!(
        html.contains(r#"<img src="/static/preview/venus.jpg""#),
        "fixture must recognize an image existing only in the active generation"
    );
    assert!(
        !html.contains(r#"<img src="/static/preview/goyo.jpg""#),
        "fixture must not recognize a legacy-only image"
    );

    publish_preview_assets(&state.output_dir, &[]);
    std::fs::write(legacy.join("venus.jpg"), b"legacy only").unwrap();
    let html = fixture_html(state, "carousel").await;
    assert!(
        !html.contains(r#"<img src="/static/preview/venus.jpg""#),
        "fixture must not use a previous generation or legacy output image"
    );
}

#[tokio::test]
async fn fixture_videos_follow_active_generation_and_ignore_legacy_output() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    publish_preview_assets(&state.output_dir, &["bbb.mp4"]);
    let html = fixture_html(state.clone(), "spoiler").await;
    assert!(
        html.contains(r#"<video src="/static/preview/bbb.mp4""#),
        "fixture must recognize a video existing only in the active generation"
    );

    publish_preview_assets(&state.output_dir, &[]);
    let legacy = state.output_dir.join("static/preview");
    std::fs::create_dir_all(&legacy).unwrap();
    std::fs::write(legacy.join("bbb.mp4"), b"legacy only").unwrap();
    let html = fixture_html(state, "spoiler").await;
    assert!(
        !html.contains(r#"<video src="/static/preview/bbb.mp4""#),
        "fixture must not use a previous generation or legacy output video"
    );
    assert!(
        html.contains("bbb.mp4 not found"),
        "missing video retains its placeholder"
    );
}

#[tokio::test]
async fn fixture_spoiler_uses_placeholder_for_legacy_only_image_in_every_mode() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    publish_preview_assets(&state.output_dir, &[]);
    let legacy = state.output_dir.join("static/preview");
    std::fs::create_dir_all(&legacy).unwrap();
    std::fs::write(legacy.join("venus.jpg"), b"legacy only").unwrap();

    let html = fixture_html(state, "spoiler").await;
    assert!(
        !html.contains(r#"<img src="/static/preview/venus.jpg""#),
        "all spoiler modes must use the existing placeholder for a legacy-only image"
    );
    assert!(
        html.contains("Image preview"),
        "missing image retains its placeholder"
    );
}

// ── Saving publishes ─────────────────────────────────────────────────────────

/// Component settings are written into the built stylesheet, so a save must
/// request the rebuild that publishes it; nothing else starts one.
#[tokio::test]
async fn saving_a_component_setting_requests_one_rebuild() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let before = state.build_queue.requested();

    let _ = update_config(
        State(state.clone()),
        Path("cards".into()),
        theme_q("vanilla-base"),
        Json(ComponentConfigPatch {
            set: [("depth".to_string(), "elevated".to_string())].into(),
            reset: vec![],
        }),
    )
    .await
    .unwrap();

    assert_eq!(state.build_queue.requested(), before + 1);
}

#[tokio::test]
async fn resetting_a_component_setting_requests_one_rebuild() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let before = state.build_queue.requested();

    let _ = update_config(
        State(state.clone()),
        Path("cards".into()),
        theme_q("vanilla-base"),
        Json(ComponentConfigPatch {
            set: Default::default(),
            reset: vec!["depth".to_string()],
        }),
    )
    .await
    .unwrap();

    assert_eq!(state.build_queue.requested(), before + 1);
}

#[tokio::test]
async fn a_rejected_component_setting_requests_no_rebuild() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let before = state.build_queue.requested();

    let rejected = update_config(
        State(state.clone()),
        Path("cards".into()),
        theme_q("vanilla-base"),
        Json(ComponentConfigPatch {
            set: [("shape".to_string(), "rounded".to_string())].into(),
            reset: vec![],
        }),
    )
    .await;

    assert!(rejected.is_err());
    assert_eq!(state.build_queue.requested(), before);
}

/// Cards take their corner radius from the Shape component, as the built CSS
/// does, so the cards preview must too.
#[tokio::test]
async fn cards_fixture_uses_the_shape_preset() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let theme = resolve_theme(&state, None).await;
    sakka_db::theme_configs::set(
        &state.pool,
        &theme,
        "component",
        "shape",
        &serde_json::json!({ "preset": "sharp" }),
    )
    .await
    .unwrap();

    let html = fixture_html(state, "cards").await;

    assert!(html.contains("--radius: 0;"), "{html}");
}

/// Every component the editors list has a preview; a missing one showed the
/// raw 404 JSON inside the Shape and Buttons editors.
#[tokio::test]
async fn every_component_has_a_preview_fixture() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    for def in COMPONENTS {
        let response = fixture(State(state.clone()), Path(def.name.to_string()))
            .await
            .unwrap_or_else(|error| panic!("{} has no fixture: {error:?}", def.name));
        assert_eq!(
            response.status(),
            axum::http::StatusCode::OK,
            "{}",
            def.name
        );
    }
}

#[tokio::test]
async fn shape_fixture_shows_the_saved_preset() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let theme = resolve_theme(&state, None).await;
    let rounded = serde_json::json!({ "preset": "rounded" });
    sakka_db::theme_configs::set(&state.pool, &theme, "component", "shape", &rounded)
        .await
        .unwrap();

    let shape = fixture_html(state, "shape").await;

    assert!(shape.contains("--radius: 0.75rem;"), "{shape}");
}

/// The preview route is public and the generic config PUT stores any JSON, so
/// stored values are escaped where the cards preview prints them.
#[tokio::test]
async fn cards_fixture_escapes_stored_values() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let theme = resolve_theme(&state, None).await;
    for (name, config) in [
        (
            "cards",
            serde_json::json!({ "depth": "<b>d</b>", "borders": "<b>b</b>" }),
        ),
        ("shape", serde_json::json!({ "preset": "<b>s</b>" })),
    ] {
        sakka_db::theme_configs::set(&state.pool, &theme, "component", name, &config)
            .await
            .unwrap();
    }

    let html = fixture_html(state, "cards").await;

    assert!(!html.contains("<b>"), "{html}");
    assert!(html.contains("&lt;b&gt;d&lt;/b&gt;"), "{html}");
}

/// Component config reads and writes wait for the theme manifest without
/// holding the runtime thread.
#[cfg(unix)]
#[tokio::test]
async fn config_reads_the_theme_manifest_off_the_runtime_thread() {
    use crate::test_fifo::assert_reads_off_runtime;
    const MANIFEST: &[u8] = b"name = \"Flat\"\n\n[components.cards]\ndepth = \"flat\"\n";
    let tmp = TempDir::new().unwrap();
    std::fs::create_dir_all(tmp.path().join("themes/flat")).unwrap();
    let manifest = tmp.path().join("themes/flat/theme.toml");
    let state = make_state(tmp.path()).await;
    let theme = || {
        axum::extract::Query(ThemeQuery {
            theme: Some("flat".into()),
        })
    };

    let request = get_config(State(state.clone()), Path("cards".into()), theme());
    let Json(config) = assert_reads_off_runtime(&manifest, MANIFEST, request)
        .await
        .unwrap();
    assert_eq!(config.values["depth"], "flat");
    let body = set_patch(HashMap::from([("borders".to_string(), "none".to_string())]));
    let request = update_config(State(state), Path("cards".into()), theme(), body);
    let Json(config) = assert_reads_off_runtime(&manifest, MANIFEST, request)
        .await
        .unwrap();
    assert_eq!(config.values["depth"], "flat");
    assert_eq!(config.values["borders"], "none");
}
