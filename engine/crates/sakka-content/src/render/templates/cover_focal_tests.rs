use super::*;

fn render_vanilla(template: &str, value: serde_json::Value) -> String {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let themes_dir = std::path::Path::new(manifest_dir).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"]).expect("load");
    let context = tera::Context::from_serialize(&value).expect("context");
    engine
        .render("vanilla-base", template, &context)
        .expect("render")
}

fn card_context(kind: &str, focal: &str) -> serde_json::Value {
    serde_json::json!({
        "site": { "base_url": "" },
        "card": { "style": "probe", "slots": [
            { "region": "body", "source": "visual" }
        ]},
        "sb": {
            "name": "Cover Probe", "base_path": "/b/probe", "space_type": "blog",
            "card_visual": { "kind": kind, "src": "/media/c.png" },
            "cover_focal": focal
        }
    })
}

#[test]
fn space_card_cover_sets_focal_from_remix() {
    let output = render_vanilla("partials/cards/card.html", card_context("cover", "30% 70%"));
    assert!(output.contains(r#"style="--focal:30% 70%"#), "{output}");
}

#[test]
fn space_card_cover_without_focal_has_no_style() {
    let output = render_vanilla("partials/cards/card.html", card_context("cover", ""));
    assert!(!output.contains("--focal"), "{output}");
}

#[test]
fn og_card_visual_ignores_cover_focal() {
    let output = render_vanilla("partials/cards/card.html", card_context("og", "30% 70%"));
    assert!(!output.contains("--focal"), "{output}");
}

#[test]
fn wiki_hero_sets_cover_focal() {
    let tmp = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'Site'\nbase_url = ''\n",
    )
    .expect("site config");
    let category = tmp.path().join("content/cover/pages");
    std::fs::create_dir_all(&category).expect("category");
    std::fs::write(
        tmp.path().join("content/cover/_space.toml"),
        "name = 'Cover Wiki'\nspace_type = 'wiki'\ncover = 'c.png'\ncover_focal = '30% 70%'\n",
    )
    .expect("space config");
    std::fs::write(category.join("_category.toml"), "name = 'Pages'\n").expect("category config");
    let config = crate::config::SiteConfig::load(tmp.path()).expect("load site config");
    let graph =
        crate::content::graph::ContentGraph::load(&tmp.path().join("content"), config, false, None)
            .expect("load content graph");
    let space = graph
        .spaces()
        .into_iter()
        .find(|(_, data)| data.slug == "cover")
        .map(|(id, _)| id)
        .expect("cover wiki");
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let themes_dir = std::path::Path::new(manifest_dir).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"]).expect("load themes");
    let output = crate::render::pages::render_space_index(&engine, &graph, &themes_dir, space)
        .expect("render wiki index");
    assert!(output.contains("--cover-focal: 30% 70%"), "{output}");
}
