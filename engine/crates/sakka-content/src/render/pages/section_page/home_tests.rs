use super::*;
use crate::content::graph::{
    build_test_graph, build_test_graph_with_spaces, build_visibility_test_graph,
};
use serde_json::json;

fn scaffold_themes_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes")
}

fn scaffold_engine() -> TemplateEngine {
    TemplateEngine::load(&scaffold_themes_dir(), &["vanilla-base"])
        .expect("load vanilla-base scaffold theme")
}

/// Copy `token_link` from `scope_threading_tests.rs:20-29` unchanged.
fn token_link(html: &str) -> &str {
    let start = html
        .find("theme-tokens.css")
        .expect("page should link the per-scope token-override sheet");
    let tail = &html[start..];
    let end = tail.find('"').unwrap_or(tail.len());
    &tail[..end]
}

/// Render a home document as the build will (published, no preview).
fn render_document(
    graph: &ContentGraph,
    document: &PageDocument,
    snippets: &[ManagedSnippet],
    scripts: bool,
) -> String {
    let (engine, themes) = (scaffold_engine(), scaffold_themes_dir());
    SectionPageRenderer::for_home(&engine, graph, &themes, document, snippets, scripts, false)
        .unwrap()
        .render(1)
        .unwrap()
}

/// Render the home converted from a legacy `home.sections` value.
fn home(graph: &ContentGraph, sections: &str) -> String {
    let sections: Vec<serde_json::Value> = serde_json::from_str(sections).unwrap();
    let (document, _) = crate::home_portal::legacy_home_document(&sections);
    render_document(graph, &document, &[], false)
}

/// A temporary site with one empty public blog `news` and extra `sakka.toml` lines.
fn site(config: &str) -> (tempfile::TempDir, ContentGraph) {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        format!("title='Site'\nbase_url='https://example.test'\n{config}"),
    )
    .unwrap();
    std::fs::create_dir_all(tmp.path().join("content/news/general")).unwrap();
    std::fs::write(tmp.path().join("content/news/_space.toml"), "name='News'\n").unwrap();
    let config = crate::config::SiteConfig::load(tmp.path()).unwrap();
    let graph = ContentGraph::load(&tmp.path().join("content"), config, false, None).unwrap();
    (tmp, graph)
}

#[test]
fn the_home_keeps_the_old_home_head_and_has_no_heading() {
    let html = home(&build_test_graph(), r#"[{"type":"spaces"}]"#);
    let link = token_link(&html);
    assert!(
        link.contains("scope=homepage"),
        "home should request the homepage scope; got `{link}`"
    );

    for expected in [
        "<title>Test</title>",
        r#"<body data-scope="homepage" class="page-home""#,
        r#"<link rel="canonical" href="https://example.com/">"#,
        r#"<meta property="og:type" content="website">"#,
        r#"<meta property="og:title" content="Test">"#,
        r#"<meta property="og:url" content="https://example.com/">"#,
        r#"<div class="page-content"><div id="home-portal" class="section-page">"#,
        r#"<section id="home-portal-section-section-1""#,
        "/static/custom.js",
        "sakka-fab.js",
    ] {
        assert!(
            html.contains(expected),
            "home should contain {expected}: {html}"
        );
    }
    for absent in [
        r#"property="og:description""#,
        "<h1",
        "page-title",
        " — Test</title>",
    ] {
        assert!(
            !html.contains(absent),
            "home should not contain {absent}: {html}"
        );
    }
}

#[test]
fn the_home_lists_public_spaces_by_name() {
    let html = home(&build_visibility_test_graph(), r#"[{"type":"spaces"}]"#);
    assert_eq!(html.matches(r#"class="space-card sakka-card"#).count(), 1);
    assert!(html.contains("/blogs/openblog/"));
    assert!(!html.contains("unlisted-blog"));
    assert!(!html.contains("private-blog"));

    let html = home(&build_test_graph(), r#"[{"type":"spaces"}]"#);
    assert!(html.contains(">Anime<"));
    assert!(!html.contains(">anime<"));
}

#[test]
fn an_unbounded_home_spaces_section_lists_every_public_space() {
    let html = home(&build_test_graph_with_spaces(65), r#"[{"type":"spaces"}]"#);
    assert_eq!(html.matches(r#"class="space-card sakka-card"#).count(), 66);
    assert!(html.contains("/space-65/"));
}

#[test]
fn the_home_renders_with_the_homepage_theme() {
    let (_tmp, graph) = site("homepage_theme='missing-theme'\n");
    let themes = scaffold_themes_dir();
    let engine = scaffold_engine();
    let Err(home_error) = SectionPageRenderer::for_home(
        &engine,
        &graph,
        &themes,
        &PageDocument::default(),
        &[],
        false,
        false,
    )
    .unwrap()
    .render(1) else {
        panic!("home theme should be rejected")
    };
    assert_eq!(home_error.to_string(), "Theme not found: missing-theme");

    let page = render_section_page(
        &engine,
        &graph,
        &themes,
        "About",
        "about",
        &PageDocument::default(),
        &[],
        false,
        false,
    );
    assert!(page.is_ok(), "site theme should still render: {page:?}");
}

/// Tera refuses a template that fills a block its parents lack, so the engine's
/// home template must not stop a theme with a smaller `base.html` from loading.
#[test]
fn a_theme_whose_base_lacks_the_home_blocks_renders_its_own_home() {
    let themes = tempfile::tempdir().unwrap();
    let theme = themes.path().join("plain");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(
        theme.join("base.html"),
        "<body>{% block content %}{% endblock %}</body>",
    )
    .unwrap();
    std::fs::write(
        theme.join("section_page.html"),
        r#"{% extends "base.html" %}{% block content %}<main class="own-home">{{ content | safe }}</main>{% endblock %}"#,
    )
    .unwrap();
    let engine = TemplateEngine::load(themes.path(), &["plain"])
        .expect("a base.html without the home's blocks should still load");
    assert!(!engine.has_template("plain", crate::render::templates::HOME_PAGE_TEMPLATE));

    let (_tmp, graph) = site("homepage_theme='plain'\n");
    let html = SectionPageRenderer::for_home(
        &engine,
        &graph,
        themes.path(),
        &PageDocument::default(),
        &[],
        false,
        false,
    )
    .unwrap()
    .render(1)
    .unwrap();
    assert!(html.contains(r#"<main class="own-home">"#), "{html}");
}

#[test]
fn the_home_uses_the_home_portal_ids_and_script_file() {
    let snippets: Vec<ManagedSnippet> = serde_json::from_value(json!([{
        "id": "home-script",
        "name": "Home script",
        "type": "js",
        "code": "root.dataset.loaded = 'home';",
        "enabled": true,
        "placement": "pages"
    }]))
    .unwrap();
    let document: PageDocument = serde_json::from_value(json!({
        "version": 3,
        "script": "home-script",
        "script_enabled": true,
        "sections": [{
            "id": "intro",
            "name": "Intro",
            "type": "text",
            "body": "Hi",
            "script": "home-script",
            "script_enabled": true
        }]
    }))
    .unwrap();
    let graph = build_test_graph();
    let themes = scaffold_themes_dir();
    let engine = scaffold_engine();

    let html = render_document(&graph, &document, &snippets, true);
    let script =
        SectionPageRenderer::for_home(&engine, &graph, &themes, &document, &snippets, true, false)
            .unwrap()
            .scripts()
            .unwrap();
    assert!(html.contains(r#"<section id="home-portal-section-intro""#));
    assert!(
        html.contains(r#"<script src="https://example.com/static/home-portal.js" defer></script>"#)
    );
    assert_eq!(script.matches("getElementById(\"home-portal\")").count(), 1);
    assert_eq!(
        script
            .matches("getElementById(\"home-portal-section-intro\")")
            .count(),
        1
    );
    assert_eq!(script.matches("root.dataset.loaded = 'home';").count(), 2);

    let html = render_document(&graph, &document, &snippets, false);
    let script =
        SectionPageRenderer::for_home(&engine, &graph, &themes, &document, &snippets, false, false)
            .unwrap()
            .scripts()
            .unwrap();
    assert!(!html.contains("home-portal.js"));
    assert_eq!(script, "");
}

#[test]
fn the_home_rejects_a_theme_a_space_and_pagination() {
    let graph = build_test_graph();
    let themes = scaffold_themes_dir();
    let engine = scaffold_engine();
    let rejected = |document: PageDocument| {
        SectionPageRenderer::for_home(&engine, &graph, &themes, &document, &[], false, false)
            .err()
            .expect("home document should be rejected")
            .to_string()
    };

    assert_eq!(
        rejected(
            serde_json::from_value(json!({
                "version": 3,
                "theme": "vanilla-base",
                "sections": []
            }))
            .unwrap()
        ),
        "The home Portal cannot set a theme or a space"
    );
    assert_eq!(
        rejected(
            serde_json::from_value(json!({
                "version": 3,
                "space": "anime",
                "sections": []
            }))
            .unwrap()
        ),
        "The home Portal cannot set a theme or a space"
    );
    assert_eq!(
        rejected(
            serde_json::from_value(json!({
                "version": 3,
                "sections": [{
                    "id": "p",
                    "name": "P",
                    "type": "posts",
                    "count": 6,
                    "pagination": true
                }]
            }))
            .unwrap()
        ),
        "Posts sections on the home Portal cannot paginate"
    );
}

#[test]
fn other_section_pages_keep_their_title_and_heading() {
    let themes = scaffold_themes_dir();
    let html = render_section_page(
        &scaffold_engine(),
        &build_test_graph(),
        &themes,
        "Game release",
        "game",
        &PageDocument::default(),
        &[],
        false,
        false,
    )
    .unwrap();
    assert!(html.contains("<title>Game release — Test</title>"));
    assert!(html.contains(r#"<h1 class="page-title">Game release</h1>"#));
    assert!(html.contains(r#"<link rel="canonical" href="https://example.com/game/">"#));
    assert!(html.contains(r#"data-scope="default""#));
    assert!(!html.contains("page-home"));
    assert!(!html.contains(r#"og:type"#));
}

#[test]
fn the_home_hero_brand_is_the_site_title() {
    let html = home(&build_test_graph(), r#"[{"type":"hero","top_bar":true}]"#);
    assert!(html.contains(r#"<div class="hero-brand sakka-hero-brand">Test</div>"#));
}

#[test]
fn home_page_requests_homepage_scope() {
    let graph = build_test_graph();
    let out = home(&graph, "[]");
    let link = token_link(&out);
    assert!(
        link.contains("scope=homepage"),
        "home should request the homepage scope; got `{link}`"
    );
    assert!(
        !link.contains("scope=default"),
        "home must not fall back to the site-wide default scope; got `{link}`"
    );
    assert!(
        out.contains(r#"data-scope="homepage""#),
        "<body> should carry the homepage scope"
    );
}

#[test]
fn home_grid_card_style_is_catalog_driven() {
    let graph = build_test_graph();
    let render = |sections: &str| home(&graph, sections);
    // The grid wrapper carries the resolved style (set before the per-space
    // loop), so these are independent of any space's own theme.

    // No card_style → the theme's declared default (vanilla-base = dominant).
    assert!(
        render(r#"[{"type":"spaces"}]"#).contains("space-grid--dominant"),
        "no card_style falls back to the theme default",
    );
    // A catalog key renders directly — the whole point: no per-style branch.
    assert!(
        render(r#"[{"type":"spaces","card_style":"chapter"}]"#).contains("space-grid--chapter"),
        "a catalog key renders directly",
    );
    // A catalog key the legacy CARD_STYLES list never enumerated (glass) must
    // ALSO render directly: the [cards.*] catalog is the single source of
    // truth, not the hardcoded constant. Regression — the home grid
    // pre-filtered card_style through CARD_STYLES, silently dropping glass to
    // the default before the template could resolve it from the catalog.
    assert!(
        render(r#"[{"type":"spaces","card_style":"glass"}]"#).contains("space-grid--glass"),
        "a catalog key outside the legacy CARD_STYLES list still renders",
    );
    // Legacy alias: the old `gallery` value maps to the glass catalog entry.
    let g = render(r#"[{"type":"spaces","card_style":"gallery"}]"#);
    assert!(
        g.contains("space-grid--glass"),
        "legacy gallery aliases to glass"
    );
    assert!(
        !g.contains("space-grid--gallery"),
        "the legacy class is not emitted"
    );
    // An unknown style → the default, not a dead class or a 500.
    let u = render(r#"[{"type":"spaces","card_style":"nope"}]"#);
    assert!(
        u.contains("space-grid--dominant"),
        "unknown style falls back to the default"
    );
    assert!(
        !u.contains("space-grid--nope"),
        "the unknown class is not emitted"
    );
}

#[test]
fn home_grid_legacy_custom_card_style_aliases_to_goo() {
    // A prior rename turned the "custom" catalog key into "goo"
    // ([cards.custom] -> [cards.goo]); existing homepages still have
    // "custom" stored in section.card_style (migration 0065's own comment
    // confirms real data sits on the old key). Without an alias,
    // home_spaces.html's `catalog[cs] is defined` guard clamps the unknown
    // "custom" key straight to the theme default, silently dropping the
    // goo poster on upgrade. Regression for that silent data loss.
    let graph = build_test_graph();
    let render = |sections: &str| home(&graph, sections);
    let html = render(r#"[{"type":"spaces","card_style":"custom"}]"#);
    assert!(
        html.contains("space-grid--goo"),
        "legacy custom aliases to the goo catalog entry"
    );
    assert!(
        html.contains("space-card--goo"),
        "cards render through the goo style, not the default"
    );
    assert!(
        !html.contains("space-grid--custom"),
        "the retired custom class is never emitted"
    );
    assert!(
        !html.contains("space-grid--dominant"),
        "must not silently clamp to the theme default"
    );
    assert!(
        !html.contains("space-card--dominant"),
        "cards must not clamp to the theme default style"
    );
}

#[test]
fn home_sections_emit_data_layout() {
    let graph = build_test_graph();
    let render = |sections: &str| home(&graph, sections);
    // Spaces: each preset reaches the container as data-layout.
    for l in ["cards", "magazine", "masonry", "list", "broadsheet"] {
        let s = format!(r#"[{{"type":"spaces","layout":"{l}"}}]"#);
        assert!(
            render(&s).contains(&format!(r#"data-layout="{l}""#)),
            "spaces layout {l} must reach the container"
        );
    }
    // Absent layout → cards (unchanged homepages).
    assert!(
        render(r#"[{"type":"spaces"}]"#).contains(r#"data-layout="cards""#),
        "absent layout defaults to cards"
    );
    // Unknown layout → cards (clamped, never leaks).
    assert!(
        render(r#"[{"type":"spaces","layout":"bogus"}]"#).contains(r#"data-layout="cards""#),
        "unknown layout clamps to cards"
    );
    // Posts sections carry it too.
    assert!(
        render(r#"[{"type":"recent_posts","layout":"masonry"}]"#)
            .contains(r#"data-layout="masonry""#),
        "recent_posts layout reaches the container"
    );
    assert!(
        render(r#"[{"type":"featured_posts","layout":"list"}]"#).contains(r#"data-layout="list""#),
        "featured_posts layout reaches the container"
    );
}

/// Template-level: `home_posts.html` is the ONE partial behind all three
/// type names. A legacy-typed section must render byte-for-byte the same
/// user-visible output as its "posts"+source equivalent — heading
/// (blank-title default AND an explicit override), the space-name line
/// (recent only), the featured card modifier (featured only), and the
/// legacy class kept alongside the new stable modifier class.
#[test]
fn home_posts_partial_serves_all_three_type_names_with_identical_output() {
    let graph = build_test_graph();
    let render = |sections: &str| home(&graph, sections);

    let legacy_recent = render(r#"[{"type":"recent_posts","count":2}]"#);
    let merged_recent = render(r#"[{"type":"posts","source":"recent","count":2}]"#);
    for html in [&legacy_recent, &merged_recent] {
        assert!(
            html.contains("<h2>Recent Posts</h2>"),
            "blank title falls back to the recent default heading"
        );
        assert!(
            html.contains("post-card-space"),
            "recent shows the space-name line"
        );
        assert!(
            !html.contains("post-card--featured"),
            "recent never gets the featured modifier"
        );
        assert!(
            html.contains(r#"class="home-posts home-posts--recent home-recent-posts""#),
            "the legacy class survives alongside the new stable modifier"
        );
    }

    let slug = "anime/dragonball/ep-001";
    let legacy_featured = render(&format!(
        r#"[{{"type":"featured_posts","slugs":["{slug}"]}}]"#
    ));
    let merged_featured = render(&format!(
        r#"[{{"type":"posts","source":"featured","slugs":["{slug}"]}}]"#
    ));
    for html in [&legacy_featured, &merged_featured] {
        assert!(
            html.contains("<h2>Featured</h2>"),
            "blank title falls back to the featured default heading"
        );
        assert!(
            html.contains("post-card--featured"),
            "featured gets the card modifier"
        );
        assert!(
            !html.contains("post-card-space"),
            "featured has no space-name line"
        );
        assert!(
            html.contains(r#"class="home-posts home-posts--featured home-featured-posts""#),
            "the legacy class survives alongside the new stable modifier"
        );
    }

    // A title override wins over the per-source default heading, for both sources.
    let titled_recent = render(r#"[{"type":"posts","source":"recent","title":"Custom Heading"}]"#);
    assert!(titled_recent.contains("<h2>Custom Heading</h2>"));
    assert!(!titled_recent.contains("<h2>Recent Posts</h2>"));

    let titled_featured = render(&format!(
        r#"[{{"type":"posts","source":"featured","slugs":["{slug}"],"title":"Custom Featured"}}]"#
    ));
    assert!(titled_featured.contains("<h2>Custom Featured</h2>"));
    assert!(!titled_featured.contains("<h2>Featured</h2>"));
}

#[test]
fn home_renders_catalog_hero_for_spaces_source() {
    // Wires the catalog-driven hero arm: resolve_home_sections now calls
    // resolve_hero + home_hero_feed (no longer dead_code) and the home
    // includes partials/hero.html (not the retired home_hero.html).
    let graph = build_test_graph();
    let sections =
        r#"[{"type":"hero","hero_style":"focus","decorator":"rune","source":"spaces","limit":5}]"#;
    let html = home(&graph, sections);
    assert!(
        html.contains("hero-stage"),
        "home must render the catalog hero shell"
    );
    assert!(
        html.contains("hero--focus"),
        "focus hero style hook present"
    );
}

/// The `section_page.html` vanilla-base shipped before the home became a
/// Portal document. Themes copied from it then still carry this file.
const PRE_PORTAL_SECTION_PAGE: &str = r#"{% extends "base.html" %}
{% block title %}{{ page_title }} — {{ site.title }}{% endblock %}
{% block head %}<link rel="canonical" href="{{ page_url }}">{% endblock %}
{% block content %}
<article class="page">
  {% if not has_hero_heading %}<h1 class="page-title">{{ page_title }}</h1>{% endif %}
  <div class="page-content">{{ content | safe }}</div>
</article>
{% endblock %}
"#;

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A whole-folder copy of the scaffold vanilla-base named `copy`, as New
/// theme and Duplicate make one, in a temporary themes directory.
fn copied_vanilla_base() -> tempfile::TempDir {
    let themes = tempfile::tempdir().unwrap();
    copy_dir(
        &scaffold_themes_dir().join("vanilla-base"),
        &themes.path().join("copy"),
    );
    themes
}

/// Render the home of a site whose homepage theme is `copy` in `themes`.
fn copied_theme_home(themes: &std::path::Path, preview: bool) -> String {
    let (_site, graph) = site("homepage_theme='copy'\ndescription='Field notes'\n");
    let engine = TemplateEngine::load(themes, &["copy"]).unwrap();
    SectionPageRenderer::for_home(
        &engine,
        &graph,
        themes,
        &PageDocument::default(),
        &[],
        false,
        preview,
    )
    .unwrap()
    .render(1)
    .unwrap()
}

fn assert_engine_home_head(html: &str) {
    for expected in [
        "<title>Site</title>",
        r#"<body data-scope="homepage" class="page-home""#,
        r#"<link rel="canonical" href="https://example.test/">"#,
        r#"<meta property="og:type" content="website">"#,
        r#"<meta property="og:title" content="Site">"#,
        r#"<meta property="og:url" content="https://example.test/">"#,
        r#"<meta property="og:description" content="Field notes">"#,
        r#"<article class="page">"#,
        r#"<div class="page-content"><div id="home-portal" class="section-page">"#,
    ] {
        assert!(
            html.contains(expected),
            "home should contain {expected}: {html}"
        );
    }
    for absent in ["<h1", "page-title", " — Site</title>"] {
        assert!(
            !html.contains(absent),
            "home should not contain {absent}: {html}"
        );
    }
}

#[test]
fn a_theme_copied_before_the_portal_home_gets_the_home_head() {
    let themes = copied_vanilla_base();
    std::fs::write(
        themes.path().join("copy/section_page.html"),
        PRE_PORTAL_SECTION_PAGE,
    )
    .unwrap();
    assert_engine_home_head(&copied_theme_home(themes.path(), false));
}

#[test]
fn a_theme_with_only_page_html_gets_the_home_head() {
    let themes = copied_vanilla_base();
    std::fs::remove_file(themes.path().join("copy/section_page.html")).unwrap();
    assert_engine_home_head(&copied_theme_home(themes.path(), false));
}

#[test]
fn a_theme_file_cannot_replace_the_engine_home_template() {
    let themes = copied_vanilla_base();
    std::fs::create_dir_all(themes.path().join("copy/sakka")).unwrap();
    std::fs::write(
        themes.path().join("copy/sakka/home_page.html"),
        r#"{% extends "base.html" %}{% block content %}<h1>Theme home</h1>{% endblock %}"#,
    )
    .unwrap();
    let html = copied_theme_home(themes.path(), false);
    assert!(
        !html.contains("Theme home"),
        "theme file replaced the home: {html}"
    );
    assert_engine_home_head(&html);
}

#[test]
fn the_home_preview_uses_the_engine_home_template() {
    let themes = copied_vanilla_base();
    std::fs::write(
        themes.path().join("copy/section_page.html"),
        PRE_PORTAL_SECTION_PAGE,
    )
    .unwrap();
    assert_engine_home_head(&copied_theme_home(themes.path(), true));
}

#[test]
fn a_theme_without_base_html_renders_the_home_with_its_own_page_template() {
    let themes = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(themes.path().join("copy")).unwrap();
    std::fs::write(
        themes.path().join("copy/page.html"),
        "<html><head><title>{{ site.title }}, own page</title></head><body>{{ content | safe }}</body></html>",
    )
    .unwrap();
    let html = copied_theme_home(themes.path(), false);
    assert!(html.contains("<title>Site, own page</title>"), "{html}");
    assert!(
        html.contains(r#"<div id="home-portal" class="section-page">"#),
        "{html}"
    );
}
