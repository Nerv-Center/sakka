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
