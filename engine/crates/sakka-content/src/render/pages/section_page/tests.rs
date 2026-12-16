use super::*;
use crate::content::graph::{build_test_graph, build_test_graph_with_spaces};
use crate::page_document::{ManagedSnippet, PageDocument};
use crate::render::templates::TemplateEngine;
use serde_json::json;

#[test]
fn leading_hero_keeps_its_heading_inside_groups() {
    let hero = json!({"id":"hero","name":"Hero","type":"hero","title":"Hero title"});
    for leading in [
        hero.clone(),
        json!({"id":"outer","name":"Outer","type":"group","sections":[{"id":"inner","name":"Inner","type":"group","sections":[hero]}]}),
    ] {
        let html = render(json!({"sections":[leading]}), vec![], false);
        assert!(html.contains("<h1>Hero title</h1>"));
        assert_eq!(html.matches("<h1").count(), 1);
        assert!(!html.contains("<h1>Game release</h1>"));
    }
    let html = render(
        json!({"sections":[
            {"id":"intro","name":"Intro","type":"text","body":"Introduction"},
            {"id":"group","name":"Group","type":"group","sections":[hero]}
        ]}),
        vec![],
        false,
    );
    assert!(html.contains("<h2>Hero title</h2>"));
}

#[test]
fn groups_render_authored_children_once_with_normal_sanitation() {
    let html = render(
        json!({"sections":[{"id":"frame","name":"Frame","type":"group","sections":[
            {"id":"copy","name":"Copy","type":"text","body":"<p>Editable group copy</p><script>unsafe()</script>"},
            {"id":"photo","name":"Photo","type":"gallery","images":[{"src":"photo.webp"}]}
        ]}]}),
        vec![],
        false,
    );
    assert_eq!(html.matches("Editable group copy").count(), 1);
    assert!(html.contains("src=\"/media/photo.webp\""));
    assert!(html.contains("data-page-section=\"frame\""));
    assert!(!html.contains("unsafe()"));
    let empty = render(
        json!({"sections":[{"id":"frame","name":"Hidden copy","type":"group","sections":[]}]}),
        vec![],
        false,
    );
    assert!(!empty.contains("Hidden copy"));
}

#[test]
fn hero_video_is_local_muted_and_preview_does_not_autoplay() {
    let doc = json!({"sections":[{"id":"hero","name":"Hero","type":"hero","background_video":"clips/hero.webm","video_poster":"poster.webp","video_autoplay":true,"video_loop":true}]});
    let preview = render(doc.clone(), vec![], false);
    assert!(preview.contains("src=\"/media/clips/hero.webm\""));
    assert!(preview.contains("poster=\"/media/poster.webp\""));
    assert!(preview.contains("muted playsinline"));
    assert!(preview.contains("data-hero-autoplay=\"false\""));
    let public = render(doc, vec![], true);
    assert!(public.contains("data-hero-autoplay=\"true\""));
    assert!(!public.contains(" autoplay"));
}

#[test]
fn slide_profile_is_authored_data_and_escapes_detail_text() {
    let html = render(
        json!({"sections":[{"id":"cast","name":"Cast","type":"carousel","slides":[{
            "id":"reimu","title":"Reimu","heading_image":"name.png","details":[{"label":"Ability","value":"<img src=x onerror=bad()>"}]
        }]}]}),
        vec![],
        false,
    );
    assert!(html.contains("/media/name.png"));
    assert!(html.contains("<dt>Ability</dt>"));
    assert!(html.contains("&lt;img src=x onerror=bad()&gt;"));
}

#[test]
fn only_prose_sections_are_marked_as_prose() {
    let html = render(
        json!({"sections":[
            {"id":"hero","name":"Hero","type":"hero","title":"Hero title","subtitle":"Tagline"},
            {"id":"intro","name":"Intro","type":"text","body":"Introduction"},
            {"id":"tabs","name":"Tabs","type":"tabs","tabs":[{"id":"one","label":"One","sections":[
                {"id":"nested","name":"Nested","type":"text","body":"Nested text"}
            ]}]},
        ]}),
        vec![],
        false,
    );
    assert_eq!(html.matches("sakka-prose").count(), 2, "{html}");
    assert_eq!(
        html.matches(r#"class="page-prose sakka-prose""#).count(),
        2,
        "{html}"
    );
}

#[test]
fn content_components_keep_legacy_classes_beside_standard_ones() {
    let html = render(
        json!({"sections":[
            {"id":"images","name":"Images","type":"gallery","images":[{"src":"a.webp","alt":"A"}]},
            {"id":"trailer","name":"Trailer","type":"video","url":"https://youtu.be/abcdefghijk"},
            {"id":"extra","name":"Extra","type":"tabs","tabs":[{"id":"one","label":"One","sections":[
                {"id":"text","name":"Text","type":"text","body":"Text"}
            ]}]},
            {"id":"go","name":"Go","type":"buttons","body":"Go","items":[{"label":"Play","url":"https://example.com/"}]},
            {"id":"hero","name":"Hero","type":"hero","title":"Hero","buttons":[{"label":"Join","url":"https://example.com/"}]},
        ]}),
        vec![],
        false,
    );
    for class in [
        r#"class="page-gallery sakka-gallery""#,
        r#"class="sakka-gallery-item""#,
        r#"class="page-video sakka-video""#,
        r#"class="page-video-open sakka-video-open""#,
        r#"class="page-video-link sakka-video-link""#,
        r#"class="page-tabs sakka-tabs" data-page-tabs"#,
        r#"class="sakka-tabs-list" role="tablist""#,
        r#"class="sakka-tabs-tab""#,
        r#"class="sakka-tabs-panel""#,
        r#"class="page-button sakka-button-row-button""#,
    ] {
        assert!(html.contains(class), "{class} missing: {html}");
    }
    assert_eq!(html.matches(r#"class="page-buttons""#).count(), 0, "{html}");
    assert_eq!(
        html.matches(r#"class="page-buttons sakka-button-row""#)
            .count(),
        2,
        "{html}"
    );
}

fn render(document: serde_json::Value, snippets: Vec<ManagedSnippet>, scripts: bool) -> String {
    render_with(&build_test_graph(), document, snippets, scripts)
}

fn render_with(
    graph: &crate::content::graph::ContentGraph,
    document: serde_json::Value,
    snippets: Vec<ManagedSnippet>,
    scripts: bool,
) -> String {
    let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes, &["vanilla-base"]).unwrap();
    let document: PageDocument = serde_json::from_value(document).unwrap();
    render_section_page(
        &engine,
        graph,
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
fn an_unbounded_spaces_section_lists_every_public_space() {
    let html = render_with(
        &build_test_graph_with_spaces(65),
        json!({
            "sections": [{"id": "spaces", "name": "Spaces", "type": "spaces", "count": null}]
        }),
        vec![],
        false,
    );
    assert_eq!(html.matches(r#"class="space-card sakka-card"#).count(), 66);
    assert!(html.contains("/space-65/"));

    let html = render_with(
        &build_test_graph_with_spaces(65),
        json!({
            "sections": [{"id": "spaces", "name": "Spaces", "type": "spaces", "count": 3}]
        }),
        vec![],
        false,
    );
    assert_eq!(html.matches(r#"class="space-card sakka-card"#).count(), 3);
}

#[test]
fn owned_page_inherits_space_and_resolves_all_authored_link_fields() {
    use crate::{
        navigation::{
            ContentKey,
            identity::{ContentKind, OwnedSnapshots, ReferenceAddress},
        },
        space_page::{SpacePageDraft, SpacePageSnapshot},
    };
    let mut graph = build_test_graph();
    let space = graph
        .spaces()
        .into_iter()
        .find(|(_, s)| s.config.space_type == "blog")
        .unwrap()
        .0;
    let slug = graph.space(space).slug.clone();
    let owner = ContentKey::new();
    let key = ContentKey::new();
    let target = json!({"kind":"portal","scope":{"kind":"this_space"}});
    let doc:PageDocument=serde_json::from_value(json!({"version":3,"sections":[
        {"id":"hero","name":"Hero","type":"hero","title":"Owned title","cta_label":"Home","cta_target":target,"buttons":[{"id":"hero-link","label":"Home 2","target":target}]},
        {"id":"copy","name":"Copy","type":"buttons","body":"<a href='#sakka-link-home'>Rich home</a>","links":{"home":{"target":target}},"items":[{"id":"button","label":"Button home","target":target}]},
        {"id":"images","name":"Images","type":"gallery","images":[{"src":"image.webp","alt":"Image","target":target}]},
        {"id":"slides","name":"Slides","type":"carousel","slides":[{"id":"slide","title":"Slide","image":"image.webp","target":target}]}
    ]})).unwrap();
    let page = SpacePageSnapshot {
        key: key.clone(),
        space: slug.clone(),
        draft: SpacePageDraft {
            document: doc,
            ..SpacePageDraft::blank("Owned title", "characters")
        },
        revision: 1,
    };
    graph
        .set_owned_snapshots(OwnedSnapshots {
            portals: vec![],
            pages: vec![page.clone()],
            navigation: vec![],
            references: vec![
                ReferenceAddress {
                    key: owner.clone(),
                    kind: ContentKind::Space,
                    owner_key: None,
                    category: "".into(),
                    slug: slug.clone(),
                },
                ReferenceAddress {
                    key: key.clone(),
                    kind: ContentKind::Page,
                    owner_key: Some(owner),
                    category: "".into(),
                    slug: "characters".into(),
                },
            ],
        })
        .unwrap();
    let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes, &["vanilla-base"]).unwrap();
    let html = SectionPageRenderer::for_space_page(
        &engine,
        &graph,
        &themes,
        space,
        &page,
        &[],
        false,
        false,
    )
    .unwrap()
    .render(1)
    .unwrap();
    assert!(html.contains(&format!("id=\"owned-{}\"", key.as_str())));
    assert!(
        html.matches(&format!(
            "href=\"{}/blogs/{slug}/\"",
            graph.config().base_url
        ))
        .count()
            >= 5
    );
    assert!(!html.contains("#sakka-link-home"));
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
fn empty_gallery_alt_renders_placeholder() {
    let html = render(
        json!({
            "sections": [{
                "id": "shots",
                "name": "Screenshots",
                "type": "gallery",
                "images": [{"src": "one.png"}]
            }]
        }),
        vec![],
        false,
    );
    assert!(
        html.contains(&format!(
            "alt=\"{}\"",
            crate::render::library_media::LIBRARY_ALT
        )) || html.contains("alt=\"&#xE000;library-alt&#xE000;\""),
        "library alt placeholder missing: {html}"
    );
}

#[test]
fn decorative_slide_renders_empty_alt() {
    let html = render(
        json!({
            "sections": [{
                "id": "slides",
                "name": "Slides",
                "type": "carousel",
                "slides": [{
                    "id": "one",
                    "image": "one.png",
                    "alt": "x",
                    "alt_decorative": true
                }]
            }]
        }),
        vec![],
        false,
    );
    assert!(
        html.contains(r#"<img src="/media/one.png" alt="" loading="lazy">"#),
        "{html}"
    );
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

#[test]
fn authored_media_and_tabs_render_once_and_sanitize_slide_body() {
    let html = render(
        json!({"sections":[
            {"id":"hero","name":"Hero","type":"hero","title":"Game","layers":[{"id":"logo","src":"logo.png","mobile_src":"logo-mobile.png","alt":"Game logo","placement":"logo"}],"buttons":[{"label":"Download","url":"/download/","image":"badge.png"}]},
            {"id":"slides","name":"Characters","type":"carousel","slides":[{"id":"reimu","title":"Reimu","image":"reimu.png","mobile_image":"reimu-mobile.png","body":"<strong class=\"character-title\" onclick=\"bad()\">Shrine maiden</strong><script>badSlide()</script>"},{"id":"marisa","title":"Marisa","image":"marisa.png"}]},
            {"id":"trailer","name":"Trailer","type":"video","title":"Game trailer","url":"https://youtu.be/abcdefghijk","poster":"poster.png","presentation":"overlay"},
            {"id":"extra","name":"Extra","type":"tabs","tabs":[{"id":"story","label":"Story","sections":[{"id":"story-text","name":"Story text","type":"text","body":"Once upon a time"}]}]}
        ]}),
        vec![],
        false,
    );
    assert!(html.contains("src=\"/media/logo.png\""));
    assert!(html.contains("srcset=\"/media/logo-mobile.png\""));
    assert!(html.contains("srcset=\"/media/reimu-mobile.png\""));
    assert!(html.contains("src=\"/media/badge.png\""));
    assert!(html.contains("class=\"sakka-carousel"));
    for part in ["track", "slide", "prev", "next", "dots"] {
        assert!(
            html.contains(&format!("carousel-{part} sakka-carousel-{part}")),
            "carousel {part}: {html}"
        );
    }
    assert!(html.contains("<strong class=\"character-title\">Shrine maiden</strong>"));
    assert!(!html.contains("onclick="));
    assert!(!html.contains("badSlide()"));
    assert!(
        !html.contains("<iframe"),
        "players load only after activation"
    );
    assert!(html.contains("data-video-url=\"https://www.youtube-nocookie.com/embed/abcdefghijk\""));
    assert!(html.contains("role=\"tab\""));
    assert!(html.contains("id=\"tab-extra:story\""));
    assert_eq!(html.matches("data-page-section=\"story-text\"").count(), 1);
    assert_eq!(html.matches("Once upon a time").count(), 1);
}

#[test]
fn scripts_include_nested_sections_only_with_permission() {
    let doc: PageDocument = serde_json::from_value(json!({"sections":[{"id":"tabs","name":"Tabs","type":"tabs","tabs":[{"id":"one","label":"One","sections":[{"id":"child","name":"Child","type":"text","script":"nested","script_enabled":true}]}]}]})).unwrap();
    let snippets: Vec<ManagedSnippet> = serde_json::from_value(json!([{"id":"nested","name":"Nested","type":"js","code":"root.dataset.test='nested';","enabled":true,"sort_order":0,"placement":"pages"}])).unwrap();
    let script = section_page_scripts(&doc, &snippets, "game").unwrap();
    assert!(script.contains("getElementById(\"section-child\")"));
    assert_eq!(script.matches("root.dataset.test").count(), 1);
    let preview = render(serde_json::to_value(doc).unwrap(), snippets, false);
    assert!(!preview.contains("root.dataset.test"));
}

#[test]
fn local_video_fallback_uses_the_same_media_url_as_the_player() {
    let html = render(
        json!({"sections":[{"id":"video","name":"Video","type":"video","url":"trailer.mp4"}]}),
        vec![],
        false,
    );
    assert!(html.contains("href=\"/media/trailer.mp4\""));
}

#[test]
fn paginated_collection_links_to_its_own_archive() {
    let html = render(
        json!({"sections":[{"id":"feed","name":"Posts","type":"posts","count":1,"pagination":true}]}),
        vec![],
        false,
    );
    assert!(
        html.contains("/game/page/2/"),
        "the next page must be reachable"
    );
}

#[test]
fn archive_pages_slice_posts_and_keep_non_paginated_sections() {
    let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes, &["vanilla-base"]).unwrap();
    let graph = build_test_graph();
    let document: PageDocument = serde_json::from_value(json!({"sections":[
        {"id":"intro","name":"Text","type":"text","body":"Always here"},
        {"id":"feed","name":"Posts","type":"posts","count":1,"pagination":true}
    ]}))
    .unwrap();
    let posts = all_public_posts(&graph);
    assert!(posts.len() >= 2);
    let second = render_section_page_number(
        &engine,
        &graph,
        &themes,
        "News",
        "news",
        &document,
        &[],
        false,
        false,
        2,
    )
    .unwrap();
    assert!(second.contains("Always here"));
    assert!(second.contains(&post_card(&graph, posts[1]).title));
    assert!(!second.contains(&post_card(&graph, posts[0]).title));
    assert!(
        second.contains("href=\"https://example.com/news/\"") || second.contains("href=\"/news/\"")
    );
    for invalid in [0, posts.len() + 1] {
        assert!(
            render_section_page_number(
                &engine,
                &graph,
                &themes,
                "News",
                "news",
                &document,
                &[],
                false,
                false,
                invalid
            )
            .is_err()
        );
    }
}

/// The new-post button only works on the published site. In a preview it
/// broke the restricted script policy and called the API from the sandbox.
#[test]
fn new_post_button_is_left_out_of_editor_previews() {
    let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes, &["vanilla-base"]).unwrap();
    let graph = build_test_graph();
    let document: PageDocument = serde_json::from_value(json!({"sections":[]})).unwrap();
    let page = |preview| {
        render_section_page(
            &engine,
            &graph,
            &themes,
            "About",
            "about",
            &document,
            &[],
            false,
            preview,
        )
        .unwrap()
    };
    assert!(!page(true).contains("sakka-fab.js"), "editor preview");
    assert!(page(false).contains("sakka-fab.js"), "published page");
}
