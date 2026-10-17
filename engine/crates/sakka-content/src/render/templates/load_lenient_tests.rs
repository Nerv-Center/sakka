use super::*;

fn tmp_dir(suffix: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sakka_load_lenient_test_{suffix}_{}",
        std::process::id()
    ));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A non-default theme whose template fails to parse (here: a filter Tera
/// doesn't know — `finalize_templates` rejects it while adding the raw
/// template, the same class of failure a Tera version bump can trigger in
/// a pre-existing theme clone, e.g. a filter removed between majors) is
/// excluded rather than failing the whole call; the healthy default theme
/// still loads.
#[test]
fn excludes_broken_non_default_theme() {
    let root = tmp_dir("broken_non_default");
    std::fs::create_dir_all(root.join("vanilla-base")).unwrap();
    std::fs::write(root.join("vanilla-base").join("page.html"), "<p>ok</p>").unwrap();
    std::fs::create_dir_all(root.join("broken")).unwrap();
    std::fs::write(
        root.join("broken").join("page.html"),
        "<p>{{ 1 | no_such_filter }}</p>",
    )
    .unwrap();

    let (engine, excluded) =
        TemplateEngine::load_lenient(&root, &["vanilla-base", "broken"], "vanilla-base")
            .expect("a non-default theme's failure must not fail the whole load");

    assert_eq!(excluded.len(), 1);
    assert_eq!(excluded[0].0, "broken");
    assert!(
        excluded[0].1.contains("no_such_filter") || excluded[0].1.contains("filter"),
        "the reason must name the underlying cause, not just the theme: {}",
        excluded[0].1
    );
    assert!(
        engine.has_template("vanilla-base", "page.html"),
        "the healthy default theme must still load"
    );
    assert!(
        !engine.engines.contains_key("broken"),
        "the broken theme must not be present in the engine at all"
    );

    std::fs::remove_dir_all(&root).ok();
}

/// A non-default theme with no directory at all (e.g. a dangling
/// `theme_assignments` row surviving as a bare name) is excluded the same
/// way as a parse failure — the exclusion path doesn't care *why* a theme
/// couldn't be loaded. The reason names the missing directory.
#[test]
fn excludes_missing_non_default_theme_directory() {
    let root = tmp_dir("missing_non_default");
    std::fs::create_dir_all(root.join("vanilla-base")).unwrap();
    std::fs::write(root.join("vanilla-base").join("page.html"), "<p>ok</p>").unwrap();

    let (engine, excluded) =
        TemplateEngine::load_lenient(&root, &["vanilla-base", "ghost"], "vanilla-base")
            .expect("a missing non-default theme directory must not fail the whole load");

    assert_eq!(excluded.len(), 1);
    assert_eq!(excluded[0].0, "ghost");
    assert!(
        excluded[0].1.contains("not found"),
        "the reason must say the directory was not found: {}",
        excluded[0].1
    );
    assert!(engine.has_template("vanilla-base", "page.html"));

    std::fs::remove_dir_all(&root).ok();
}

/// The default theme itself failing to load stays fatal — there is
/// nothing left to fall content back onto.
#[test]
fn default_theme_failure_is_fatal() {
    let root = tmp_dir("default_broken");
    std::fs::create_dir_all(root.join("vanilla-base")).unwrap();
    std::fs::write(
        root.join("vanilla-base").join("page.html"),
        "<p>{{ 1 | no_such_filter }}</p>",
    )
    .unwrap();

    let result = TemplateEngine::load_lenient(&root, &["vanilla-base"], "vanilla-base");
    assert!(
        result.is_err(),
        "the default theme's own failure must propagate"
    );

    std::fs::remove_dir_all(&root).ok();
}

/// When every requested theme loads cleanly, `excluded` is empty and both
/// engines are present — the common case must not regress.
#[test]
fn returns_no_exclusions_when_everything_loads() {
    let root = tmp_dir("all_healthy");
    std::fs::create_dir_all(root.join("vanilla-base")).unwrap();
    std::fs::write(root.join("vanilla-base").join("page.html"), "<p>base</p>").unwrap();
    std::fs::create_dir_all(root.join("terminal")).unwrap();
    std::fs::write(root.join("terminal").join("page.html"), "<p>terminal</p>").unwrap();

    let (engine, excluded) =
        TemplateEngine::load_lenient(&root, &["vanilla-base", "terminal"], "vanilla-base")
            .expect("healthy themes must load");

    assert!(excluded.is_empty());
    assert!(engine.has_template("vanilla-base", "page.html"));
    assert!(engine.has_template("terminal", "page.html"));

    std::fs::remove_dir_all(&root).ok();
}
