//! Publication must load themes selected only by standalone section pages.
use super::*;

#[test]
fn page_only_theme_is_loaded_by_public_build() {
    let tmp = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"https://example.com\"\n",
    )
    .unwrap();
    fs::create_dir_all(tmp.path().join("content")).unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let theme = tmp.path().join("themes/game");
    fs::create_dir_all(&theme).unwrap();
    fs::write(theme.join("theme.toml"), "inherits = \"vanilla-base\"\n").unwrap();
    let pages = [crate::builder::PageData {
        slug: "release".into(),
        title: "Game release".into(),
        mode: "sections".into(),
        body: serde_json::json!({"theme":"game","sections":[]}).to_string(),
        layout: "default".into(),
        in_nav: true,
        snippets: Default::default(),
    }];
    let out = tmp.path().join("output");
    build(
        tmp.path(),
        &out,
        false,
        &Default::default(),
        "",
        "[]",
        &pages,
        None,
        false,
        None,
        &Default::default(),
    )
    .unwrap();
    let html = fs::read_to_string(out.join("release/index.html")).unwrap();
    assert!(html.contains("/static/themes/game/style.css"));
}
