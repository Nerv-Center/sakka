//! Public article metadata and navigation boundaries.
use super::*;

const NAVIGATION_TEMPLATE: &str = concat!(
    "{{category.post_count}}|",
    "{% if prev_post %}{{prev_post.title}}{% else %}-{% endif %}|",
    "{% if next_post %}{{next_post.title}}{% else %}-{% endif %}|",
    "{% if prev_post_space %}{{prev_post_space.title}}{% else %}-{% endif %}|",
    "{% if next_post_space %}{{next_post_space.title}}{% else %}-{% endif %}|",
    "{% for item in recent_posts %}{{item.title}}{% if not loop.last %},{% endif %}{% endfor %}",
);

fn navigation_fixture() -> tempfile::TempDir {
    let site = tempfile::tempdir().unwrap();
    std::fs::write(
        site.path().join("sakka.toml"),
        "title = \"Articles\"\nbase_url = \"https://example.com\"\n",
    )
    .unwrap();
    let theme = site.path().join("vanilla-base");
    std::fs::create_dir(&theme).unwrap();
    std::fs::write(theme.join("post.html"), NAVIGATION_TEMPLATE).unwrap();
    site
}

fn write_article(site: &std::path::Path, category: &str, title: &str, date: &str, metadata: &str) {
    let directory = site.join("content").join(category);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join(format!("{}.typ", title.to_ascii_lowercase())),
        format!("---\ntitle = \"{title}\"\ndate = \"{date}\"\n{metadata}---\ntext\n"),
    )
    .unwrap();
}

fn load_article_graph(site: &std::path::Path, include_drafts: bool) -> ContentGraph {
    let config = crate::config::SiteConfig::load(site).unwrap();
    ContentGraph::load(&site.join("content"), config, include_drafts, None).unwrap()
}

fn preparations(action: impl FnOnce()) -> usize {
    let before = SPACE_NAVIGATION_PREPARATIONS.get();
    action();
    SPACE_NAVIGATION_PREPARATIONS.get() - before
}

fn write_wiki(site: &std::path::Path) {
    write_article(site, "wiki/pages", "Wiki", "2026-02-19", "");
    std::fs::write(
        site.join("content/wiki/_space.toml"),
        "name = \"Wiki\"\nspace_type = \"wiki\"\n",
    )
    .unwrap();
}

#[test]
fn article_space_prepares_once() {
    let site = direction_fixture();
    write_article(site.path(), "other/category", "Other", "2026-02-19", "");
    write_wiki(site.path());
    std::fs::write(
        site.path().join("vanilla-base/wiki_page.html"),
        "{{post.title}}",
    )
    .unwrap();
    let engine = TemplateEngine::load(site.path(), &["vanilla-base"]).unwrap();
    let graph = load_article_graph(site.path(), false);
    let b = graph.resolve_wikilink("b").unwrap();
    let e = graph.resolve_wikilink("e").unwrap();
    let foreign_content_id = graph.resolve_wikilink("other").unwrap();
    let wiki_id = graph.resolve_wikilink("wiki").unwrap();
    let (space, _) = graph.parent_space_of_content(b);
    let (wiki_space, _) = graph.parent_space_of_content(wiki_id);
    assert_eq!(
        preparations(|| {
            let _render = engine.articles_for_space(&graph, space);
        }),
        0
    );
    let render = engine.articles_for_space(&graph, space);
    assert_eq!(
        preparations(|| {
            assert!(render(foreign_content_id).is_err());
        }),
        0
    );
    let render_wiki = engine.articles_for_space(&graph, wiki_space);
    assert_eq!(
        preparations(|| {
            render_wiki(wiki_id).unwrap();
        }),
        0
    );
    assert_eq!(
        preparations(|| {
            render(b).unwrap();
            render(e).unwrap();
        }),
        1
    );
}

fn direction_fixture() -> tempfile::TempDir {
    let site = navigation_fixture();
    std::fs::create_dir_all(site.path().join("content/blog/empty")).unwrap();
    for (index, title) in ["A", "B", "C", "D", "E", "F", "G", "H", "I"]
        .into_iter()
        .enumerate()
    {
        let (category, metadata) = match title {
            "B" | "E" => ("blog/alpha", ""),
            "D" => ("blog/singleton", "type = \"note\"\n"),
            _ => ("blog/beta", ""),
        };
        let date = format!("2026-02-{:02}", 19 - index);
        write_article(site.path(), category, title, &date, metadata);
    }
    site
}

#[test]
fn article_directions_and_recents() {
    let site = direction_fixture();
    let engine = TemplateEngine::load(site.path(), &["vanilla-base"]).unwrap();
    let graph = load_article_graph(site.path(), false);
    let html = |title: &str| {
        let id = graph.resolve_wikilink(&title.to_ascii_lowercase()).unwrap();
        render_post_page(&engine, &graph, id).unwrap()
    };

    assert_eq!(html("B"), "2|E|-|-|A|A,C,E,F,G");
    assert_eq!(html("E"), "2|-|B|F|-|A,B,C,F,G");
    assert_eq!(html("D"), "1|-|-|E|C|A,B,C,E,F");
}

#[test]
fn article_batch_matches_single() {
    let site = direction_fixture();
    write_wiki(site.path());
    write_article(
        site.path(),
        "blog/alpha",
        "Unlisted",
        "2026-02-20",
        "visibility = \"unlisted\"\n",
    );
    let graph = load_article_graph(site.path(), false);
    let scaffold = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    let articles = graph.all_content();
    assert_eq!(articles.len(), 11);
    for theme in [site.path(), scaffold.as_path()] {
        let engine = TemplateEngine::load(theme, &["vanilla-base"]).unwrap();
        for (space, _) in graph.spaces() {
            let render = engine.articles_for_space(&graph, space);
            for &(id, _, _) in articles.iter().filter(|(_, parent, _)| *parent == space) {
                assert_eq!(
                    render(id).unwrap(),
                    render_post_page(&engine, &graph, id).unwrap()
                );
            }
        }
    }
}

#[test]
fn article_ties_keep_graph_order() {
    let site = navigation_fixture();
    for (category, title, date) in [
        ("blog/alpha", "Zulu", "2026-02-19T00:00:00Z"),
        ("blog/beta", "Alpha", "2026-02-19T01:00:00+01:00"),
        ("blog/current", "Middle", "2026-02-19T00:00:00Z"),
    ] {
        write_article(site.path(), category, title, date, "");
    }
    let engine = TemplateEngine::load(site.path(), &["vanilla-base"]).unwrap();
    let graph = load_article_graph(site.path(), false);
    let current = graph.resolve_wikilink("middle").unwrap();
    let (space, _) = graph.parent_space_of_content(current);
    let traversal_titles_without_current: Vec<_> = graph
        .categories_of(space)
        .into_iter()
        .flat_map(|(category, _)| graph.contents_of(category))
        .filter(|(id, _)| *id != current)
        .map(|(_, data)| data.frontmatter.title.as_str())
        .collect();
    let render = engine.articles_for_space(&graph, space);
    let html = render(current).unwrap();
    let tied_recent_titles: Vec<_> = html.rsplit_once('|').unwrap().1.split(',').collect();
    assert_eq!(tied_recent_titles, traversal_titles_without_current);
}

#[test]
fn article_visibility_and_scope() {
    let site = direction_fixture();
    write_article(site.path(), "small/listed", "Only", "2026-02-19", "");
    write_article(
        site.path(),
        "small/unlisted",
        "Unlisted",
        "2026-02-18",
        "visibility = \"unlisted\"\n",
    );
    write_article(
        site.path(),
        "other/category",
        "OtherSpace",
        "2026-02-20",
        "",
    );
    write_article(
        site.path(),
        "blog/beta",
        "Note",
        "2026-02-13T12:00:00Z",
        "type = \"note\"\n",
    );
    for (title, metadata) in [
        ("Draft", "draft = true\n"),
        ("Deleted", "deleted_at = \"2026-02-19T00:00:00Z\"\n"),
        ("Private", "visibility = \"private\"\n"),
        ("Future", "publish_at = \"2099-12-31T23:59:59Z\"\n"),
        ("Invalid", "publish_at = \"2026-02-19\"\n"),
    ] {
        write_article(site.path(), "small/listed", title, "2026-02-20", metadata);
    }
    write_wiki(site.path());

    let engine = TemplateEngine::load(site.path(), &["vanilla-base"]).unwrap();
    let graph = load_article_graph(site.path(), false);
    let unlisted = graph.resolve_wikilink("unlisted").unwrap();
    let only = graph.resolve_wikilink("only").unwrap();
    let (space, _) = graph.parent_space_of_content(unlisted);
    let render = engine.articles_for_space(&graph, space);
    let unlisted_html = render(unlisted).unwrap();
    assert_eq!(unlisted_html, "0|-|-|-|-|Only");
    let public_html = render(only).unwrap();
    assert_eq!(public_html, "2|-|-|-|-|");
    assert!(
        ![
            "Draft",
            "Deleted",
            "Private",
            "Future",
            "Invalid",
            "OtherSpace"
        ]
        .iter()
        .any(|title| public_html.contains(title))
    );

    let preview = load_article_graph(site.path(), true);
    let only = preview.resolve_wikilink("only").unwrap();
    let (space, _) = preview.parent_space_of_content(only);
    let render_preview = engine.articles_for_space(&preview, space);
    assert_eq!(render_preview(only).unwrap(), "5|-|-|-|-|");
    for slug in ["draft", "deleted", "private", "future", "invalid"] {
        let id = preview.resolve_wikilink(slug).unwrap();
        assert_eq!(render_preview(id).unwrap(), "5|-|-|-|-|Only");
    }

    let b = graph.resolve_wikilink("b").unwrap();
    let (space, _) = graph.parent_space_of_content(b);
    let render_blog = engine.articles_for_space(&graph, space);
    let html = render_blog(b).unwrap();
    let interleaved_recent_titles: Vec<_> = html.rsplit_once('|').unwrap().1.split(',').collect();
    assert_eq!(interleaved_recent_titles, ["A", "C", "E", "F", "G"]);

    let wiki = graph.resolve_wikilink("wiki").unwrap();
    let (space, _) = graph.parent_space_of_content(wiki);
    let render_fallback = engine.articles_for_space(&graph, space);
    assert_eq!(render_fallback(wiki).unwrap(), "1|-|-|-|-|");
    std::fs::write(
        site.path().join("vanilla-base/wiki_page.html"),
        "<h1>{{post.title}}</h1>",
    )
    .unwrap();
    let native_engine = TemplateEngine::load(site.path(), &["vanilla-base"]).unwrap();
    let render_native = native_engine.articles_for_space(&graph, space);
    assert_eq!(render_native(wiki).unwrap(), "<h1>Wiki</h1>");
}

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
