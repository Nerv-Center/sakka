use super::*;
use crate::content::graph::build_test_graph;
use crate::page_document::{ManagedSnippet, PageDocument};
use crate::render::templates::TemplateEngine;
use serde_json::json;

fn render(document: serde_json::Value, snippets: Vec<ManagedSnippet>, scripts: bool) -> String {
    let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes, &["vanilla-base"]).unwrap();
    let document: PageDocument = serde_json::from_value(document).unwrap();
    render_section_page(
        &engine,
        &build_test_graph(),
        &themes,
        "Game release",
        "game",
        &document,
        &snippets,
        scripts,
        !scripts,
    )
    .unwrap()
}

#[test]
fn escapes_authored_text_and_sanitizes_rich_text() {
    let html = render(
        json!({"sections":[
            {"id":"hero","name":"Hero","type":"hero","title":"<script>alert(1)</script>"},
            {"id":"story","name":"Story","type":"text","body":"<p>Safe <strong>story</strong></p><script>unsafe()</script>"}
        ]}),
        vec![],
        false,
    );
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(html.contains("<strong>story</strong>"));
    assert!(!html.contains("unsafe()"));
    assert!(html.contains("data-page-section=\"story\""));
    assert!(html.contains("id=\"page-game\""));
}

#[test]
fn css_targets_are_scoped_and_disabled_css_is_omitted() {
    let html = render(
        json!({"css":"& { color: red; }", "css_enabled":true,"sections":[
            {"id":"one","name":"One","type":"text","css":"h2 { color: blue; }","css_enabled":true},
            {"id":"two","name":"Two","type":"text","css":"h2 { color: green; }","css_enabled":false}
        ]}),
        vec![],
        false,
    );
    assert!(html.contains("#page-game"));
    assert!(html.contains("#section-one"));
    assert!(!html.contains("color: green"));
}

#[test]
fn only_enabled_page_scripts_run_with_permission() {
    let snippets: Vec<ManagedSnippet> = serde_json::from_value(json!([
        {"id":"page-script","name":"Page script","type":"js","code":"root.dataset.loaded = 'page-script';","enabled":true,"sort_order":0,"placement":"pages"},
        {"id":"global-script","name":"Global","type":"js","code":"shouldNotAttachGlobally();","enabled":true,"sort_order":1},
        {"id":"off-script","name":"Off","type":"js","code":"disabledScript();","enabled":false,"sort_order":2,"placement":"pages"}
    ])).unwrap();
    let document = json!({"script":"page-script","script_enabled":true,"sections":[
        {"id":"one","name":"One","type":"text","script":"global-script","script_enabled":true},
        {"id":"two","name":"Two","type":"text","script":"off-script","script_enabled":true}
    ]});
    let preview = render(document.clone(), snippets.clone(), false);
    assert!(!preview.contains("root.dataset.loaded"));
    assert!(!preview.contains("/static/custom.js"));
    let public = render(document.clone(), snippets.clone(), true);
    assert!(!public.contains("root.dataset.loaded"));
    assert!(public.contains("/static/pages/game.js"));
    let script = section_page_scripts(
        &serde_json::from_value(document).unwrap(),
        &snippets,
        "game",
    )
    .unwrap();
    assert_eq!(script.matches("root.dataset.loaded").count(), 1);
    assert!(script.contains("getElementById(\"page-game\")"));
    assert!(!script.contains("shouldNotAttachGlobally"));
    assert!(!script.contains("disabledScript"));
}

#[test]
fn media_and_buttons_escape_attributes() {
    let html = render(
        json!({"sections":[
            {"id":"shots","name":"Screenshots","type":"gallery","images":[{"src":"screens/one.png","alt":"A \"quoted\" image","caption":"First"}]},
            {"id":"download","name":"Download","type":"buttons","items":[{"label":"Play","url":"https://example.com/game?a=1&b=2"}]}
        ]}),
        vec![],
        false,
    );
    assert!(html.contains("/media/screens/one.png"));
    assert!(html.contains("A &quot;quoted&quot; image"));
    assert!(html.contains("a=1&amp;b=2"));
}

#[test]
fn featured_posts_cannot_surface_private_or_unlisted_content() {
    let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes, &["vanilla-base"]).unwrap();
    let graph = crate::content::graph::build_visibility_test_graph();
    let document = serde_json::from_value(json!({"sections":[{"id":"news","name":"News","type":"posts","source":"featured","slugs":[
        "openblog/main/live-post", "openblog/main/secret-post", "unlisted-blog/u/u-post", "private-blog/p/p-post"
    ]}]})).unwrap();
    let html = render_section_page(
        &engine,
        &graph,
        &themes,
        "Release",
        "game",
        &document,
        &[],
        false,
        false,
    )
    .unwrap();
    assert!(html.contains("live-post"));
    for forbidden in ["secret-post", "u-post", "p-post"] {
        assert!(!html.contains(forbidden));
    }
}

#[test]
fn space_inheritance_uses_its_token_scope_and_collection_heading() {
    let html = render(
        json!({"space":"anime","sections":[{"id":"spaces","name":"Spaces","type":"spaces","title":"Our projects","count":0}]}),
        vec![],
        false,
    );
    assert!(html.contains("scope=space.anime"));
    assert!(html.contains("<h2>Our projects</h2>"));
}

#[test]
fn preview_bridge_does_not_replace_body_tag_inside_script_strings() {
    let html = "<html><body><script data-sakka-preview-script>const closing = '</body>';</script></body></html>";
    let preview = page_editor_preview(html, true);
    assert!(preview.contains("const closing = '</body>';"));
    assert_eq!(preview.matches("data-sakka-preview-script").count(), 2);
}
