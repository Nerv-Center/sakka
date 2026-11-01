//! What a child theme with its own `static/style.css` publishes: which sheets
//! it gets, where they rank, and that no stylesheet can abort a build.

use super::*;

/// A project with the base theme and a child `mine` as the default theme, whose
/// `static/style.css` is `css`.
fn project_with_child(tmp: &TempDir, css: &str) -> PathBuf {
    fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"https://example.com\"\ndefault_theme = \"mine\"\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let child = tmp.path().join("themes/mine");
    fs::create_dir_all(child.join("static")).unwrap();
    fs::write(child.join("theme.toml"), "inherits = \"vanilla-base\"\n").unwrap();
    fs::write(child.join("static/style.css"), css).unwrap();
    child
}

/// Run the command-line build of `project` on a 1 MiB stack, the size of a
/// Windows main thread, and return the published `style.css`. A stack overflow
/// aborts the whole test run: it cannot be caught.
fn build_on_small_stack(project: &Path) -> String {
    let project = project.to_owned();
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(move || {
            let out = project.join("public");
            crate::builder::build(
                &project,
                &out,
                false,
                &Default::default(),
                "{}",
                "",
                &[],
                None,
                true,
                None,
                &Default::default(),
            )
            .unwrap();
            let snapshot = crate::publication::Snapshot::open(&out).unwrap();
            fs::read_to_string(snapshot.path().join("static/style.css")).unwrap()
        })
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn an_import_chain_too_deep_publishes_unbundled_and_the_site_builds() {
    let tmp = TempDir::new().unwrap();
    let child = project_with_child(
        &tmp,
        "@import \"f0.css\" layer(a);\n.mine-rule { color: red; }\n",
    );
    for i in 0..300 {
        fs::write(
            child.join(format!("static/f{i}.css")),
            format!(
                "@import \"f{}.css\" layer(a);\n.r{i} {{ color: red; }}\n",
                i + 1
            ),
        )
        .unwrap();
    }
    fs::write(child.join("static/f300.css"), ".end { color: red; }\n").unwrap();

    let css = build_on_small_stack(tmp.path());
    assert!(css.contains("@import"), "the imports stay for the browser");
    assert!(css.contains(".mine-rule"));
}

fn nested_media(depth: usize) -> String {
    format!(
        "{}.deep {{ color: red; }}{}",
        "@media screen {".repeat(depth),
        "}".repeat(depth)
    )
}

#[test]
fn a_theme_nested_too_deep_builds_and_stays_unminified() {
    let tmp = TempDir::new().unwrap();
    project_with_child(
        &tmp,
        &format!("{}\n.mine-rule {{ color: red; }}\n", nested_media(1000)),
    );

    let css = build_on_small_stack(tmp.path());
    assert!(
        css.contains(".mine-rule { color: red; }"),
        "left unminified"
    );
    assert!(css.contains(&nested_media(1000)), "left as written");
}

/// The deepest stylesheet still parsed, and the deepest import chain still
/// bundled, fit the stack of the command-line build in a debug build too.
#[test]
fn the_deepest_stylesheet_allowed_builds_minified() {
    let tmp = TempDir::new().unwrap();
    let child = project_with_child(&tmp, "@import \"f0.css\" layer(a);\n");
    let last = sakka_css::imports::MAX_IMPORT_DEPTH - 1;
    for i in 0..last {
        fs::write(
            child.join(format!("static/f{i}.css")),
            format!("@import \"f{}.css\" layer(a);\n", i + 1),
        )
        .unwrap();
    }
    fs::write(child.join(format!("static/f{last}.css")), nested_media(15)).unwrap();

    let css = build_on_small_stack(tmp.path());
    assert!(css.contains(".deep{color:red}"), "minified");
    assert!(!css.contains("@import"), "bundled");
}

#[tokio::test]
async fn custom_css_nested_too_deep_builds() {
    let tmp = TempDir::new().unwrap();
    project_with_child(&tmp, ".mine-rule { color: red; }\n");
    let pool = sakka_db::test_support::pool().await;
    let snippets = serde_json::json!([{
        "id": "deep", "name": "Deep", "type": "css", "enabled": true, "sort_order": 0,
        "code": nested_media(1000),
    }]);
    sakka_db::settings::set(
        &pool,
        sakka_db::settings::SITE_CUSTOM_SNIPPETS,
        &snippets.to_string(),
    )
    .await
    .unwrap();

    let out = tmp.path().join("public");
    crate::builder::BuildQueue::new(tmp.path().to_path_buf(), out.clone(), pool)
        .build()
        .await
        .unwrap();

    let snapshot = crate::publication::Snapshot::open(&out).unwrap();
    let css = fs::read_to_string(snapshot.path().join("static/style.css")).unwrap();
    assert!(
        css.contains(&nested_media(1000)),
        "the snippet is published"
    );
}

/// Publish `mine` and its parents into a temporary folder.
fn publish_child(tmp: &TempDir) -> String {
    let out = tmp.path().join("out");
    copy_theme_static_assets(
        &tmp.path().join("themes"),
        &out,
        "mine",
        &["mine", "vanilla-base"],
    )
    .unwrap();
    fs::read_to_string(out.join("static/style.css")).unwrap()
}

/// Rules from a local import with no layer used to lose to the token sheet.
/// Left outside every layer they would beat tokens, settings and saved edits.
#[test]
fn an_unlayered_local_import_loses_to_the_tokens() {
    let tmp = TempDir::new().unwrap();
    let child = project_with_child(
        &tmp,
        "@import url(\"over.css\");\n.mine-rule { color: red; }\n",
    );
    fs::write(
        child.join("static/over.css"),
        "@import url(\"nested.css\");\n:root { --accent: #010203; }\n",
    )
    .unwrap();
    fs::write(
        child.join("static/nested.css"),
        ".nested-rule { color: red; }\n",
    )
    .unwrap();
    fs::write(
        child.join("tokens.json"),
        r##"{ "color": { "accent": { "$type": "color", "$value": "#c0ffee", "$extensions": { "sakka": { "cssVar": "--accent" } } } } }"##,
    )
    .unwrap();

    let css = publish_child(&tmp);
    assert!(!css.contains("@import"), "inlined:\n{css}");
    for rule in ["--accent: #010203", ".nested-rule"] {
        assert_eq!(
            super::themes::outermost_block(&css, rule).as_deref(),
            Some("@layer theme"),
            "{rule}"
        );
    }
    assert!(
        !css.contains("theme.theme") && !css.contains("@layer theme {\n@layer theme"),
        "a nested import joins its parent's layer:\n{css}"
    );
    assert_eq!(
        super::themes::outermost_block(&css, "--accent: #c0ffee").as_deref(),
        Some("@layer sakka-tokens")
    );
}

/// A remote stylesheet with no layer cannot be inlined; the browser ranks what
/// it loads by the layer on the statement, conditions after it.
#[test]
fn an_unlayered_remote_import_gets_the_theme_layer() {
    let tmp = TempDir::new().unwrap();
    project_with_child(
        &tmp,
        "@import url(\"https://fonts.example/a.css\");\n\
         @import \"https://fonts.example/b.css\" supports(display: grid) screen;\n\
         @import url(\"https://fonts.example/c.css\") layer(mine);\n\
         .mine-rule { color: red; }\n",
    );

    let css = publish_child(&tmp);
    for statement in [
        "@import url(\"https://fonts.example/a.css\") layer(theme);",
        "@import \"https://fonts.example/b.css\" layer(theme) supports(display: grid) screen;",
        "@import url(\"https://fonts.example/c.css\") layer(mine);",
    ] {
        assert!(css.contains(statement), "{statement} in:\n{css}");
    }
}

/// When bundling fails the browser resolves the imports, and they must rank
/// with the theme all the same.
#[test]
fn an_unlayered_import_keeps_the_theme_layer_when_published_unbundled() {
    let tmp = TempDir::new().unwrap();
    let child = project_with_child(
        &tmp,
        "@import url(\"over.css\");\n@import url(\"gone.css\") layer(mine);\n",
    );
    fs::write(
        child.join("static/over.css"),
        ":root { --accent: #010203; }\n",
    )
    .unwrap();

    let css = publish_child(&tmp);
    assert!(
        css.contains("@import url(\"over.css\") layer(theme);"),
        "{css}"
    );
    assert!(
        css.contains("@import url(\"gone.css\") layer(mine);"),
        "{css}"
    );
}
