use super::*;
use std::fs;
use tera::Context;

#[test]
fn nested_theme_templates_and_cache_follow_all_ancestors() {
    let tmp = tempfile::tempdir().unwrap();
    setup_fixture(tmp.path());
    let grandchild = tmp.path().join("grandchild");
    fs::create_dir(&grandchild).unwrap();
    fs::write(grandchild.join("theme.toml"), "inherits = \"child\"\n").unwrap();
    fs::write(grandchild.join("shared.html"), "GRANDCHILD").unwrap();
    let before = TemplateEngine::load_cached(tmp.path(), "grandchild").unwrap();
    assert_eq!(
        before
            .render("grandchild", "home.html", &Context::new())
            .unwrap(),
        "BASE-HOME"
    );
    assert_eq!(
        before
            .render("grandchild", "shared.html", &Context::new())
            .unwrap(),
        "GRANDCHILD"
    );
    fs::write(tmp.path().join("base/home.html"), "CHANGED BASE HOME").unwrap();
    let after = TemplateEngine::load_cached(tmp.path(), "grandchild").unwrap();
    assert!(!Arc::ptr_eq(&before, &after));
    assert_eq!(
        after
            .render("grandchild", "home.html", &Context::new())
            .unwrap(),
        "CHANGED BASE HOME"
    );
}

#[test]
fn theme_inheritance_rejects_cycles_and_external_paths() {
    let tmp = tempfile::tempdir().unwrap();
    setup_fixture(tmp.path());
    fs::write(tmp.path().join("base/theme.toml"), "inherits = \"child\"\n").unwrap();
    assert!(TemplateEngine::load(tmp.path(), &["child"]).is_err());
    fs::write(
        tmp.path().join("child/theme.toml"),
        "inherits = \"../outside\"\n",
    )
    .unwrap();
    assert!(TemplateEngine::load(tmp.path(), &["child"]).is_err());
}

/// Build a temporary directory tree for theme inheritance tests.
///
/// Layout created under `tmp_root`:
///   base/home.html      → "BASE-HOME"
///   base/shared.html    → "BASE-SHARED"
///   child/theme.toml    → `inherits = "base"`
///   child/shared.html   → "CHILD-SHARED"
fn setup_fixture(tmp_root: &std::path::Path) {
    let base = tmp_root.join("base");
    let child = tmp_root.join("child");
    fs::create_dir_all(&base).unwrap();
    fs::create_dir_all(&child).unwrap();

    fs::write(base.join("home.html"), "BASE-HOME").unwrap();
    fs::write(base.join("shared.html"), "BASE-SHARED").unwrap();

    fs::write(child.join("theme.toml"), "inherits = \"base\"\n").unwrap();
    fs::write(child.join("shared.html"), "CHILD-SHARED").unwrap();
}

fn tmp_dir(suffix: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sakka_theme_inherit_test_{suffix}_{}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

// ------------------------------------------------------------------
// theme_inherits

#[test]
fn theme_inherits_returns_some_for_child() {
    let root = tmp_dir("inherits_child");
    setup_fixture(&root);
    let child_dir = root.join("child");
    assert_eq!(theme_inherits(&child_dir), Some("base".to_string()));
    fs::remove_dir_all(&root).ok();
}

#[test]
fn theme_inherits_returns_none_for_base() {
    let root = tmp_dir("inherits_base");
    setup_fixture(&root);
    let base_dir = root.join("base");
    assert_eq!(theme_inherits(&base_dir), None);
    fs::remove_dir_all(&root).ok();
}

#[test]
fn theme_inherits_returns_none_when_no_toml() {
    let root = tmp_dir("inherits_no_toml");
    let dir = root.join("bare");
    fs::create_dir_all(&dir).unwrap();
    assert_eq!(theme_inherits(&dir), None);
    fs::remove_dir_all(&root).ok();
}

// ------------------------------------------------------------------
// load + render with inheritance

#[test]
fn inherited_template_falls_back_to_base() {
    let root = tmp_dir("load_inherit");
    setup_fixture(&root);

    let engine = TemplateEngine::load(&root, &["base", "child"]).expect("load should succeed");
    let ctx = Context::new();

    // child has no home.html — must fall back to base's copy.
    let out = engine
        .render("child", "home.html", &ctx)
        .expect("render child/home.html should succeed");
    assert_eq!(
        out.trim(),
        "BASE-HOME",
        "child should inherit home.html from base"
    );

    fs::remove_dir_all(&root).ok();
}

#[test]
fn child_template_overrides_base() {
    let root = tmp_dir("load_override");
    setup_fixture(&root);

    let engine = TemplateEngine::load(&root, &["base", "child"]).expect("load should succeed");
    let ctx = Context::new();

    // child has its own shared.html — it must win over base's copy.
    let out = engine
        .render("child", "shared.html", &ctx)
        .expect("render child/shared.html should succeed");
    assert_eq!(
        out.trim(),
        "CHILD-SHARED",
        "child's shared.html must override base"
    );

    fs::remove_dir_all(&root).ok();
}

#[test]
fn base_theme_is_unaffected_by_inheritance() {
    let root = tmp_dir("load_base_unchanged");
    setup_fixture(&root);

    let engine = TemplateEngine::load(&root, &["base", "child"]).expect("load should succeed");
    let ctx = Context::new();

    // base loads its own templates; child's overrides must not bleed back.
    let out = engine
        .render("base", "shared.html", &ctx)
        .expect("render base/shared.html should succeed");
    assert_eq!(
        out.trim(),
        "BASE-SHARED",
        "base must not be affected by child's override"
    );

    fs::remove_dir_all(&root).ok();
}

#[test]
fn child_has_template_from_base() {
    let root = tmp_dir("has_template_inherit");
    setup_fixture(&root);

    let engine = TemplateEngine::load(&root, &["base", "child"]).expect("load should succeed");

    // home.html is registered for child (inherited from base).
    assert!(
        engine.has_template("child", "home.html"),
        "child should report home.html as available (inherited)"
    );
    // shared.html is registered for child (own file).
    assert!(
        engine.has_template("child", "shared.html"),
        "child should report shared.html as available (own)"
    );

    fs::remove_dir_all(&root).ok();
}

#[test]
fn missing_base_dir_returns_error() {
    let root = tmp_dir("missing_base");
    // Create only child with an inherits pointing to a non-existent base.
    let child = root.join("child");
    fs::create_dir_all(&child).unwrap();
    fs::write(child.join("theme.toml"), "inherits = \"ghost-base\"\n").unwrap();
    fs::write(child.join("page.html"), "CHILD").unwrap();

    let result = TemplateEngine::load(&root, &["child"]);
    assert!(
        result.is_err(),
        "load must fail when inherited base dir is missing"
    );

    fs::remove_dir_all(&root).ok();
}

/// End-to-end lock on the REAL scaffold: terminal (which inherits vanilla-base)
/// resolves every inheritance layer — token base+delta, template fallback to
/// base — while keeping its own curated editable manifest (the manifest is
/// per-theme by design, NOT inherited). Guards the whole keystone against a
/// future refactor silently breaking one layer.
#[test]
fn terminal_inherits_across_layers_on_real_scaffold() {
    use crate::render::manifest::{ThemeManifest, resolve_token_layers};
    let scaffold = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");

    // Tokens: base = vanilla-base set, delta = terminal's own.
    let (base, delta) = resolve_token_layers(&scaffold, "terminal").unwrap();
    assert!(delta.is_some(), "terminal carries a delta layer");
    assert!(
        base.contains("\"paper\""),
        "base is the vanilla-base token set"
    );

    // Templates: terminal inherits the base templates it does not override.
    let engine = TemplateEngine::load(&scaffold, &["vanilla-base", "terminal"]).unwrap();
    assert!(
        engine.has_template("terminal", "base.html"),
        "terminal inherits base.html from vanilla-base"
    );

    // Manifest: per-theme by design — terminal curates its OWN editable surface.
    let manifest = ThemeManifest::load(&scaffold.join("terminal"))
        .unwrap()
        .unwrap();
    assert_eq!(manifest.inherits.as_deref(), Some("vanilla-base"));
    assert!(
        manifest.editable.contains_key("color.accent"),
        "terminal declares its own editable surface"
    );
}

#[test]
fn load_cached_reuses_until_templates_change() {
    // A unique temp theme dir (not the shared scaffold) so we can mutate it.
    let tmp = std::env::temp_dir().join(format!("sakka-tmpl-cache-{}", std::process::id()));
    let theme = tmp.join("t");
    std::fs::remove_dir_all(&tmp).ok();
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(theme.join("page.html"), "<p>one</p>").unwrap();

    let e1 = TemplateEngine::load_cached(&tmp, "t").unwrap();
    let e2 = TemplateEngine::load_cached(&tmp, "t").unwrap();
    assert!(
        Arc::ptr_eq(&e1, &e2),
        "unchanged templates reuse the cached engine"
    );

    // A content edit (different size, so robust to coarse mtime) must rebuild.
    std::fs::write(theme.join("page.html"), "<p>two — longer than before</p>").unwrap();
    let e3 = TemplateEngine::load_cached(&tmp, "t").unwrap();
    assert!(
        !Arc::ptr_eq(&e1, &e3),
        "a template edit invalidates the cache"
    );

    std::fs::remove_dir_all(&tmp).ok();
}

#[test]
fn load_cached_refreshes_manifest_only_sidebar_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let theme = tmp.path().join("test");
    std::fs::create_dir(&theme).unwrap();
    std::fs::write(theme.join("page.html"), "page").unwrap();
    let before = TemplateEngine::load_cached(tmp.path(), "test").unwrap();
    assert!(!before.supports_sidebar("test"));
    std::fs::write(theme.join("theme.toml"), "[regions]\nsidebar = true\n").unwrap();
    let after = TemplateEngine::load_cached(tmp.path(), "test").unwrap();
    assert!(after.supports_sidebar("test"));
}
