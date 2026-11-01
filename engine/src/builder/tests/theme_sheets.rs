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
