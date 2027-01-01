use super::*;
use crate::content::post_visibility::PostVisibility;
use crate::content::space_visibility::SpaceVisibility;

fn write_visibility_site(project: &Path) -> (SiteConfig, PreloadedConfig) {
    std::fs::write(
        project.join("sakka.toml"),
        "title = \"Visibility\"\nbase_url = \"\"\n",
    )
    .unwrap();
    let mut spaces = HashMap::new();
    for (slug, visibility) in [
        ("visible", "public"),
        ("hidden", "unlisted"),
        ("secret", "private"),
    ] {
        let directory = project.join("content").join(slug);
        std::fs::create_dir_all(directory.join("category")).unwrap();
        let metadata = format!("name = \"{slug}\"\nvisibility = \"{visibility}\"\n");
        std::fs::write(directory.join("_space.toml"), &metadata).unwrap();
        spaces.insert(slug.to_string(), toml::from_str(&metadata).unwrap());
    }
    for (space, slug, extra) in [
        ("visible", "published", ""),
        ("visible", "unlisted", "visibility = \"unlisted\"\n"),
        ("visible", "private", "visibility = \"private\"\n"),
        ("visible", "draft", "draft = true\n"),
        (
            "visible",
            "future",
            "publish_at = \"2099-12-31T23:59:59Z\"\n",
        ),
        ("visible", "unreadable", "publish_at = \"2000-01-01\"\n"),
        ("hidden", "hidden-post", ""),
        ("secret", "secret-post", ""),
    ] {
        std::fs::write(
            project
                .join("content")
                .join(space)
                .join("category")
                .join(format!("{slug}.typ")),
            format!("---\ntitle = \"{slug}\"\ndate = \"2026-01-01\"\n{extra}---\nBody of {slug}"),
        )
        .unwrap();
    }
    (
        SiteConfig::load(project).unwrap(),
        PreloadedConfig {
            spaces,
            categories: HashMap::new(),
            structure_by_theme: HashMap::new(),
            refused_schedules: Default::default(),
            post_inputs: None,
        },
    )
}

fn loaded_urls(graph: &ContentGraph) -> Vec<String> {
    let mut urls: Vec<_> = graph
        .all_content()
        .into_iter()
        .map(|(id, _, _)| graph.url_path(id, ""))
        .collect();
    urls.sort();
    urls
}

#[test]
fn public_load_excludes_restricted_content_and_keeps_unlisted_urls() {
    let tmp = tempfile::tempdir().unwrap();
    let (config, preloaded) = write_visibility_site(tmp.path());
    for metadata in [None, Some(&preloaded)] {
        let graph =
            ContentGraph::load(&tmp.path().join("content"), config.clone(), false, metadata)
                .unwrap();
        assert_eq!(
            loaded_urls(&graph),
            [
                "/blogs/hidden/category/hidden-post/",
                "/blogs/visible/category/published/",
                "/blogs/visible/category/unlisted/",
            ]
        );
        for slug in ["private", "draft", "future", "unreadable", "secret-post"] {
            assert!(
                graph.resolve_wikilink(slug).is_none(),
                "restricted content resolves: {slug}"
            );
        }
    }
}

#[test]
fn explicit_preview_load_retains_restricted_content() {
    let tmp = tempfile::tempdir().unwrap();
    let (config, preloaded) = write_visibility_site(tmp.path());
    for metadata in [None, Some(&preloaded)] {
        let graph = ContentGraph::load(&tmp.path().join("content"), config.clone(), true, metadata)
            .unwrap();
        assert_eq!(
            loaded_urls(&graph),
            [
                "/blogs/hidden/category/hidden-post/",
                "/blogs/secret/category/secret-post/",
                "/blogs/visible/category/draft/",
                "/blogs/visible/category/future/",
                "/blogs/visible/category/private/",
                "/blogs/visible/category/published/",
                "/blogs/visible/category/unlisted/",
                "/blogs/visible/category/unreadable/",
            ]
        );
    }
}

/// A visibility that is empty or not public, unlisted or private reads as
/// private: a public build gives the post no page, and only the public post
/// reaches the tag index and the category's post count.
#[test]
fn public_load_treats_unrecognized_visibility_as_private() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Visibility\"\nbase_url = \"\"\n",
    )
    .unwrap();
    let category = tmp.path().join("content/blog/category");
    std::fs::create_dir_all(&category).unwrap();
    for (slug, visibility) in [
        ("published", "public"),
        ("unlisted", "unlisted"),
        ("private", "private"),
        ("empty", ""),
        ("capitalised", "Private"),
        ("members", "members"),
    ] {
        std::fs::write(
            category.join(format!("{slug}.typ")),
            format!(
                "---\ntitle = \"{slug}\"\ndate = \"2026-01-01\"\ntags = [\"{slug}\"]\nvisibility = \"{visibility}\"\n---\nBody"
            ),
        )
        .unwrap();
    }
    let config = SiteConfig::load(tmp.path()).unwrap();
    let graph = ContentGraph::load(&tmp.path().join("content"), config, false, None).unwrap();

    assert_eq!(
        loaded_urls(&graph),
        [
            "/blogs/blog/category/published/",
            "/blogs/blog/category/unlisted/",
        ]
    );
    let (space, _) = graph.spaces().into_iter().next().unwrap();
    let tags: Vec<_> = graph.tags_for_space(space).into_keys().collect();
    assert_eq!(tags, ["published"]);
    let (category, _) = graph.categories_of(space).into_iter().next().unwrap();
    assert_eq!(graph.post_count_for_category(category), 1);
}

/// A space whose `_space.toml` visibility is empty or not public, unlisted or
/// private reads as private, so a public build leaves its posts out. Case
/// does not matter, and only public spaces are listed.
#[test]
fn public_load_treats_unrecognized_space_visibility_as_private() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Visibility\"\nbase_url = \"\"\n",
    )
    .unwrap();
    for (slug, visibility) in [
        ("open", "public"),
        ("hidden", "unlisted"),
        ("closed", "private"),
        ("empty", ""),
        ("capitalised", "Private"),
        ("members", "members"),
        ("titled", "Public"),
    ] {
        let space = tmp.path().join("content").join(slug);
        std::fs::create_dir_all(space.join("category")).unwrap();
        std::fs::write(
            space.join("_space.toml"),
            format!("name = \"{slug}\"\nvisibility = \"{visibility}\"\n"),
        )
        .unwrap();
        std::fs::write(
            space.join("category/post.typ"),
            "---\ntitle = \"Post\"\ndate = \"2026-01-01\"\n---\nBody",
        )
        .unwrap();
    }
    let config = SiteConfig::load(tmp.path()).unwrap();
    let graph = ContentGraph::load(&tmp.path().join("content"), config, false, None).unwrap();

    assert_eq!(
        loaded_urls(&graph),
        [
            "/blogs/hidden/category/post/",
            "/blogs/open/category/post/",
            "/blogs/titled/category/post/",
        ]
    );
    let mut listed: Vec<_> = graph
        .public_spaces()
        .into_iter()
        .map(|(_, space)| space.slug.as_str())
        .collect();
    listed.sort();
    assert_eq!(listed, ["open", "titled"]);
}

/// A minimal but valid site for the load cache tests: the `sakka.toml`
/// `SiteConfig::load` requires, plus one post two levels deep (space /
/// category / post), which is where `load` looks for `.typ` bodies.
fn write_min_site(project_dir: &std::path::Path) {
    std::fs::create_dir_all(project_dir.join("content/space/category")).unwrap();
    std::fs::write(
        project_dir.join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"\"\n",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("content/space/category/post.typ"),
        "---\ntitle = \"P\"\ndate = \"2026-01-01\"\n---\nshort",
    )
    .unwrap();
}

#[test]
fn load_cached_reuses_until_content_changes() {
    // A unique temp dir (distinct from the config test) so its cache key
    // never collides with another test's.
    let tmp =
        std::env::temp_dir().join(format!("sakka-graph-cache-content-{}", std::process::id()));
    std::fs::remove_dir_all(&tmp).ok();
    write_min_site(&tmp);
    let config = SiteConfig::load(&tmp).unwrap();

    let g1 = ContentGraph::load_cached(&tmp, config.clone(), false, None).unwrap();
    let g2 = ContentGraph::load_cached(&tmp, config.clone(), false, None).unwrap();
    assert!(
        Arc::ptr_eq(&g1, &g2),
        "unchanged content reuses the cached graph"
    );

    // A post edit (different size, robust to coarse mtime) must rebuild.
    std::fs::write(
        tmp.join("content/space/category/post.typ"),
        "---\ntitle = \"P\"\ndate = \"2026-01-01\"\n---\na much longer body than before",
    )
    .unwrap();
    let g3 = ContentGraph::load_cached(&tmp, config, false, None).unwrap();
    assert!(!Arc::ptr_eq(&g1, &g3), "a post edit invalidates the cache");

    std::fs::remove_dir_all(&tmp).ok();
}

/// The homepage previews load space metadata from the database on every edit.
/// Database rows can change without a file edit, so a graph built from them is
/// reused only while that metadata is unchanged.
#[test]
fn load_cached_reuses_a_database_backed_graph_until_its_metadata_changes() {
    let tmp = std::env::temp_dir().join(format!("sakka-graph-cache-db-{}", std::process::id()));
    std::fs::remove_dir_all(&tmp).ok();
    write_min_site(&tmp);
    let config = SiteConfig::load(&tmp).unwrap();
    let mut preloaded = PreloadedConfig {
        spaces: HashMap::from([("space".into(), toml::from_str("name = \"Space\"").unwrap())]),
        categories: HashMap::new(),
        structure_by_theme: HashMap::new(),
        refused_schedules: Default::default(),
        post_inputs: None,
    };

    let g1 = ContentGraph::load_cached(&tmp, config.clone(), false, Some(&preloaded)).unwrap();
    let g2 = ContentGraph::load_cached(&tmp, config.clone(), false, Some(&preloaded)).unwrap();
    assert!(Arc::ptr_eq(&g1, &g2), "unchanged metadata reuses the graph");

    preloaded.spaces.get_mut("space").unwrap().name = "Renamed".into();
    let g3 = ContentGraph::load_cached(&tmp, config.clone(), false, Some(&preloaded)).unwrap();
    assert!(
        !Arc::ptr_eq(&g1, &g3),
        "changed metadata rebuilds the graph"
    );
    assert_eq!(g3.spaces()[0].1.config.name, "Renamed");

    let from_files = ContentGraph::load_cached(&tmp, config, false, None).unwrap();
    assert!(
        !Arc::ptr_eq(&g3, &from_files),
        "a file-backed load never serves the database-backed graph"
    );

    std::fs::remove_dir_all(&tmp).ok();
}

#[test]
fn load_cached_invalidates_on_config_change() {
    let tmp = std::env::temp_dir().join(format!("sakka-graph-cache-config-{}", std::process::id()));
    std::fs::remove_dir_all(&tmp).ok();
    write_min_site(&tmp);
    let config = SiteConfig::load(&tmp).unwrap();

    let g1 = ContentGraph::load_cached(&tmp, config, false, None).unwrap();

    // Editing sakka.toml (an input to the embedded SiteConfig) must rebuild
    // even though no content file changed — the config is folded into the
    // signature. Different length => size differs, robust to coarse mtime.
    std::fs::write(
        tmp.join("sakka.toml"),
        "title = \"Test — renamed site\"\nbase_url = \"\"\n",
    )
    .unwrap();
    let config2 = SiteConfig::load(&tmp).unwrap();
    let g2 = ContentGraph::load_cached(&tmp, config2, false, None).unwrap();
    assert!(
        !Arc::ptr_eq(&g1, &g2),
        "a sakka.toml edit invalidates the cached graph"
    );

    std::fs::remove_dir_all(&tmp).ok();
}

fn make_frontmatter(title: &str, date: &str) -> Frontmatter {
    Frontmatter {
        title: title.to_string(),
        date: date.to_string(),
        tags: vec![],
        summary: None,
        draft: false,
        content_type: "post".to_string(),
        refs: vec![],
        series: None,
        episode: None,
        deleted_at: None,
        publish_at: None,
        visibility: PostVisibility::Public,
        sticky: false,
        parent_category: None,
        parent_slug: None,
        license: None,
        cover: None,
        byline: None,
    }
}

pub(crate) fn build_test_graph() -> ContentGraph {
    let mut graph = DiGraph::new();
    let config = SiteConfig {
        title: "Test".to_string(),
        base_url: "https://example.com".to_string(),
        description: None,
        default_theme: None,
        homepage_theme: None,
        api_token_hash: None,
        setup_token_hash: None,
        instance_host: None,
        trusted_proxies: Vec::new(),
        posts_per_page: None,
        locale: None,
        date_format: None,
        headers: Default::default(),
        git: Default::default(),
        media: Default::default(),
        hooks: Default::default(),
        editor: Default::default(),
        default_license: None,
        default_visibility: None,
        icon: None,
        oidc: vec![],
        footer_text: None,
        admin_bar_style: None,
        show_license_footer: true,
        show_license_badge: true,
        nav_links: vec![],
        nav_pages: vec![],
        logo_url: String::new(),
        logo_position: String::new(),
        logo_size: String::new(),
        show_title: true,
        snippets: vec![],
        security: Default::default(),
        monitoring: Default::default(),
        server: Default::default(),
    };
    let site = graph.add_node(NodeKind::Site(SiteData {
        config: config.clone(),
    }));

    // Space: anime
    let anime = graph.add_node(NodeKind::Space(SpaceData {
        slug: "anime".to_string(),
        config: SpaceConfig {
            name: "Anime".to_string(),
            description: None,
            theme: None,
            space_type: "blog".to_string(),
            layout: None,
            sections: None,
            cover: None,
            cover_focal: None,
            cover_video: None,
            theme_card_default: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
            visibility: SpaceVisibility::Public,
            default_visibility: None,
            default_license: None,
            backend_name: None,
        },
    }));
    graph.add_edge(site, anime, EdgeKind::Contains);

    // Category: dragonball
    let dbz = graph.add_node(NodeKind::Category(CategoryData {
        slug: "dragonball".to_string(),
        config: CategoryConfig {
            name: "Dragon Ball".to_string(),
            description: None,
            icon: None,
            color: None,
        },
    }));
    graph.add_edge(anime, dbz, EdgeKind::Contains);

    // Post: ep-001
    let mut fm1 = make_frontmatter("Episode 1", "2026-02-01");
    fm1.tags = vec!["dbz".to_string(), "saiyan".to_string()];
    fm1.series = Some("dbz-saga".to_string());
    fm1.episode = Some(1);
    fm1.refs = vec!["anime/dragonball/goku".to_string()];

    let ep1 = graph.add_node(NodeKind::Content(ContentData {
        slug: "ep-001".to_string(),
        frontmatter: fm1,
        typst_body: "= Episode 1".to_string(),
        compiled_html: None,
    }));
    graph.add_edge(dbz, ep1, EdgeKind::Contains);

    // Post: ep-002
    let mut fm2 = make_frontmatter("Episode 2", "2026-02-02");
    fm2.tags = vec!["dbz".to_string()];
    fm2.series = Some("dbz-saga".to_string());
    fm2.episode = Some(2);

    let ep2 = graph.add_node(NodeKind::Content(ContentData {
        slug: "ep-002".to_string(),
        frontmatter: fm2,
        typst_body: "= Episode 2".to_string(),
        compiled_html: None,
    }));
    graph.add_edge(dbz, ep2, EdgeKind::Contains);

    // Page: goku (wiki-style)
    let fm_goku = Frontmatter {
        title: "Goku".to_string(),
        date: "2026-01-01".to_string(),
        tags: vec!["saiyan".to_string()],
        summary: Some("Character page".to_string()),
        draft: false,
        content_type: "page".to_string(),
        refs: vec![],
        series: None,
        episode: None,
        deleted_at: None,
        publish_at: None,
        visibility: PostVisibility::Public,
        sticky: false,
        parent_category: None,
        parent_slug: None,
        license: None,
        cover: None,
        byline: None,
    };

    let goku = graph.add_node(NodeKind::Content(ContentData {
        slug: "goku".to_string(),
        frontmatter: fm_goku,
        typst_body: "= Goku".to_string(),
        compiled_html: None,
    }));
    graph.add_edge(dbz, goku, EdgeKind::Contains);

    // Series
    let series = graph.add_node(NodeKind::Series(SeriesData {
        slug: "dbz-saga".to_string(),
    }));
    graph.add_edge(ep1, series, EdgeKind::InSeries { episode: 1 });
    graph.add_edge(ep2, series, EdgeKind::InSeries { episode: 2 });

    // Cross-reference: ep-001 → goku
    graph.add_edge(ep1, goku, EdgeKind::References);

    let mut cg = ContentGraph {
        post_inputs: None,
        captured_sources: HashMap::new(),
        graph,
        site,
        owned: Default::default(),
        slug_index: HashMap::new(),
        space_slug_index: HashMap::new(),
        structure_by_theme: HashMap::new(),
        portals: HashMap::new(),
        invalid_publish_times: Vec::new(),
        invalid_addresses: Vec::new(),
        space_access: Default::default(),
    };
    cg.rebuild_slug_indexes();
    cg
}

/// `build_test_graph` plus `extra` public blog spaces `space-1` to
/// `space-{extra}`.
pub(crate) fn build_test_graph_with_spaces(extra: usize) -> ContentGraph {
    let mut cg = build_test_graph();
    let config = cg
        .spaces()
        .into_iter()
        .find(|(_, s)| s.slug == "anime")
        .expect("anime space")
        .1
        .config
        .clone();
    for n in 1..=extra {
        let slug = format!("space-{n}");
        let space = cg.graph.add_node(NodeKind::Space(SpaceData {
            slug: slug.clone(),
            config: SpaceConfig {
                name: slug,
                ..config.clone()
            },
        }));
        cg.graph.add_edge(cg.site, space, EdgeKind::Contains);
    }
    cg.rebuild_slug_indexes();
    cg
}

/// A graph for visibility tests: one public blog with a public + a private
/// post, one unlisted blog, one private blog (each with a public post). The
/// home hero must surface ONLY the public blog and ONLY its public post.
pub(crate) fn build_visibility_test_graph() -> ContentGraph {
    fn space_node(graph: &mut DiGraph<NodeKind, EdgeKind>, slug: &str, vis: &str) -> NodeIndex {
        graph.add_node(NodeKind::Space(SpaceData {
            slug: slug.to_string(),
            config: SpaceConfig {
                name: slug.to_string(),
                description: Some(format!("{slug} blog")),
                theme: None,
                space_type: "blog".to_string(),
                layout: None,
                sections: None,
                cover: None,
                cover_focal: None,
                cover_video: None,
                theme_card_default: None,
                card_label: None,
                accent_color: None,
                card_source: None,
                card_animation: None,
                visibility: SpaceVisibility::parse(vis).expect("test visibility"),
                default_visibility: None,
                default_license: None,
                backend_name: None,
            },
        }))
    }
    fn post_node(graph: &mut DiGraph<NodeKind, EdgeKind>, slug: &str, vis: &str) -> NodeIndex {
        let mut fm = make_frontmatter(slug, "2026-03-01");
        fm.visibility = PostVisibility::parse(vis).expect("test visibility");
        graph.add_node(NodeKind::Content(ContentData {
            slug: slug.to_string(),
            frontmatter: fm,
            typst_body: String::new(),
            compiled_html: Some(String::new()),
        }))
    }
    fn cat_node(graph: &mut DiGraph<NodeKind, EdgeKind>, slug: &str) -> NodeIndex {
        graph.add_node(NodeKind::Category(CategoryData {
            slug: slug.to_string(),
            config: CategoryConfig {
                name: slug.to_string(),
                description: None,
                icon: None,
                color: None,
            },
        }))
    }

    let mut graph = DiGraph::new();
    let config = SiteConfig {
        title: "Test".to_string(),
        base_url: "https://example.com".to_string(),
        description: None,
        default_theme: None,
        homepage_theme: None,
        api_token_hash: None,
        setup_token_hash: None,
        instance_host: None,
        trusted_proxies: Vec::new(),
        posts_per_page: None,
        locale: None,
        date_format: None,
        headers: Default::default(),
        git: Default::default(),
        media: Default::default(),
        hooks: Default::default(),
        editor: Default::default(),
        default_license: None,
        default_visibility: None,
        icon: None,
        oidc: vec![],
        footer_text: None,
        admin_bar_style: None,
        show_license_footer: true,
        show_license_badge: true,
        nav_links: vec![],
        nav_pages: vec![],
        logo_url: String::new(),
        logo_position: String::new(),
        logo_size: String::new(),
        show_title: true,
        snippets: vec![],
        security: Default::default(),
        monitoring: Default::default(),
        server: Default::default(),
    };
    let site = graph.add_node(NodeKind::Site(SiteData { config }));

    // public blog: one public post (must surface), one private post (must NOT)
    let pubb = space_node(&mut graph, "openblog", "public");
    graph.add_edge(site, pubb, EdgeKind::Contains);
    let cat = cat_node(&mut graph, "main");
    graph.add_edge(pubb, cat, EdgeKind::Contains);
    let live = post_node(&mut graph, "live-post", "public");
    graph.add_edge(cat, live, EdgeKind::Contains);
    let secret = post_node(&mut graph, "secret-post", "private");
    graph.add_edge(cat, secret, EdgeKind::Contains);

    // unlisted blog with a public post (blog must NOT surface)
    let unl = space_node(&mut graph, "unlisted-blog", "unlisted");
    graph.add_edge(site, unl, EdgeKind::Contains);
    let ucat = cat_node(&mut graph, "u");
    graph.add_edge(unl, ucat, EdgeKind::Contains);
    let up = post_node(&mut graph, "u-post", "public");
    graph.add_edge(ucat, up, EdgeKind::Contains);

    // private blog with a public post (blog must NOT surface)
    let prv = space_node(&mut graph, "private-blog", "private");
    graph.add_edge(site, prv, EdgeKind::Contains);
    let pcat = cat_node(&mut graph, "p");
    graph.add_edge(prv, pcat, EdgeKind::Contains);
    let pp = post_node(&mut graph, "p-post", "public");
    graph.add_edge(pcat, pp, EdgeKind::Contains);

    let mut cg = ContentGraph {
        post_inputs: None,
        captured_sources: HashMap::new(),
        graph,
        site,
        owned: Default::default(),
        slug_index: HashMap::new(),
        space_slug_index: HashMap::new(),
        structure_by_theme: HashMap::new(),
        portals: HashMap::new(),
        invalid_publish_times: Vec::new(),
        invalid_addresses: Vec::new(),
        space_access: Default::default(),
    };
    cg.rebuild_slug_indexes();
    cg
}

#[test]
fn test_spaces() {
    let g = build_test_graph();
    let subs = g.spaces();
    assert_eq!(subs.len(), 1);
    assert_eq!(subs[0].1.slug, "anime");
}

#[test]
fn test_categories() {
    let g = build_test_graph();
    let subs = g.spaces();
    let cats = g.categories_of(subs[0].0);
    assert_eq!(cats.len(), 1);
    assert_eq!(cats[0].1.slug, "dragonball");
}

#[test]
fn test_contents_sorted_by_date() {
    let g = build_test_graph();
    let subs = g.spaces();
    let cats = g.categories_of(subs[0].0);
    let contents = g.contents_of(cats[0].0);
    // 3 items: ep-002 (2026-02-02), ep-001 (2026-02-01), goku (2026-01-01) — date desc
    assert_eq!(contents.len(), 3);
    assert_eq!(contents[0].1.slug, "ep-002");
    assert_eq!(contents[1].1.slug, "ep-001");
    assert_eq!(contents[2].1.slug, "goku");
}

#[test]
fn test_ancestry() {
    let g = build_test_graph();
    let all = g.all_content();
    let (content_id, sub_id, cat_id) = all[0];

    let (parent_cat, _) = g.parent_category(content_id);
    assert_eq!(parent_cat, cat_id);

    let (parent_sub, _) = g.parent_space_of_content(content_id);
    assert_eq!(parent_sub, sub_id);
}

#[test]
fn test_cache_key() {
    let g = build_test_graph();
    let subs = g.spaces();
    let cats = g.categories_of(subs[0].0);
    let contents = g.contents_of(cats[0].0);
    // ep-002 is first (date desc)
    let key = g.cache_key(contents[0].0);
    assert_eq!(key, "blogs/anime/dragonball/ep-002");
}

#[test]
fn test_tags_for_space() {
    let g = build_test_graph();
    let subs = g.spaces();
    let tags = g.tags_for_space(subs[0].0);
    assert_eq!(tags.len(), 2); // "dbz" and "saiyan"
    assert_eq!(tags["dbz"].len(), 2); // ep-001, ep-002
    assert_eq!(tags["saiyan"].len(), 2); // ep-001, goku
}

#[test]
fn test_backlinks() {
    let g = build_test_graph();
    let subs = g.spaces();
    let cats = g.categories_of(subs[0].0);
    let contents = g.contents_of(cats[0].0);
    // goku is contents[2]
    let goku_id = contents[2].0;
    let backlinks = g.backlinks_to(goku_id);
    assert_eq!(backlinks.len(), 1);
    assert_eq!(backlinks[0].1.slug, "ep-001");
}

#[test]
fn test_series() {
    let g = build_test_graph();
    let subs = g.spaces();
    let cats = g.categories_of(subs[0].0);
    let contents = g.contents_of(cats[0].0);
    // ep-001 is contents[1]
    let ep1_id = contents[1].0;

    let (series_id, series_data, episode) = g.series_of(ep1_id).unwrap();
    assert_eq!(series_data.slug, "dbz-saga");
    assert_eq!(episode, 1);

    let episodes = g.series_episodes(series_id);
    assert_eq!(episodes.len(), 2);
    assert_eq!(episodes[0].2, 1); // episode 1
    assert_eq!(episodes[1].2, 2); // episode 2
}

#[test]
fn test_children_of() {
    let mut g = build_test_graph();

    let subs = g.spaces();
    let space_id = subs[0].0;
    let cats = g.categories_of(space_id);
    let cat_id = cats[0].0;

    // Add a "zebra" root page and a child page that references goku as parent
    let mut fm_zebra = make_frontmatter("Zebra", "2026-01-10");
    fm_zebra.parent_slug = None; // root

    let zebra = g.graph.add_node(NodeKind::Content(ContentData {
        slug: "zebra".to_string(),
        frontmatter: fm_zebra,
        typst_body: "= Zebra".to_string(),
        compiled_html: None,
    }));
    g.graph.add_edge(cat_id.0, zebra, EdgeKind::Contains);

    let mut fm_child = make_frontmatter("Child of Goku", "2026-01-11");
    fm_child.parent_slug = Some("goku".to_string());

    let child = g.graph.add_node(NodeKind::Content(ContentData {
        slug: "goku-child".to_string(),
        frontmatter: fm_child,
        typst_body: "= Child".to_string(),
        compiled_html: None,
    }));
    g.graph.add_edge(cat_id.0, child, EdgeKind::Contains);

    // Root pages (parent = None): ep-001, ep-002, goku, zebra (goku-child has parent)
    let roots = g.children_of(space_id, None);
    assert_eq!(roots.len(), 4, "should have 4 root pages");
    assert!(!roots.iter().any(|(_, d)| d.slug == "goku-child"));

    // Children of goku
    let goku_children = g.children_of(space_id, Some("goku"));
    assert_eq!(goku_children.len(), 1);
    assert_eq!(goku_children[0].1.slug, "goku-child");

    // Alphabetical by title within children
    let a_child: String = {
        let mut fm = make_frontmatter("Alpha", "2026-01-12");
        fm.parent_slug = Some("goku".to_string());
        let idx = g.graph.add_node(NodeKind::Content(ContentData {
            slug: "alpha".to_string(),
            frontmatter: fm,
            typst_body: String::new(),
            compiled_html: None,
        }));
        g.graph.add_edge(cat_id.0, idx, EdgeKind::Contains);
        "alpha".to_string()
    };
    let sorted = g.children_of(space_id, Some("goku"));
    assert_eq!(sorted.len(), 2);
    assert_eq!(sorted[0].1.slug, a_child); // "Alpha" < "Child of Goku"
}

#[test]
fn test_resolve_wikilink() {
    let g = build_test_graph();

    // Known slugs should resolve
    assert!(g.resolve_wikilink("goku").is_some());
    assert!(g.resolve_wikilink("ep-001").is_some());
    assert!(g.resolve_wikilink("ep-002").is_some());

    // Unknown slug returns None
    assert!(g.resolve_wikilink("frieza").is_none());
    assert!(g.resolve_wikilink("").is_none());

    // Resolved content has correct data
    let cid = g.resolve_wikilink("goku").unwrap();
    assert_eq!(g.content(cid).frontmatter.title, "Goku");
}

#[test]
fn test_set_compiled_html() {
    let mut g = build_test_graph();
    let all = g.all_content();
    let (cid, _, _) = all[0];
    assert!(g.content(cid).compiled_html.is_none());
    g.set_compiled_html(cid, "<p>Hello</p>".to_string());
    assert_eq!(
        g.content(cid).compiled_html.as_deref(),
        Some("<p>Hello</p>")
    );
}

#[test]
fn test_unique_themes() {
    let g = build_test_graph();
    let themes = g.unique_themes();
    assert_eq!(themes.len(), 1);
    assert!(themes.contains(&"vanilla-base"));
}

#[test]
fn test_structure_attrs() {
    let mut g = build_test_graph();
    // A theme with resolved structure renders a leading-space attribute
    // string in BTreeMap key order; values land verbatim as data-*.
    let mut values = BTreeMap::new();
    values.insert("chrome".to_string(), "on".to_string());
    values.insert("prompts".to_string(), "off".to_string());
    g.structure_by_theme.insert("terminal".to_string(), values);

    assert_eq!(
        g.structure_attrs("terminal"),
        " data-chrome=\"on\" data-prompts=\"off\""
    );

    // An unknown theme (none resolved) emits nothing so the body is unchanged.
    assert_eq!(g.structure_attrs("vanilla-base"), "");

    // A resolved-but-empty structure map also emits nothing.
    g.structure_by_theme
        .insert("bare".to_string(), BTreeMap::new());
    assert_eq!(g.structure_attrs("bare"), "");

    // Defence in depth: a value carrying attribute-breaking characters (an
    // untrusted manifest's crafted option) is escaped, and a key that isn't a
    // clean identifier is dropped — neither can break out of the <body> tag.
    let mut hostile = BTreeMap::new();
    hostile.insert(
        "chrome".to_string(),
        "off\"><script>alert(1)</script>".to_string(),
    );
    hostile.insert("bad key\" onmouseover=x".to_string(), "on".to_string());
    g.structure_by_theme.insert("evil".to_string(), hostile);
    let attrs = g.structure_attrs("evil");
    assert_eq!(
        attrs,
        " data-chrome=\"off&quot;&gt;&lt;script&gt;alert(1)&lt;/script&gt;\""
    );
    assert!(
        !attrs.contains("onmouseover"),
        "non-identifier key dropped: {attrs}"
    );
    assert!(
        !attrs.contains('<'),
        "no raw angle bracket escapes into the body tag: {attrs}"
    );
}

#[test]
fn test_post_counts() {
    let g = build_test_graph();
    let subs = g.spaces();
    assert_eq!(g.post_count_for_space(subs[0].0), 3);
    let cats = g.categories_of(subs[0].0);
    assert_eq!(g.post_count_for_category(cats[0].0), 3);
}

// ── clear_unavailable_themes ──────────────────────────────────────

#[test]
fn clear_unavailable_themes_resets_excluded_space_theme_to_none() {
    let mut g = build_test_graph();
    let space_id = g.spaces()[0].0;
    if let NodeKind::Space(data) = &mut g.graph[space_id.0] {
        data.config.theme = Some("broken".to_string());
    }

    g.clear_unavailable_themes(&["broken".to_string()]);

    assert_eq!(
        g.space(space_id).config.theme,
        None,
        "a space assigned to an excluded theme must fall back to the site default"
    );
}

#[test]
fn clear_unavailable_themes_resets_excluded_homepage_theme_to_none() {
    let mut g = build_test_graph();
    if let NodeKind::Site(data) = &mut g.graph[g.site] {
        data.config.homepage_theme = Some("broken".to_string());
    }

    g.clear_unavailable_themes(&["broken".to_string()]);

    assert_eq!(
        g.config().homepage_theme.as_deref(),
        None,
        "a homepage assigned to an excluded theme must fall back to the site default"
    );
}

#[test]
fn clear_unavailable_themes_leaves_healthy_assignments_untouched() {
    let mut g = build_test_graph();
    let space_id = g.spaces()[0].0;
    if let NodeKind::Space(data) = &mut g.graph[space_id.0] {
        data.config.theme = Some("terminal".to_string());
    }

    // "broken" is excluded, but this space uses "terminal" — unaffected.
    g.clear_unavailable_themes(&["broken".to_string()]);

    assert_eq!(g.space(space_id).config.theme.as_deref(), Some("terminal"));
}

#[test]
fn clear_unavailable_themes_noop_on_empty_excluded_list() {
    let mut g = build_test_graph();
    let space_id = g.spaces()[0].0;
    if let NodeKind::Space(data) = &mut g.graph[space_id.0] {
        data.config.theme = Some("terminal".to_string());
    }

    g.clear_unavailable_themes(&[]);

    assert_eq!(g.space(space_id).config.theme.as_deref(), Some("terminal"));
}
