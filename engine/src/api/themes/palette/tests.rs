use super::*;
use serde_json::{Value, json};
use std::fs;

fn tokens() -> Value {
    let mut values = serde_json::Map::new();
    for (name, var, color) in [
        ("paper", "--bg", "#fafafa"),
        ("ink", "--fg", "#222222"),
        ("accent", "--accent", "#2563eb"),
        ("muted", "--muted", "#666666"),
        ("rule", "--border", "#e5e5e5"),
        ("panel", "--card-bg", "#ffffff"),
    ] {
        values.insert(
            name.into(),
            json!({"$type":"color", "$value":color, "$extensions":{"sakka":{"cssVar":var}}}),
        );
    }
    json!({"color": values})
}

fn write_theme(root: &Path, name: &str, manifest: &str, data: &Value) {
    let dir = root.join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("theme.toml"), manifest).unwrap();
    fs::write(dir.join("tokens.json"), data.to_string()).unwrap();
}

#[test]
fn resolves_bundled_theme_colors_and_matches_public_tokens() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("scaffold/themes");
    let mut reader = PaletteReader::new(&root);
    for slug in ["vanilla-base", "codex", "editorial", "terminal"] {
        let palette = reader.resolve(slug, None).unwrap();
        let (base, delta) =
            sakka_content::render::manifest::resolve_token_layers(&root, slug).unwrap();
        let values = sakka_content::render::tokens::token_values(&base, delta.as_deref()).unwrap();
        let actual = serde_json::to_value(palette).unwrap();
        for role in ["paper", "ink", "accent", "muted", "rule", "panel"] {
            let expected =
                sakka_css::color::parse_srgba(&values[&format!("color.{role}")]).unwrap();
            assert_eq!(actual[role]["r"], expected[0], "{slug}/{role}");
            assert_eq!(actual[role]["g"], expected[1], "{slug}/{role}");
            assert_eq!(actual[role]["b"], expected[2], "{slug}/{role}");
            assert!(
                (actual[role]["a"].as_f64().unwrap() - f64::from(expected[3]) / 255.0).abs()
                    < 0.00001
            );
        }
    }
}

#[test]
fn inherited_colors_and_saved_overrides_match_css_cascade() {
    let root = tempfile::tempdir().unwrap();
    let mut base = tokens();
    base["color"]["muted"]["$value"] = json!("{color.ink}");
    write_theme(root.path(), "base", "name='Base'", &base);
    let delta = json!({"color":{"accent":tokens()["color"]["accent"].clone()}});
    write_theme(root.path(), "child", "inherits='base'", &delta);
    let overrides = json!({"color.ink":"#ff0000", "color.accent":"hsl(120 100% 50%)"});
    let p = PaletteReader::new(root.path())
        .resolve("child", Some(&overrides))
        .unwrap();
    assert_eq!((p.ink.r, p.ink.g, p.ink.b), (255, 0, 0));
    assert_eq!((p.accent.r, p.accent.g, p.accent.b), (0, 255, 0));
    assert_eq!((p.muted.r, p.muted.g, p.muted.b), (34, 34, 34));
}

#[test]
fn a_child_without_its_own_tokens_uses_the_parent_palette() {
    let root = tempfile::tempdir().unwrap();
    write_theme(root.path(), "base", "", &tokens());
    write_theme(root.path(), "child", "inherits='base'", &json!({}));
    fs::remove_file(root.path().join("child/tokens.json")).unwrap();
    let mut reader = PaletteReader::new(root.path());
    assert_eq!(reader.resolve("child", None), reader.resolve("base", None));
    assert!(reader.resolve("child", None).is_some());
}

#[test]
fn unrelated_unsafe_style_tokens_cannot_inject_gallery_styles() {
    let root = tempfile::tempdir().unwrap();
    let mut data = tokens();
    data["type"] = json!({"font":{"$type":"fontFamily", "$value":"url(https://example.invalid/font)", "$extensions":{"sakka":{"cssVar":"--font-body"}}}});
    write_theme(root.path(), "test", "", &data);
    let palette = PaletteReader::new(root.path())
        .resolve("test", None)
        .unwrap();
    assert!(!serde_json::to_string(&palette).unwrap().contains("url"));
}

#[test]
fn rejects_alias_cycles_missing_targets_and_excessive_depth() {
    let root = tempfile::tempdir().unwrap();
    for value in ["{color.accent}", "{color.unknown}", "{color.loop}"] {
        let mut data = tokens();
        data["color"]["accent"]["$value"] = json!(value);
        data["color"]["loop"] = json!({"$type":"color", "$value":"{color.accent}"});
        write_theme(root.path(), "test", "", &data);
        assert!(
            PaletteReader::new(root.path())
                .resolve("test", None)
                .is_none(),
            "{value}"
        );
    }
    let mut data = tokens();
    data["color"]["accent"]["$value"] = json!("{color.link0}");
    for i in 0..32 {
        data["color"][format!("link{i}")] =
            json!({"$type":"color", "$value":format!("{{color.link{}}}", i+1)});
    }
    data["color"]["link32"] = json!({"$type":"color", "$value":"red"});
    write_theme(root.path(), "test", "", &data);
    assert!(
        PaletteReader::new(root.path())
            .resolve("test", None)
            .is_none()
    );
}

#[test]
fn rejects_non_colors_injection_and_invalid_alpha() {
    let root = tempfile::tempdir().unwrap();
    for value in [
        "url(https://example.invalid/a)",
        "red;--bg:black",
        "var(--bg)",
        "currentColor",
        "</style><script>x</script>",
    ] {
        let mut data = tokens();
        data["color"]["accent"]["$value"] = json!(value);
        write_theme(root.path(), "test", "", &data);
        assert!(
            PaletteReader::new(root.path())
                .resolve("test", None)
                .is_none()
        );
        write_theme(root.path(), "test", "", &tokens());
        assert!(
            PaletteReader::new(root.path())
                .resolve("test", Some(&json!({"color.accent":value})))
                .is_none()
        );
    }
    for alpha in [json!(-0.1), json!(1.1), json!("NaN"), Value::Null] {
        let mut data = tokens();
        data["color"]["rule"]["$extensions"]["sakka"]["alpha"] = alpha;
        write_theme(root.path(), "test", "", &data);
        assert!(
            PaletteReader::new(root.path())
                .resolve("test", None)
                .is_none()
        );
    }
}

#[test]
fn missing_duplicate_and_non_color_roles_are_unavailable() {
    let root = tempfile::tempdir().unwrap();
    let mut missing = tokens();
    missing["color"].as_object_mut().unwrap().remove("paper");
    let mut duplicate = tokens();
    duplicate["color"]["alias"] = duplicate["color"]["paper"].clone();
    let mut wrong_type = tokens();
    wrong_type["color"]["paper"]["$type"] = json!("string");
    for data in [missing, duplicate, wrong_type] {
        write_theme(root.path(), "test", "", &data);
        assert!(
            PaletteReader::new(root.path())
                .resolve("test", None)
                .is_none()
        );
    }
}

#[test]
fn paths_and_inheritance_cannot_escape_theme_metadata() {
    let root = tempfile::tempdir().unwrap();
    for manifest in [
        "tokens='../other/tokens.json'",
        "tokens='/etc/passwd'",
        "tokens='C:\\tokens.json'",
        "tokens='tokens.json:stream'",
        "tokens='static/style.css'",
        "inherits='../other'",
        "inherits='test'",
        "inherits='/other'",
    ] {
        write_theme(root.path(), "test", manifest, &tokens());
        assert!(
            PaletteReader::new(root.path())
                .resolve("test", None)
                .is_none(),
            "{manifest}"
        );
    }
    write_theme(root.path(), "test", "inherits='other'", &tokens());
    write_theme(root.path(), "other", "inherits='test'", &tokens());
    assert!(
        PaletteReader::new(root.path())
            .resolve("test", None)
            .is_none()
    );
    for slug in ["../test", "C:\\test", ".", "test/../test"] {
        assert!(
            PaletteReader::new(root.path())
                .resolve(slug, None)
                .is_none()
        );
    }
}

#[test]
fn file_size_token_count_and_override_limits_fail_closed() {
    let root = tempfile::tempdir().unwrap();
    write_theme(root.path(), "test", "", &tokens());
    fs::write(
        root.path().join("test/tokens.json"),
        " ".repeat(MAX_FILE_BYTES + 1),
    )
    .unwrap();
    assert!(
        PaletteReader::new(root.path())
            .resolve("test", None)
            .is_none()
    );
    write_theme(
        root.path(),
        "test",
        &" ".repeat(MAX_FILE_BYTES + 1),
        &tokens(),
    );
    assert!(
        PaletteReader::new(root.path())
            .resolve("test", None)
            .is_none()
    );
    let mut data = tokens();
    for i in 0..600 {
        data["color"][format!("extra{i}")] = json!({"$type":"color", "$value":"red"});
    }
    write_theme(root.path(), "test", "", &data);
    assert!(
        PaletteReader::new(root.path())
            .resolve("test", None)
            .is_none()
    );
    write_theme(root.path(), "test", "", &tokens());
    for overrides in [
        json!({"color.accent": "a".repeat(257)}),
        json!(42),
        Value::Null,
    ] {
        assert!(
            PaletteReader::new(root.path())
                .resolve("test", Some(&overrides))
                .is_none()
        );
    }
}

#[test]
fn palette_does_not_need_css_images_fonts_or_scripts_and_refreshes() {
    let root = tempfile::tempdir().unwrap();
    write_theme(root.path(), "test", "", &tokens());
    let first = PaletteReader::new(root.path())
        .resolve("test", None)
        .unwrap();
    let mut data = tokens();
    data["color"]["accent"]["$value"] = json!("#ffb000");
    write_theme(root.path(), "test", "", &data);
    let second = PaletteReader::new(root.path())
        .resolve("test", None)
        .unwrap();
    assert_ne!(first.accent, second.accent);
    fs::remove_file(root.path().join("test/tokens.json")).unwrap();
    assert!(
        PaletteReader::new(root.path())
            .resolve("test", None)
            .is_none()
    );
}

#[tokio::test]
async fn saved_theme_creation_succeeds_when_optional_palette_lookup_fails() {
    use crate::api::{auth::AuthUser, themes::catalog};
    use axum::{Extension, Json, extract::State};
    use std::sync::Arc;

    let root = tempfile::tempdir().unwrap();
    write_theme(&root.path().join("themes"), "base", "", &tokens());
    let pool = sakka_db::test_support::pool().await;
    let state = Arc::new(crate::serve::test_app_state(root.path(), pool).await);
    let headers = catalog::tests::operator_headers(&state).await;
    fs::write(root.path().join("themes/base/tokens.json"), "{").unwrap();
    let payload = serde_json::from_value(json!({"name":"Created", "from":"base"})).unwrap();
    let result = catalog::create(
        State(state),
        Extension(AuthUser {
            id: 1,
            username: "tester".into(),
            role: "admin".into(),
        }),
        headers,
        Json(payload),
    )
    .await;
    assert!(root.path().join("themes/created/tokens.json").exists());
    assert!(
        result.is_ok(),
        "the theme is already saved; palette failure must not report creation failure"
    );
    assert!(result.unwrap().0.palette.is_none());
}
