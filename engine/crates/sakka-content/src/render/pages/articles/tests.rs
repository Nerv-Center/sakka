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
            assert!(
                list.contains(&standard),
                "{legacy} without {standard}: {list:?}"
            );
        }
    }
}

#[test]
fn blog_posting_json_ld_holds_titles_as_written() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("sakka.toml"),
        "title = \"Tom & Jerry's \\\"Site\\\" </script>\"\nbase_url = \"https://example.com\"\n",
    )
    .unwrap();
    let content = dir.path().join("content/blog/general");
    std::fs::create_dir_all(&content).unwrap();
    std::fs::write(
        content.join("hostile.typ"),
        "---\ntitle = \"A & B \\\"quoted\\\" </script><script>alert(1)</script>\"\ndate = \"2026-01-01\"\nsummary = \"Fish & \\\"chips\\\" </script>\"\n---\ntext\n",
    )
    .unwrap();
    let config = crate::config::SiteConfig::load(dir.path()).unwrap();
    let graph =
        crate::content::graph::ContentGraph::load(&dir.path().join("content"), config, false, None)
            .expect("load hostile article");
    let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes, &["vanilla-base"]).unwrap();
    let html = render_post_page(
        &engine,
        &graph,
        graph.resolve_wikilink("hostile").expect("hostile article"),
    )
    .expect("render hostile article");
    let start = html
        .find(r#"<script type="application/ld+json">"#)
        .expect("BlogPosting JSON-LD script");
    let json_start = start + r#"<script type="application/ld+json">"#.len();
    let end = html[json_start..]
        .find("</script>")
        .map(|offset| json_start + offset)
        .expect("JSON-LD script end");
    let text = &html[json_start..end];
    let value: serde_json::Value =
        serde_json::from_str(text).unwrap_or_else(|error| panic!("{error}: {text}"));
    assert_eq!(
        value["headline"],
        "A & B \"quoted\" </script><script>alert(1)</script>"
    );
    assert_eq!(
        value["publisher"]["name"],
        "Tom & Jerry's \"Site\" </script>"
    );
    assert_eq!(value["description"], "Fish & \"chips\" </script>");
    assert!(!text.contains('<'), "JSON-LD contains raw '<': {text}");
}

#[test]
fn license_footer_prints_the_part_it_is_given() {
    let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes, &["vanilla-base"]).unwrap();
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
    assert!(
        render(Some("sakka-post-license"))
            .contains(r#"<footer class="post-license sakka-post-license">"#)
    );
}
