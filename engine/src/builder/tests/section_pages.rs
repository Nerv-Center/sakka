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
        &Default::default(),
        &pages,
        None,
        false,
        None,
        &Default::default(),
        &crate::media_read::NoMediaRows,
        Default::default(),
    )
    .unwrap();
    let html = fs::read_to_string(out.join("release/index.html")).unwrap();
    assert!(html.contains("/static/themes/game/style.css"));
}

#[test]
fn section_archive_build_writes_distinct_static_pages() {
    let tmp = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("sakka.toml"),
        "title='News'\nbase_url='https://example.com'\n",
    )
    .unwrap();
    let category = tmp.path().join("content/news/general");
    fs::create_dir_all(&category).unwrap();
    fs::write(tmp.path().join("content/news/_space.toml"), "name='News'\n").unwrap();
    for (slug, date) in [("first", "2026-01-02"), ("second", "2026-01-01")] {
        fs::write(
            category.join(format!("{slug}.typ")),
            format!("---\ntitle='{slug}'\ndate='{date}'\n---\nHello"),
        )
        .unwrap();
    }
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let pages = [crate::builder::PageData { slug: "archive".into(), title: "Archive".into(), mode: "sections".into(),
        body: serde_json::json!({"sections":[{"id":"news","name":"News","type":"posts","count":1,"pagination":true}]}).to_string(),
        layout: "default".into(), in_nav: false, snippets: Default::default() }];
    let out = tmp.path().join("output");
    build(
        tmp.path(),
        &out,
        false,
        &Default::default(),
        "",
        &Default::default(),
        &pages,
        None,
        false,
        None,
        &Default::default(),
        &crate::media_read::NoMediaRows,
        Default::default(),
    )
    .unwrap();
    let first = fs::read_to_string(out.join("archive/index.html")).unwrap();
    let second = fs::read_to_string(out.join("archive/page/2/index.html")).unwrap();
    assert!(first.contains("/archive/page/2/"));
    assert!(second.contains("/news/general/second/"));
    assert!(!second.contains("/news/general/first/"));
    assert!(!out.join("archive/page/3/index.html").exists());
}

#[test]
fn space_portal_export_renders_at_its_native_index_and_archive() {
    let tmp = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("sakka.toml"),
        "title='Site'\nbase_url='https://example.test'\n",
    )
    .unwrap();
    let category = tmp.path().join("content/news/general");
    fs::create_dir_all(&category).unwrap();
    fs::write(
        category.parent().unwrap().join("_space.toml"),
        "name='News'\n",
    )
    .unwrap();
    for (slug, date) in [("first", "2026-01-02"), ("second", "2026-01-01")] {
        fs::write(
            category.join(format!("{slug}.typ")),
            format!("---\ntitle='{slug}'\ndate='{date}'\n---\nBody"),
        )
        .unwrap();
    }
    fs::write(
        category.parent().unwrap().join("_portal.json"),
        serde_json::json!({"version":2,"sections":[
            {"id":"intro","name":"Intro","type":"text","body":"Authored Portal"},
            {"id":"feed","name":"Posts","type":"posts","count":1,"pagination":true}
        ]})
        .to_string(),
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let output = tmp.path().join("output");
    build(
        tmp.path(),
        &output,
        false,
        &Default::default(),
        "",
        &Default::default(),
        &[],
        None,
        false,
        None,
        &Default::default(),
        &crate::media_read::NoMediaRows,
        Default::default(),
    )
    .unwrap();
    let html = fs::read_to_string(output.join("blogs/news/index.html")).unwrap();
    assert!(html.contains("Authored Portal"));
    let second = fs::read_to_string(output.join("blogs/news/page/2/index.html")).unwrap();
    assert!(second.contains("/blogs/news/general/second/"));
    assert!(output.join("blogs/news/general/first/index.html").is_file());
    assert!(
        !output.join("content/news/_portal.json").exists(),
        "private authoring exports are not public assets"
    );
}
