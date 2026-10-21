use super::*;
use crate::{
    content::graph::build_test_graph,
    page_document::PageDocument,
    sidebar_document::{SidebarDraft, SidebarTarget},
};

#[test]
fn sidebar_this_space_destinations_follow_the_rendered_route() {
    use crate::navigation::{
        ContentKey,
        identity::{ContentKind, OwnedSnapshots, ReferenceAddress},
    };
    let fixture = build_test_graph();
    let content = tempfile::tempdir().unwrap();
    for slug in ["first", "second"] {
        let path = content.path().join(slug);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(
            path.join("_space.toml"),
            toml::to_string(&fixture.spaces()[0].1.config).unwrap(),
        )
        .unwrap();
    }
    let mut graph =
        ContentGraph::load(content.path(), fixture.config().clone(), false, None).unwrap();
    let owners: Vec<_> = graph
        .spaces()
        .into_iter()
        .map(|(_, s)| (s.slug.clone(), s.config.space_type.clone()))
        .collect();
    assert!(owners.len() >= 2);
    graph
        .set_owned_snapshots(OwnedSnapshots {
            references: owners
                .iter()
                .map(|(slug, _)| ReferenceAddress {
                    key: ContentKey::new(),
                    kind: ContentKind::Space,
                    owner_key: None,
                    category: String::new(),
                    slug: slug.clone(),
                })
                .collect(),
            portals: vec![],
            pages: vec![],
            navigation: vec![],
        })
        .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let theme = tmp.path().join("test");
    std::fs::create_dir_all(theme.join("partials")).unwrap();
    std::fs::write(theme.join("theme.toml"), "[regions]\nsidebar=true\n").unwrap();
    std::fs::write(
        theme.join("page.html"),
        "<html><head></head><body>{{ shared_sidebar | safe }}</body></html>",
    )
    .unwrap();
    std::fs::write(theme.join("partials/page_buttons.html"), "{% for item in section.items %}<a href=\"{{ item.url }}\">{{ item.label }}</a>{% endfor %}").unwrap();
    let draft = SidebarDraft {
        title: "Shared".into(),
        document: serde_json::from_value(serde_json::json!({"version":3,"theme":"test","sections":[{"type":"buttons","id":"home","name":"Home","items":[{"id":"home","label":"Home","target":{"kind":"portal","scope":{"kind":"this_space"}}}]}]})).unwrap(),
        targets: owners.iter().map(|(slug, _)| SidebarTarget::Space { slug: slug.clone() })
            .chain([SidebarTarget::Page { slug: "release".into() }]).collect(),
    };
    let registry = std::sync::Arc::new(
        SharedSidebars::new(
            vec![SidebarSnapshot {
                slug: "shared".into(),
                draft,
            }],
            vec![],
            false,
            false,
        )
        .unwrap(),
    );
    let engine = TemplateEngine::load(tmp.path(), &["test"])
        .unwrap()
        .with_sidebars(registry)
        .unwrap();
    for (slug, kind) in owners {
        for route in [SidebarRoute::Archive(&slug), SidebarRoute::Article(&slug)] {
            let html =
                render(&engine, &graph, "test", "page.html", &Context::new(), route).unwrap();
            let prefix = crate::content::graph::type_prefix(&kind);
            assert!(
                html.contains(&format!(
                    "href=\"{}/{prefix}/{slug}/\"",
                    graph.config().base_url
                )),
                "{html}"
            );
        }
        let document = PageDocument {
            theme: Some("test".into()),
            space: Some(slug.clone()),
            ..Default::default()
        };
        let html = render_section_page(
            &engine,
            &graph,
            tmp.path(),
            "Release",
            "release",
            &document,
            &[],
            false,
            false,
        )
        .unwrap();
        let prefix = crate::content::graph::type_prefix(&kind);
        assert!(
            html.contains(&format!(
                "href=\"{}/{prefix}/{slug}/\"",
                graph.config().base_url
            )),
            "{html}"
        );
    }
}

#[test]
fn shared_sidebar_composes_routes_filters_audiences_and_keeps_recent_articles() {
    let tmp = tempfile::tempdir().unwrap();
    let theme = tmp.path().join("test");
    std::fs::create_dir_all(theme.join("partials")).unwrap();
    std::fs::write(theme.join("theme.toml"), "[regions]\nsidebar=true\n").unwrap();
    std::fs::write(
        theme.join("page.html"),
        "<html><head></head><body>{{ shared_sidebar | safe }}</body></html>",
    )
    .unwrap();
    std::fs::write(
        theme.join("partials/page_posts.html"),
        "{% for p in section.posts %}<a href=\"{{ p.url }}\">{{ p.title }}</a>{% endfor %}",
    )
    .unwrap();
    let graph = build_test_graph();
    let posts = all_public_posts(&graph);
    let (_, space) = graph.parent_space_of_content(posts[0]);
    let document:PageDocument=serde_json::from_value(serde_json::json!({"theme":"test","sections":[
        {"id":"recent","name":"Recent","type":"posts","count":10,"show_on":"articles"},
        {"id":"links","name":"Links","type":"text","body":"Shared banners","css":"& {color:red;}","css_enabled":true},
        {"id":"tabs","name":"Tabs","type":"tabs","tabs":[{"id":"one","label":"One","sections":[{"id":"group","name":"Group","type":"group","sections":[{"id":"inner","name":"Inner","type":"text","body":"Article-only nested","show_on":"articles"}]}]}]}
    ]})).unwrap();
    let draft = SidebarDraft {
        title: "News sidebar".into(),
        document,
        targets: vec![
            SidebarTarget::Space {
                slug: space.slug.clone(),
            },
            SidebarTarget::Page {
                slug: "news".into(),
            },
        ],
    };
    let registry = std::sync::Arc::new(
        SharedSidebars::new(
            vec![SidebarSnapshot {
                slug: "shared".into(),
                draft,
            }],
            vec![],
            false,
            false,
        )
        .unwrap(),
    );
    let engine = TemplateEngine::load(tmp.path(), &["test"])
        .unwrap()
        .with_sidebars(registry.clone())
        .unwrap();
    let article = render(
        &engine,
        &graph,
        "test",
        "page.html",
        &Context::new(),
        SidebarRoute::Article(&space.slug),
    )
    .unwrap();
    assert!(article.contains(&post_card(&graph, posts[0]).title));
    assert!(article.contains(&post_card(&graph, posts[1]).title));
    assert!(article.contains("Article-only nested"));
    assert!(article.contains("id=\"sidebar-shared-section-links\""));
    assert!(article.contains("#sidebar-shared-section-links"));
    assert!(article.contains("id=\"tab-sidebar-shared-section-tabs:one\""));
    for route in [
        SidebarRoute::Page {
            slug: "news",
            space: None,
        },
        SidebarRoute::Archive(&space.slug),
    ] {
        let page = render(&engine, &graph, "test", "page.html", &Context::new(), route).unwrap();
        assert!(page.contains("Shared banners"));
        assert!(!page.contains("data-page-section=\"recent\""));
        assert!(!page.contains("Article-only nested"));
    }
    assert!(registry.posts.get().is_some());
    let prepared = registry.feeds[0].get().unwrap() as *const _;
    render(
        &engine,
        &graph,
        "test",
        "page.html",
        &Context::new(),
        SidebarRoute::Article(&space.slug),
    )
    .unwrap();
    assert_eq!(
        prepared,
        registry.feeds[0].get().unwrap() as *const _,
        "article routes reuse prepared feeds"
    );
}

#[test]
fn gallery_only_sidebar_does_not_construct_a_public_post_index() {
    let tmp = tempfile::tempdir().unwrap();
    let theme = tmp.path().join("test");
    std::fs::create_dir(&theme).unwrap();
    std::fs::write(theme.join("theme.toml"), "[regions]\nsidebar=true\n").unwrap();
    std::fs::write(
        theme.join("page.html"),
        "<html><head></head><body>{{ shared_sidebar | safe }}</body></html>",
    )
    .unwrap();
    let draft = SidebarDraft { title:"Links".into(), document: serde_json::from_value(serde_json::json!({"theme":"test","sections":[{"id":"links","name":"Links","type":"gallery","images":[]}]})).unwrap(), targets:vec![SidebarTarget::Page{slug:"news".into()}] };
    let registry = std::sync::Arc::new(
        SharedSidebars::new(
            vec![SidebarSnapshot {
                slug: "links".into(),
                draft,
            }],
            vec![],
            false,
            false,
        )
        .unwrap(),
    );
    let engine = TemplateEngine::load(tmp.path(), &["test"])
        .unwrap()
        .with_sidebars(registry.clone())
        .unwrap();
    render(
        &engine,
        &build_test_graph(),
        "test",
        "page.html",
        &Context::new(),
        SidebarRoute::Page {
            slug: "news",
            space: None,
        },
    )
    .unwrap();
    assert!(registry.posts.get().is_none());
    assert!(registry.feeds[0].get().is_some());
    let unassigned = render(
        &engine,
        &build_test_graph(),
        "test",
        "page.html",
        &Context::new(),
        SidebarRoute::Page {
            slug: "unassigned",
            space: None,
        },
    )
    .unwrap();
    assert_eq!(unassigned, "<html><head></head><body></body></html>");
}

#[test]
fn duplicate_targets_are_rejected_before_rendering() {
    let draft = SidebarDraft {
        title: "Links".into(),
        document: PageDocument {
            theme: Some("test".into()),
            ..Default::default()
        },
        targets: vec![SidebarTarget::Space {
            slug: "news".into(),
        }],
    };
    assert!(
        SharedSidebars::new(
            vec![
                SidebarSnapshot {
                    slug: "one".into(),
                    draft: draft.clone()
                },
                SidebarSnapshot {
                    slug: "two".into(),
                    draft
                }
            ],
            vec![],
            false,
            false
        )
        .is_err()
    );
}

#[test]
fn shared_sidebar_supports_new_catalog_collections_and_masthead() {
    let graph = build_test_graph();
    let themes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes, &["vanilla-base"]).unwrap();
    let document: PageDocument = serde_json::from_value(
        serde_json::json!({"version":2,"theme":"vanilla-base","sections":[
            {"id":"heading","name":"Heading","type":"masthead"},
            {"id":"features","name":"Features","type":"featured_posts","source":"recent","limit":1},
            {"id":"rest","name":"Remaining","type":"posts","allocation":"remaining","count":null}
        ]}),
    )
    .unwrap();
    let snapshot = SidebarSnapshot {
        slug: "news".into(),
        draft: SidebarDraft {
            title: "News sidebar".into(),
            document,
            targets: vec![],
        },
    };
    let public = all_public_posts(&graph);
    let feeds =
        section_page::prepare_sidebar_feeds(&graph, &snapshot.draft.document, &public).unwrap();
    let (html, _, _) = section_page::sidebar_fragment(
        &engine,
        &graph,
        &snapshot,
        &[],
        &feeds,
        crate::sidebar_document::SectionAudience::Articles,
        None,
        false,
        false,
    )
    .unwrap();
    assert!(html.contains("News sidebar"));
    assert!(html.contains("sidebar-news-section-features"));
}

/// Sidebar previews of archives and articles render through this wrapper, so
/// it marks the page as an editor preview for controls such as the new-post
/// button that only work on the published site.
#[test]
fn sidebar_previews_mark_the_page_as_an_editor_preview() {
    let tmp = tempfile::tempdir().unwrap();
    let theme = tmp.path().join("test");
    std::fs::create_dir(&theme).unwrap();
    std::fs::write(theme.join("theme.toml"), "[regions]\nsidebar=true\n").unwrap();
    std::fs::write(
        theme.join("page.html"),
        "<html><head></head><body>{{ shared_sidebar | safe }}<i>{{ editor_preview | default(value=false) }}</i></body></html>",
    )
    .unwrap();
    for preview in [true, false] {
        let draft = SidebarDraft { title:"Links".into(), document: serde_json::from_value(serde_json::json!({"theme":"test","sections":[{"id":"links","name":"Links","type":"text","body":"Links"}]})).unwrap(), targets:vec![SidebarTarget::Page{slug:"news".into()}] };
        let registry = std::sync::Arc::new(
            SharedSidebars::new(
                vec![SidebarSnapshot {
                    slug: "links".into(),
                    draft,
                }],
                vec![],
                false,
                preview,
            )
            .unwrap(),
        );
        let engine = TemplateEngine::load(tmp.path(), &["test"])
            .unwrap()
            .with_sidebars(registry)
            .unwrap();
        let page = render(
            &engine,
            &build_test_graph(),
            "test",
            "page.html",
            &Context::new(),
            SidebarRoute::Page {
                slug: "news",
                space: None,
            },
        )
        .unwrap();
        assert!(page.contains(&format!("<i>{preview}</i>")), "{page}");
    }
}
