use super::*;
use serde_json::json;

fn fixture() -> (tempfile::TempDir, ContentGraph) {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title='Site'\nbase_url='https://example.test'\n",
    )
    .unwrap();
    for space in ["news", "other"] {
        let dir = tmp.path().join(format!("content/{space}/general"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.parent().unwrap().join("_space.toml"),
            format!("name='{space}'\ndescription='Space description'\n"),
        )
        .unwrap();
        for i in 1..=27 {
            std::fs::write(dir.join(format!("post-{i:02}.typ")), format!("---\ntitle='{space} post {i:02}'\ndate='2026-01-{i:02}'\ntags=['release']\nbyline='Editor'\n---\nBody")).unwrap();
        }
        for (slug, metadata) in [
            ("secret", "visibility='private'"),
            ("draft", "draft=true"),
            ("unlisted", "visibility='unlisted'"),
        ] {
            std::fs::write(
                dir.join(format!("{slug}.typ")),
                format!("---\ntitle='{slug}'\ndate='2026-02-01'\n{metadata}\n---\nBody"),
            )
            .unwrap();
        }
    }
    let config = crate::config::SiteConfig::load(tmp.path()).unwrap();
    let graph = ContentGraph::load(&tmp.path().join("content"), config, false, None).unwrap();
    (tmp, graph)
}

#[test]
fn portal_preview_and_public_use_owner_paths_and_filtered_pagination() {
    let (_tmp, graph) = fixture();
    let themes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes, &["vanilla-base"]).unwrap();
    let space = graph
        .spaces()
        .into_iter()
        .find(|(_, s)| s.slug == "news")
        .unwrap()
        .0;
    let doc: PageDocument = serde_json::from_value(json!({"version":2,"css":"& {color:red}","css_enabled":true,"sections":[
        {"id":"feed","name":"News","type":"posts","count":13,"pagination":true,"category":"general","tag":"release","byline":"Editor"}
    ]})).unwrap();
    for preview in [true, false] {
        let renderer = SectionPageRenderer::for_portal(
            &engine,
            &graph,
            &themes,
            space,
            &doc,
            &[],
            false,
            preview,
        )
        .unwrap();
        assert_eq!(renderer.page_count(), 3);
        for (page, count) in [(1, 13), (2, 13), (3, 1)] {
            let html = renderer.render(page).unwrap();
            assert_eq!(
                html.matches("class=\"post-card sakka-card\"").count(),
                count
            );
            assert!(html.contains("id=\"portal-news\""));
            assert!(html.contains("scope=space.news"));
            let canonical = if page == 1 {
                "https://example.test/blogs/news/".into()
            } else {
                format!("https://example.test/blogs/news/page/{page}/")
            };
            assert!(html.contains(&format!("rel=\"canonical\" href=\"{canonical}\"")));
            for forbidden in ["other post", "secret", "draft", "unlisted"] {
                assert!(!html.contains(forbidden), "leaked {forbidden}");
            }
        }
    }
}

#[test]
fn picked_feature_consumes_only_its_selected_public_posts() {
    let (_tmp, graph) = fixture();
    let themes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes, &["vanilla-base"]).unwrap();
    let space = graph
        .spaces()
        .into_iter()
        .find(|(_, s)| s.slug == "news")
        .unwrap()
        .0;
    let doc: PageDocument = serde_json::from_value(json!({"version":2,"sections":[
        {"id":"feature","name":"Featured posts","type":"featured_posts","source":"picked","slugs":["news/general/post-03","news/general/secret"],"limit":2,"hero_style":"focus"},
        {"id":"feed","name":"Posts","type":"posts","allocation":"remaining","count":null,"presentation":{"kind":"section","style":"list"}}
    ]})).unwrap();
    let renderer =
        SectionPageRenderer::for_portal(&engine, &graph, &themes, space, &doc, &[], false, true)
            .unwrap();
    assert_eq!(
        renderer.collections["feature"]
            .iter()
            .map(|id| graph.content(*id).slug.as_str())
            .collect::<Vec<_>>(),
        ["post-03"]
    );
    assert_eq!(renderer.collections["feed"].len(), 26);
    assert!(
        !renderer.collections["feed"]
            .iter()
            .any(|id| graph.content(*id).slug == "post-03")
    );
    let html = renderer.render(1).unwrap();
    assert!(html.contains("section--list"));
    assert!(html.contains("news post 03"));
    assert!(!html.contains("secret"));
}

#[test]
fn pagination_cannot_overwrite_an_existing_article_route() {
    let (tmp, _) = fixture();
    let dir = tmp.path().join("content/news/page");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("2.typ"),
        "---\ntitle='Keep this article'\ndate='2026-01-01'\n---\nBody",
    )
    .unwrap();
    let config = crate::config::SiteConfig::load(tmp.path()).unwrap();
    let graph = ContentGraph::load(&tmp.path().join("content"), config, false, None).unwrap();
    let space = graph
        .spaces()
        .into_iter()
        .find(|(_, s)| s.slug == "news")
        .unwrap()
        .0;
    let themes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes, &["vanilla-base"]).unwrap();
    let doc: PageDocument = serde_json::from_value(json!({"version":2,"sections":[{"id":"feed","name":"Posts","type":"posts","count":13,"pagination":true}]})).unwrap();
    let error =
        SectionPageRenderer::for_portal(&engine, &graph, &themes, space, &doc, &[], false, false)
            .err()
            .expect("existing route must survive");
    assert!(error.to_string().contains("/blogs/news/page/2/"));
}

#[test]
fn independent_selected_duplicates_survive_and_cross_space_remaining_feeds_work() {
    let (_tmp, graph) = fixture();
    let themes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes, &["vanilla-base"]).unwrap();
    let space = graph
        .spaces()
        .into_iter()
        .find(|(_, s)| s.slug == "news")
        .unwrap()
        .0;
    let doc: PageDocument = serde_json::from_value(json!({"version":2,"sections":[
        {"id":"picked","name":"Picked","type":"posts","source":"featured","slugs":["news/general/post-03","news/general/post-03"],"count":6},
        {"id":"other","name":"Other","type":"posts","space":"other","allocation":"remaining","count":4},
        {"id":"own","name":"Own","type":"posts","allocation":"remaining","count":null}
    ]})).unwrap();
    let renderer =
        SectionPageRenderer::for_portal(&engine, &graph, &themes, space, &doc, &[], false, true)
            .unwrap();
    assert_eq!(renderer.collections["picked"].len(), 2);
    assert_eq!(renderer.collections["other"].len(), 4);
    assert!(
        renderer.collections["other"]
            .iter()
            .all(|id| graph.parent_space_of_content(*id).1.slug == "other")
    );
    assert_eq!(renderer.collections["own"].len(), 27);
}

#[test]
fn remaining_picks_preserve_order_and_allow_explicit_public_cross_space_posts() {
    let (_tmp, graph) = fixture();
    let space = graph
        .spaces()
        .into_iter()
        .find(|(_, s)| s.slug == "news")
        .unwrap()
        .0;
    let owner = owner::Owner::SpacePortal(space);
    let public = collections::public_posts(&graph, owner);
    for first in ["news/general/post-03", "other/general/post-03"] {
        let doc: PageDocument = serde_json::from_value(json!({"version":2,"sections":[
            {"id":"picked","name":"Picked","type":"posts","source":"featured","allocation":"remaining","slugs":[first,"news/general/secret","news/general/post-27"],"count":1},
            {"id":"again","name":"More picks","type":"posts","source":"featured","allocation":"remaining","slugs":[first,"news/general/post-27"],"count":2},
            {"id":"own","name":"Own","type":"posts","allocation":"remaining","count":null}
        ]})).unwrap();
        let (selected, _) = collections::prepare(&graph, &doc, &public, owner).unwrap();
        let paths = |section: &str| {
            selected[section]
                .iter()
                .map(|id| graph.cache_key(*id))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            paths("picked"),
            [format!("blogs/{first}")],
            "explicit picks must retain their order and public ownership"
        );
        assert_eq!(paths("again"), ["blogs/news/general/post-27"]);
        assert_eq!(
            selected["own"].len(),
            if first.starts_with("news/") { 25 } else { 26 }
        );
    }
}
