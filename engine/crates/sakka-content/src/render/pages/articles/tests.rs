//! Public article metadata and navigation boundaries.
use super::*;

#[test]
fn article_recent_posts_use_public_metadata_and_exclude_the_current_post() {
    let tmp = tempfile::tempdir().unwrap();
    let theme = tmp.path().join("vanilla-base");
    std::fs::create_dir(&theme).unwrap();
    std::fs::write(
        theme.join("post.html"),
        "{% for item in recent_posts %}{{item.title}} {{item.url}} {{item.byline}};{% endfor %}",
    )
    .unwrap();
    let engine = TemplateEngine::load(tmp.path(), &["vanilla-base"]).unwrap();
    let graph = crate::content::graph::build_test_graph();
    let html =
        render_post_page(&engine, &graph, graph.resolve_wikilink("ep-001").unwrap()).unwrap();
    assert!(html.contains("Episode 2"));
    assert!(!html.contains("Episode 1"));
    let graph = crate::content::graph::build_visibility_test_graph();
    let html = render_post_page(
        &engine,
        &graph,
        graph.resolve_wikilink("live-post").unwrap(),
    )
    .unwrap();
    assert!(html.is_empty(), "private or current posts leaked: {html}");
}

#[test]
fn public_article_navigation_never_discloses_private_posts() {
    let graph = crate::content::graph::build_visibility_test_graph();
    let tmp = tempfile::tempdir().unwrap();
    let theme = tmp.path().join("vanilla-base");
    std::fs::create_dir(&theme).unwrap();
    std::fs::write(theme.join("post.html"), "{{post.title}} {% if prev_post %}{{prev_post.title}} {{prev_post.url}}{% endif %} {% if next_post %}{{next_post.title}} {{next_post.url}}{% endif %} {% if prev_post_space %}{{prev_post_space.title}}{% endif %} {% if next_post_space %}{{next_post_space.title}}{% endif %}").unwrap();
    let engine = TemplateEngine::load(tmp.path(), &["vanilla-base"]).unwrap();
    let id = graph.resolve_wikilink("live-post").unwrap();
    let html = render_post_page(&engine, &graph, id).unwrap();
    assert!(html.contains("live-post"));
    assert!(!html.contains("secret-post"));
}

/// The class lists of the elements that carry `legacy`.
fn class_lists<'a>(html: &'a str, legacy: &str) -> Vec<Vec<&'a str>> {
    html.split("class=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .map(|list| list.split_whitespace().collect::<Vec<_>>())
        .filter(|list| list.contains(&legacy))
        .collect()
}

#[test]
fn post_keeps_its_legacy_classes_beside_the_standard_ones() {
    let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes, &["vanilla-base"]).unwrap();
    let graph = crate::content::graph::build_test_graph();
    let html =
        render_post_page(&engine, &graph, graph.resolve_wikilink("ep-001").unwrap()).unwrap();
    for (legacy, standard) in [
        ("post", "sakka-post"),
        ("post-header", "sakka-post-header"),
        ("breadcrumb", "sakka-post-breadcrumb"),
        ("post-meta", "sakka-post-meta"),
        ("post-body", "sakka-prose"),
        ("post-nav", "sakka-post-nav"),
        ("post-nav-next", "sakka-post-nav-next"),
    ] {
        let lists = class_lists(&html, legacy);
        assert!(!lists.is_empty(), "no {legacy}: {html}");
        for list in lists {
            assert!(list.contains(&standard), "{legacy} without {standard}: {list:?}");
        }
    }
}

#[test]
fn only_a_post_gives_the_license_footer_the_post_part() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scaffold/themes/vanilla-base");
    let source = |file: &str| std::fs::read_to_string(dir.join(file)).unwrap();
    assert!(source("post.html").contains("post_license_part"));
    assert!(!source("wiki_page.html").contains("post_license_part"));

    let engine = TemplateEngine::load(dir.parent().unwrap(), &["vanilla-base"]).unwrap();
    let render = |part: Option<&str>| {
        let mut ctx = tera::Context::from_serialize(&serde_json::json!({
            "site": { "show_license_footer": true },
            "post": { "license": "All rights reserved" },
        }))
        .unwrap();
        if let Some(part) = part {
            ctx.insert("post_license_part", part);
        }
        engine
            .render("vanilla-base", "partials/post_license.html", &ctx)
            .unwrap()
    };
    assert!(render(None).contains(r#"<footer class="post-license">"#));
    assert!(render(Some("sakka-post-license"))
        .contains(r#"<footer class="post-license sakka-post-license">"#));
}
