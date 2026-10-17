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
