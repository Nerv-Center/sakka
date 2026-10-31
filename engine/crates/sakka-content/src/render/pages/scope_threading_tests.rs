//! Theme scope and preview rendering regression tests.
//! Each page links a per-scope token-override sheet
//! (`{{ scope_tokens_url }}` in `base.html`). These lock that every page
//! requests *its own* scope — `homepage` for the home page, `space.<slug>`
//! for a space's pages, `default` (site-wide) for directory listings — so a
//! per-space or homepage token delta actually renders. Before threading,
//! every page hardcoded `default` and per-scope deltas never loaded.
use super::*;
use crate::content::graph::build_test_graph;

fn scaffold_themes_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes")
}

fn scaffold_engine() -> TemplateEngine {
    TemplateEngine::load(&scaffold_themes_dir(), &["vanilla-base"])
        .expect("load vanilla-base scaffold theme")
}

/// The token-override `<link>` href the page emitted (from `theme-tokens.css`
/// to the closing quote). Isolates the assertion to that one element.
fn token_link(html: &str) -> &str {
    let start = html
        .find("theme-tokens.css")
        .expect("page should link the per-scope token-override sheet");
    let tail = &html[start..];
    let end = tail.find('"').unwrap_or(tail.len());
    &tail[..end]
}

fn anime_space(graph: &ContentGraph) -> SpaceId {
    graph
        .spaces()
        .iter()
        .find(|(_, d)| d.slug == "anime")
        .map(|(id, _)| *id)
        .expect("fixture has an 'anime' space")
}

#[test]
fn home_page_requests_homepage_scope() {
    let graph = build_test_graph();
    let out =
        render_home(&scaffold_engine(), &graph, &scaffold_themes_dir(), "[]").expect("render home");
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
fn space_pages_request_their_space_scope() {
    let graph = build_test_graph();
    let space = anime_space(&graph);
    let out = render_space_index(&scaffold_engine(), &graph, &scaffold_themes_dir(), space)
        .expect("render space index");
    let link = token_link(&out);
    assert!(
        link.contains("scope=space.anime"),
        "a space's pages should request that space's scope; got `{link}`",
    );
    assert!(
        out.contains(r#"data-scope="space.anime""#),
        "<body> should carry the space scope"
    );
}

#[test]
fn post_sections_resolve_style_from_catalog() {
    use crate::content::space::Section;
    let catalog = build_section_catalog(&scaffold_themes_dir(), "vanilla-base");
    let none = HashMap::new();

    // A legacy `post_<arr>` type maps to the matching built-in [sections.<arr>]
    // with no data migration; the resolved style carries its item slots.
    let (style, slots) = resolve_section_style("post_editorial", &none, &catalog).unwrap();
    assert_eq!(style, "editorial");
    assert!(!slots.is_empty(), "resolved style carries its item slots");
    assert_eq!(
        resolve_section_style("post_grid", &none, &catalog)
            .unwrap()
            .0,
        "grid"
    );

    // An explicit `section_style` prop overrides the arrangement (forward path).
    let mut over = HashMap::new();
    over.insert(
        "section_style".to_string(),
        toml::Value::String("list".into()),
    );
    assert_eq!(
        resolve_section_style("post_grid", &over, &catalog)
            .unwrap()
            .0,
        "list"
    );

    // An unknown style falls back to grid; masthead stays styleless.
    assert_eq!(
        resolve_section_style("post_nope", &none, &catalog)
            .unwrap()
            .0,
        "grid"
    );
    assert!(resolve_section_style("masthead", &none, &catalog).is_none());

    // The collapsed `posts` type takes its arrangement straight from
    // section_style; an unset style falls back to grid.
    let mut posts = HashMap::new();
    posts.insert(
        "section_style".to_string(),
        toml::Value::String("editorial".into()),
    );
    let (pstyle, pslots) = resolve_section_style("posts", &posts, &catalog).unwrap();
    assert_eq!(pstyle, "editorial");
    assert!(!pslots.is_empty());
    assert_eq!(
        resolve_section_style("posts", &none, &catalog).unwrap().0,
        "grid"
    );

    // Threaded into the view: masthead keeps its bespoke banner (no style), a
    // post section carries style + slots so partials/section.html can render it.
    let sections = vec![
        Section {
            section_type: "masthead".into(),
            props: HashMap::new(),
        },
        Section {
            section_type: "post_lead".into(),
            props: HashMap::new(),
        },
    ];
    let views = allocate_posts_to_sections(&sections, Vec::new(), &catalog, &Default::default());
    assert_eq!(views[0].style, None);
    assert_eq!(views[1].style.as_deref(), Some("lead"));
    assert!(!views[1].slots.is_empty());
}

#[test]
fn many_posts_sections_each_get_their_style_and_share() {
    use crate::content::space::Section;
    // A page can stack several `posts` sections, each a different arrangement
    // with its own `limit`. They drain the post pool in order, so a later
    // section must still receive its share — the regression guard against a
    // collapse that starves everything after the first one or two sections.
    let catalog = build_section_catalog(&scaffold_themes_dir(), "vanilla-base");
    let posts_section = |style: &str, limit: i64| Section {
        section_type: "posts".into(),
        props: HashMap::from([
            (
                "section_style".to_string(),
                toml::Value::String(style.into()),
            ),
            ("limit".to_string(), toml::Value::Integer(limit)),
        ]),
    };
    let sections = vec![
        posts_section("lead", 3),
        posts_section("columns", 3),
        posts_section("masonry", 3),
        posts_section("list", 4),
        posts_section("grid", 4),
    ];
    let views = allocate_posts_to_sections(
        &sections,
        super::tests::make_posts(19),
        &catalog,
        &Default::default(),
    );

    assert_eq!(views.len(), 5);
    let expected: [(&str, usize); 5] = [
        ("lead", 3),
        ("columns", 3),
        ("masonry", 3),
        ("list", 4),
        ("grid", 4),
    ];
    for (view, (style, count)) in views.iter().zip(expected) {
        assert_eq!(view.style.as_deref(), Some(style), "section style");
        assert_eq!(view.posts.len(), count, "{style} post count");
        assert!(!view.slots.is_empty(), "{style} carries item slots");
    }
    // The last section (grid) gets the 17th..=20th posts, proving the
    // sequential drain reaches the tail rather than running dry early.
    assert_eq!(views[4].posts[0].title, "Post 13");
    assert_eq!(views[4].posts[3].title, "Post 16");
}

#[test]
fn child_theme_inherits_the_section_catalog() {
    // editorial inherits vanilla-base and declares no [sections.*] of its own.
    // Without resolving the inheritance chain its catalog would be empty, so
    // resolve_section_style would return None and every section on an editorial
    // space would render blank. The catalog must carry the inherited built-ins.
    let themes_dir = scaffold_themes_dir();
    let catalog = build_section_catalog(&themes_dir, "editorial");
    assert!(
        catalog.contains_key("grid") && catalog.contains_key("editorial"),
        "child theme 'editorial' must inherit vanilla-base's [sections.*]; got {:?}",
        catalog.keys().collect::<Vec<_>>(),
    );
    // ...and a post_<arr> section resolves a real style + slots on the child theme.
    let (style, slots) = resolve_section_style("post_lead", &HashMap::new(), &catalog).unwrap();
    assert_eq!(style, "lead");
    assert!(!slots.is_empty());
}

#[test]
fn resolve_hero_returns_style_mode_slots_for_known_key() {
    use crate::render::manifest::{HeroMode, HeroSpec};
    let mut catalog = std::collections::BTreeMap::new();
    catalog.insert(
        "focus".to_string(),
        HeroSpec {
            style: "focus".into(),
            mode: HeroMode::Focus,
            slots: vec![],
        },
    );
    catalog.insert(
        "carousel".to_string(),
        HeroSpec {
            style: "carousel".into(),
            mode: HeroMode::Carousel,
            slots: vec![],
        },
    );

    // Known key resolves directly.
    let (style, mode, _slots) = resolve_hero("focus", &catalog).unwrap();
    assert_eq!(style, "focus");
    assert_eq!(mode, "focus");

    // Unknown key falls back to first available (BTreeMap order: carousel < focus).
    let (fb_style, _fb_mode, _) = resolve_hero("nonexistent", &catalog).unwrap();
    assert_eq!(
        fb_style, "carousel",
        "unknown hero_style falls back to first catalog entry"
    );

    // Empty catalog returns None.
    let empty: std::collections::BTreeMap<String, HeroSpec> = Default::default();
    assert!(resolve_hero("focus", &empty).is_none());
}

#[test]
fn space_hero_section_carries_featured_items() {
    use crate::content::space::Section;
    use crate::render::manifest::{HeroMode, HeroSpec};
    let mut hero_catalog = BTreeMap::new();
    hero_catalog.insert(
        "focus".to_string(),
        HeroSpec {
            style: "focus".into(),
            mode: HeroMode::Focus,
            slots: vec![],
        },
    );
    let catalog = BTreeMap::new();
    let mut props = HashMap::new();
    props.insert(
        "hero_style".to_string(),
        toml::Value::String("focus".into()),
    );
    let sections = vec![Section {
        section_type: "hero".into(),
        props,
    }];
    let posts = vec![PostView {
        date_iso: "2026-01-01".into(),
        byline: String::new(),
        title: "P1".into(),
        date: "2026-01-01".into(),
        tags: vec!["t".into()],
        summary: "s".into(),
        slug: "p1".into(),
        body: String::new(),
        url: "/b/x/p1/".into(),
        sticky: false,
        visibility: crate::content::post_visibility::PostVisibility::Public,
        parent: String::new(),
        license: String::new(),
        license_name: String::new(),
        license_badge: String::new(),
        license_url: String::new(),
        cover: "/media/p1.jpg".into(),
        og_image: String::new(),
        read_time: 1,
        toc: vec![],
    }];
    let views = allocate_posts_to_sections(&sections, posts, &catalog, &hero_catalog);
    assert_eq!(views[0].items.len(), 1);
    assert_eq!(views[0].items[0].title, "P1");
    assert_eq!(views[0].mode.as_deref(), Some("focus"));
}

#[test]
fn space_index_dispatches_post_sections_through_section_html() {
    // A scaffold blog space renders its post collection via partials/section.html
    // (the `.section--<style>` hook), not a bespoke section_post_*.html.
    let graph = build_test_graph();
    let space = anime_space(&graph);
    let out = render_space_index(&scaffold_engine(), &graph, &scaffold_themes_dir(), space)
        .expect("render space index");
    assert!(
        out.contains("section section--"),
        "a post section must render the generic .section--<style> container",
    );
}

#[test]
fn directory_pages_request_default_scope() {
    let graph = build_test_graph();
    // The /blogs/ directory lists every blog space — it belongs to no single
    // space, so it stays on the site-wide default scope.
    let out = render_blogs_directory(&scaffold_engine(), &graph, &scaffold_themes_dir())
        .expect("render blogs directory");
    let link = token_link(&out);
    assert!(
        link.contains("scope=default"),
        "site-wide directory should request the default scope; got `{link}`"
    );
    assert!(
        out.contains(r#"data-scope="default""#),
        "<body> should carry the default scope"
    );
}

#[test]
fn build_card_catalog_returns_vanilla_base_entries() {
    // vanilla-base/theme.toml ships the named [cards.*] catalog; verify
    // build_card_catalog loads and returns every entry (incl. the goo custom).
    let themes_dir = scaffold_themes_dir();
    let catalog = build_card_catalog(&themes_dir, "vanilla-base");
    for key in ["chapter", "glass", "dominant", "minimal", "goo"] {
        assert!(
            catalog.contains_key(key),
            "vanilla-base catalog must contain '{key}'; keys present: {:?}",
            catalog.keys().collect::<Vec<_>>()
        );
    }
}

#[test]
fn editorial_section_built_in_renders_via_the_generic_partial() {
    use tera::Context;
    let themes_dir = scaffold_themes_dir();
    // The built-in is in the [sections.*] catalog and owns a CSS block.
    let spec = theme_section_spec(&themes_dir, "vanilla-base", "editorial")
        .expect("editorial section is in the catalog");
    assert_eq!(spec.style, "editorial");
    assert!(
        read_section_css(&themes_dir, "vanilla-base", "editorial").contains(".section--editorial"),
        "editorial owns a sakka-section CSS block keyed to .section--editorial",
    );
    // Render the ONE generic partial with the spec + a sample post — the proof
    // that the card model carries a real arrangement with no bespoke partial.
    let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"]).unwrap();
    let slots = serde_json::to_value(&spec.slots).unwrap();
    let mut ctx = Context::new();
    ctx.insert(
        "section",
        &serde_json::json!({
            "style": spec.style,
            "slots": slots,
            "posts": [{
                "url": "/b/blog/hello/", "cover": "/media/c.jpg", "title": "Hello World",
                "summary": "A first post.", "tags": ["rust", "web"], "date": "2026-06-17",
                "read_time": 3, "space_name": "Blog",
            }],
        }),
    );
    let html = engine
        .render("vanilla-base", "partials/section.html", &ctx)
        .unwrap();
    assert!(
        html.contains("section--editorial"),
        "container carries the style hook"
    );
    assert!(
        html.contains("class=\"section-item sakka-card"),
        "one item per post"
    );
    assert!(
        html.contains("Hello World") && html.contains("item-title"),
        "title slot"
    );
    assert!(
        html.contains("rust") && html.contains("item-eyebrow"),
        "first tag -> kicker"
    );
    assert!(
        html.contains("A first post.") && html.contains("item-desc"),
        "summary slot"
    );
    // The cover slot renders the post media. Tera's HTML autoescape leaves
    // `/` unescaped (only `< > & " '` are escaped), so the src keeps raw
    // slashes — same as card.html — assert the class + the filename.
    assert!(
        html.contains("item-media") && html.contains("c.jpg"),
        "cover media"
    );
}

#[test]
fn builtin_sections_round_trip_through_the_generic_partial() {
    use tera::Context;
    let themes_dir = scaffold_themes_dir();
    let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"]).unwrap();
    // Every built-in [sections.*] arrangement must be in the catalog, own a
    // `.section--<key>` CSS block, and surface the post fields through the ONE
    // generic partials/section.html — no bespoke section_post_*.html. This list
    // grows as arrangements migrate; a missing CSS block or catalog entry, or a
    // partial that drops a slot, fails here.
    for key in [
        "editorial",
        "grid",
        "list",
        "masonry",
        "columns",
        "hero",
        "lead",
    ] {
        let spec = theme_section_spec(&themes_dir, "vanilla-base", key)
            .unwrap_or_else(|| panic!("section '{key}' is in the catalog"));
        assert_eq!(spec.style, key, "{key}: spec.style is forced to the key");
        assert!(
            read_section_css(&themes_dir, "vanilla-base", key)
                .contains(&format!(".section--{key}")),
            "{key}: owns a sakka-section CSS block keyed to .section--{key}",
        );
        let mut ctx = Context::new();
        ctx.insert(
            "section",
            &serde_json::json!({
                "style": spec.style,
                "slots": serde_json::to_value(&spec.slots).unwrap(),
                "posts": [{
                    "url": "/b/blog/hello/", "cover": "/media/c.jpg", "title": "Hello World",
                    "summary": "A first post.", "tags": ["rust", "web"], "date": "2026-06-17",
                    "read_time": 3, "space_name": "Blog",
                }],
            }),
        );
        let html = engine
            .render("vanilla-base", "partials/section.html", &ctx)
            .unwrap();
        assert!(
            html.contains(&format!("section--{key}")),
            "{key}: container style hook"
        );
        assert!(
            html.contains("class=\"section-item sakka-card"),
            "{key}: one item per post"
        );
        assert!(
            html.contains("Hello World") && html.contains("item-title"),
            "{key}: title slot renders",
        );
    }
}

#[test]
fn theme_card_styles_lists_the_catalog_with_body_flags() {
    let styles: std::collections::HashMap<_, _> =
        theme_card_styles(&scaffold_themes_dir(), "vanilla-base")
            .into_iter()
            .collect();
    // The picker is offered every catalog key — no hardcoded list.
    for key in ["dominant", "glass", "chapter", "minimal", "goo"] {
        assert!(
            styles.contains_key(key),
            "card styles must include '{key}'; got {:?}",
            styles.keys().collect::<Vec<_>>()
        );
    }
    // `minimal` is text-only (no `visual` slot); the others render the face.
    assert_eq!(styles.get("minimal"), Some(&false), "minimal has no body");
    assert_eq!(
        styles.get("dominant"),
        Some(&true),
        "dominant renders the face"
    );
    assert_eq!(
        styles.get("chapter"),
        Some(&true),
        "chapter renders the face"
    );
}

#[test]
fn render_card_style_preview_emits_the_styled_card() {
    let html = render_card_style_preview(&scaffold_themes_dir(), "vanilla-base", "dominant")
        .expect("dominant preview renders");
    assert!(
        html.contains("space-card--dominant"),
        "preview carries the style class"
    );
    // The preview INLINES the theme's source CSS (no external /static link), so a
    // not-yet-built / just-edited theme still styles correctly. The class appears
    // both on the card element and in the inlined rules.
    assert!(
        !html.contains("<link"),
        "preview is self-contained (no static link)"
    );
    assert!(
        html.matches("space-card--dominant").count() > 1,
        "the inlined CSS rules are present alongside the card element",
    );
    assert!(
        html.contains("Sample Space"),
        "preview renders the sample card content"
    );
    // An unknown style errors rather than rendering a blank or wrong card.
    assert!(render_card_style_preview(&scaffold_themes_dir(), "vanilla-base", "nope").is_err());
}

#[test]
fn render_card_preview_adhoc_uses_given_spec_and_inlines_css() {
    use crate::render::manifest::{CardRegion, CardSlot, CardSource, CardSpec};
    // An ad-hoc spec the catalog does NOT contain (key "wip"), so the preview
    // can only render from the supplied spec — not a saved catalog entry.
    let spec = CardSpec {
        style: "ignored".to_string(),
        corners: false,
        divider: false,
        slots: vec![
            CardSlot {
                region: CardRegion::Title,
                source: CardSource::Name,
                effect: None,
            },
            CardSlot {
                region: CardRegion::Body,
                source: CardSource::Visual,
                effect: None,
            },
        ],
    };
    let distinctive = ".space-card--wip{outline:7px dashed #ff00aa}";
    let html = render_card_preview_adhoc(
        &scaffold_themes_dir(),
        "vanilla-base",
        "wip",
        &spec,
        distinctive,
    )
    .expect("ad-hoc preview renders");

    // The card root carries the live key, regardless of the spec's `style`.
    assert!(
        html.contains("space-card--wip"),
        "card root uses the live key, not spec.style"
    );
    assert!(
        !html.contains("space-card--ignored"),
        "spec.style is overridden by the key"
    );
    // The in-progress CSS is inlined verbatim so the live edit styles the card.
    assert!(
        html.contains(distinctive),
        "the given card CSS is inlined into the preview"
    );
    // The sample content + theme CSS are present (same self-contained page).
    assert!(
        html.contains("Sample Space"),
        "renders the sample card content"
    );
    assert!(
        !html.contains("<link"),
        "self-contained (no external static link)"
    );
    // The goo filter is present for the `custom`-style effect path.
    assert!(
        html.contains("id=\"sakka-goo\""),
        "the goo SVG filter is defined"
    );
}

#[test]
fn preview_neutralizes_style_close_breakout() {
    // CSS containing `</style>` must not close the inline <style> block and
    // break out into markup in the same-origin preview page. The `<` is
    // CSS-escaped so the HTML parser never sees `</style`.
    let evil = ".x{}</style><img src=x onerror=alert(1)>";
    let page = wrap_card_preview_page("x", "<div></div>", evil, "", "");
    assert!(
        !page.contains("</style><img"),
        "the breakout payload must be neutralized"
    );
    assert!(
        page.contains(r"\3c/style><img"),
        "the < is CSS-escaped (\\3c) so the tag can't close"
    );
    // A different case still neutralizes (the match is case-insensitive).
    let upper = wrap_card_preview_page("x", "", "</STYLE><b>", "", "");
    assert!(!upper.contains("</STYLE><b>"));
}

#[test]
fn render_section_preview_adhoc_uses_given_spec_and_inlines_css() {
    use crate::render::manifest::{CardRegion, PostSource, SectionSlot, SectionSpec};
    // An ad-hoc spec the catalog does NOT contain (key "wip-section"), so the
    // preview can only render from the supplied spec — not a saved catalog entry.
    let spec = SectionSpec {
        style: "ignored".to_string(),
        slots: vec![
            SectionSlot {
                region: CardRegion::Title,
                source: PostSource::Title,
                effect: None,
            },
            SectionSlot {
                region: CardRegion::Eyebrow,
                source: PostSource::Tags,
                effect: None,
            },
        ],
    };
    let distinctive = ".section--wip-section{outline:7px dashed #ff00aa}";
    let html = render_section_preview_adhoc(
        &scaffold_themes_dir(),
        "vanilla-base",
        "wip-section",
        &spec,
        distinctive,
    )
    .expect("ad-hoc section preview renders");

    // The section container carries the live key, regardless of spec.style.
    assert!(
        html.contains("section--wip-section"),
        "section container uses the live key, not spec.style; html: {}",
        &html[..html.len().min(500)]
    );
    assert!(
        !html.contains("section--ignored"),
        "spec.style is overridden by the key"
    );
    // The in-progress CSS is inlined so the live edit styles the section.
    assert!(
        html.contains(distinctive),
        "the given section CSS is inlined into the preview"
    );
    // Tera does not escape '/' in attribute values (only `< > & " '`);
    // assert the filename fragment rather than the raw URL string.
    let has_title = html.contains("Hello World") || html.contains("item-title");
    assert!(
        has_title,
        "renders a sample post title or its item-title slot"
    );
    // The preview is self-contained — no links to the static build output.
    assert!(
        !html.contains("<link"),
        "self-contained (no external static link)"
    );
    // The goo filter is defined for styles that use the goo effect.
    assert!(
        html.contains("id=\"sakka-goo\""),
        "the goo SVG filter is defined"
    );
}

#[test]
fn render_home_spaces_preview_emits_faithful_cards() {
    // The theme editor's home preview seeds its space cards from this — the
    // real home_spaces.html partial against sample data — so they are
    // byte-identical to production. The hand-written fixture that drifted
    // (using retired .space-card-header / .space-card-desc classes) is gone.
    let html = render_home_spaces_preview(&scaffold_themes_dir(), "vanilla-base")
        .expect("home-spaces preview renders");
    let def = theme_default_card_style(&scaffold_themes_dir(), "vanilla-base");
    assert!(
        html.contains("home-spaces"),
        "carries the real section wrapper"
    );
    assert!(
        html.contains(&format!("space-grid--{def}")),
        "grid uses the theme's default card style",
    );
    assert!(
        html.contains(&format!("space-card--{def}")),
        "cards render through the universal partial in the default style",
    );
    assert!(html.contains("card-body"), "universal card body present");
    assert!(
        html.contains("card-nameplate"),
        "no-cover sample shows the nameplate"
    );
    assert!(html.contains("Knowledge Base"), "sample spaces render");
    // The retired hand-fixture classes must never reappear.
    assert!(
        !html.contains("space-card-header"),
        "no retired header class"
    );
    assert!(!html.contains("space-card-desc"), "no retired desc class");
}

#[test]
fn theme_default_card_style_reads_image_style_validated() {
    // vanilla-base declares [components.cards] image_style = "dominant", a catalog key.
    assert_eq!(
        theme_default_card_style(&scaffold_themes_dir(), "vanilla-base"),
        "dominant"
    );
    // An unknown theme (no manifest) falls back to dominant.
    assert_eq!(
        theme_default_card_style(&scaffold_themes_dir(), "does-not-exist"),
        "dominant"
    );
}

#[test]
fn home_grid_card_style_is_catalog_driven() {
    let graph = build_test_graph();
    let render = |sections: &str| {
        render_home(&scaffold_engine(), &graph, &scaffold_themes_dir(), sections)
            .expect("home renders")
    };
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
    let render = |sections: &str| {
        render_home(&scaffold_engine(), &graph, &scaffold_themes_dir(), sections)
            .expect("home renders")
    };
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
    let render = |sections: &str| {
        render_home(&scaffold_engine(), &graph, &scaffold_themes_dir(), sections)
            .expect("home renders")
    };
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

// ── Posts section merge (recent_posts + featured_posts -> posts+source) ──
// These exercise `resolve_home_sections` directly (the Rust view-model
// layer this commit unifies) rather than the full `render_home` pipeline:
// `home.html` doesn't grow a "posts" branch until the next commit, so a
// "posts"-typed section renders nothing end-to-end until then. What's
// provable here — and what actually changed — is that the resolved VIEW
// (post selection, layout, title, section_type, and the new posts_source)
// is identical between a legacy-typed section and its "posts"+source
// equivalent.

fn resolve(graph: &ContentGraph, sections_json: &str) -> Vec<HomeSectionView> {
    let all_posts = all_public_posts(graph);
    let spaces_list = build_spaces_list(graph);
    resolve_home_sections(
        graph,
        sections_json,
        &scaffold_themes_dir(),
        "vanilla-base",
        &all_posts,
        &spaces_list,
    )
}

#[test]
fn posts_type_with_recent_source_resolves_like_recent_posts() {
    let graph = build_test_graph();
    let legacy = resolve(
        &graph,
        r#"[{"type":"recent_posts","count":1,"layout":"list","space":"anime"}]"#,
    );
    let merged = resolve(
        &graph,
        r#"[{"type":"posts","source":"recent","count":1,"layout":"list","space":"anime"}]"#,
    );

    assert_eq!(
        legacy[0].section_type, "recent_posts",
        "legacy sections keep emitting their legacy name"
    );
    assert_eq!(
        merged[0].section_type, "posts",
        "new sections emit posts verbatim"
    );

    // Same post selection (count+space filter) and layout for both.
    let urls = |v: &[HomeSectionView]| v[0].posts.iter().map(|p| p.url.clone()).collect::<Vec<_>>();
    assert_eq!(urls(&legacy), urls(&merged));
    assert!(
        !urls(&legacy).is_empty(),
        "the fixture space must actually match a post"
    );
    assert_eq!(legacy[0].layout, merged[0].layout);

    // Effective source is carried for the template to read.
    assert_eq!(legacy[0].posts_source.as_deref(), Some("recent"));
    assert_eq!(merged[0].posts_source.as_deref(), Some("recent"));
}

#[test]
fn posts_type_with_featured_source_resolves_like_featured_posts() {
    let graph = build_test_graph();
    let slug = "anime/dragonball/ep-001";
    let legacy = resolve(
        &graph,
        &format!(r#"[{{"type":"featured_posts","slugs":["{slug}"],"layout":"masonry"}}]"#),
    );
    let merged = resolve(
        &graph,
        &format!(
            r#"[{{"type":"posts","source":"featured","slugs":["{slug}"],"layout":"masonry"}}]"#
        ),
    );

    assert_eq!(legacy[0].section_type, "featured_posts");
    assert_eq!(merged[0].section_type, "posts");

    let urls = |v: &[HomeSectionView]| v[0].posts.iter().map(|p| p.url.clone()).collect::<Vec<_>>();
    assert_eq!(urls(&legacy), urls(&merged));
    assert_eq!(
        urls(&legacy).len(),
        1,
        "the fixture slug must resolve to exactly one post"
    );
    assert_eq!(legacy[0].layout, merged[0].layout);

    assert_eq!(legacy[0].posts_source.as_deref(), Some("featured"));
    assert_eq!(merged[0].posts_source.as_deref(), Some("featured"));
}

#[test]
fn posts_title_flows_for_both_sources_blank_is_none() {
    let graph = build_test_graph();

    // Blank/absent title -> None for both sources (the template falls
    // back to the per-source default heading — proved at the template
    // layer once home_posts.html exists).
    let recent_blank = resolve(&graph, r#"[{"type":"posts","source":"recent"}]"#);
    assert_eq!(recent_blank[0].title, None);
    let featured_blank = resolve(
        &graph,
        r#"[{"type":"posts","source":"featured","slugs":[]}]"#,
    );
    assert_eq!(featured_blank[0].title, None);

    // An explicit title overrides, for both sources — recent_posts used
    // to hardcode None regardless of a "title" key; it now reads it too.
    let recent_titled = resolve(
        &graph,
        r#"[{"type":"posts","source":"recent","title":"Custom Recent"}]"#,
    );
    assert_eq!(recent_titled[0].title.as_deref(), Some("Custom Recent"));
    let featured_titled = resolve(
        &graph,
        r#"[{"type":"posts","source":"featured","slugs":[],"title":"Custom Featured"}]"#,
    );
    assert_eq!(featured_titled[0].title.as_deref(), Some("Custom Featured"));

    // The legacy recent_posts name also picks up title flowing now
    // (previously hardcoded None regardless of a "title" key).
    let legacy_recent_titled = resolve(
        &graph,
        r#"[{"type":"recent_posts","title":"Legacy Custom"}]"#,
    );
    assert_eq!(
        legacy_recent_titled[0].title.as_deref(),
        Some("Legacy Custom")
    );
}

#[test]
fn posts_type_with_unknown_source_clamps_to_recent() {
    // Mirrors resolve_home_layout's clamp-unknown-to-a-safe-default
    // philosophy: a garbage or missing `source` on a "posts" section
    // must not panic or drop the section — it renders as "recent" (the
    // field's own declared default in the editor schema).
    let graph = build_test_graph();
    let garbage = resolve(&graph, r#"[{"type":"posts","source":"bogus","count":1}]"#);
    assert_eq!(garbage[0].posts_source.as_deref(), Some("recent"));
    assert!(
        !garbage[0].posts.is_empty(),
        "clamped to recent selection, not dropped"
    );

    let missing = resolve(&graph, r#"[{"type":"posts","count":1}]"#);
    assert_eq!(missing[0].posts_source.as_deref(), Some("recent"));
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
    let render = |sections: &str| {
        render_home(&scaffold_engine(), &graph, &scaffold_themes_dir(), sections)
            .expect("home renders")
    };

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
fn builtin_card_styles_are_marker_wrapped() {
    use crate::render::card_blocks::extract_block;
    let toml =
        std::fs::read_to_string(scaffold_themes_dir().join("vanilla-base/theme.toml")).unwrap();
    // The blocks live in the files style.css imports; read it as published.
    let static_dir = scaffold_themes_dir().join("vanilla-base/static");
    let css = crate::render::theme_css::read_bundled_theme_css(
        &static_dir,
        std::slice::from_ref(&static_dir),
    )
    .unwrap();
    for key in ["dominant", "glass", "chapter", "minimal", "goo"] {
        let topen = format!("# >>> sakka-card:{key}");
        let tclose = format!("# <<< sakka-card:{key}");
        assert!(
            extract_block(&toml, &topen, &tclose).is_some(),
            "{key} toml block"
        );
        let copen = format!("/* >>> sakka-card:{key} */");
        let cclose = format!("/* <<< sakka-card:{key} */");
        let block = extract_block(&css, &copen, &cclose).unwrap_or_default();
        assert!(
            block.contains(&format!(".space-card--{key}")),
            "{key} css block"
        );
    }
}

#[test]
fn read_card_css_returns_the_marker_block() {
    let css = read_card_css(&scaffold_themes_dir(), "vanilla-base", "chapter");
    assert!(css.contains(".space-card--chapter"));
    assert!(read_card_css(&scaffold_themes_dir(), "vanilla-base", "nope").is_empty());
}

#[test]
fn hero_catalog_resolves_across_inheritance() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base");
    std::fs::create_dir_all(base.join("static")).unwrap();
    std::fs::write(
        base.join("theme.toml"),
        "name=\"base\"\n[heroes.focus]\nstyle=\"focus\"\nmode=\"focus\"\n[hero_decorators.rune]\nstyle=\"rune\"\naccepts_image=true\n"
    ).unwrap();
    std::fs::write(
        base.join("static/style.css"),
        "/* >>> sakka-hero:focus */\n.hero--focus{display:grid}\n/* <<< sakka-hero:focus */\n",
    )
    .unwrap();
    let child = dir.path().join("child");
    std::fs::create_dir_all(&child).unwrap();
    std::fs::write(
        child.join("theme.toml"),
        "name=\"child\"\ninherits=\"base\"\n",
    )
    .unwrap();

    let heroes = build_hero_catalog(dir.path(), "child");
    assert!(heroes.contains_key("focus"), "child inherits base hero");
    let decos = build_hero_decorator_catalog(dir.path(), "child");
    assert!(decos["rune"].accepts_image);
    assert!(read_hero_css(dir.path(), "base", "focus").contains(".hero--focus"));
}

#[test]
fn hero_partial_focus_mode_renders_expected_structure() {
    use tera::Context;
    // Verify partials/hero.html is syntactically valid Tera and renders the
    // expected structural markers for focus mode (focus lead + marquee sidebar).
    let themes_dir = scaffold_themes_dir();
    let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"])
        .expect("load vanilla-base scaffold theme");
    let mut ctx = Context::new();
    ctx.insert(
        "section",
        &serde_json::json!({
            "section_type": "hero",
            "style": "focus",
            "mode": "focus",
            "slots": [],
            "items": [
                {
                    "link": "/b/tales/post-one/",
                    "cover": "/media/cover1.jpg",
                    "title": "First Post Title",
                    "summary": "Summary of the first post.",
                    "kicker": "fiction",
                    "date": "2026-06-01",
                },
                {
                    "link": "/b/tales/post-two/",
                    "cover": "/media/cover2.jpg",
                    "title": "Second Post Title",
                    "summary": "Summary of the second post.",
                    "kicker": "fantasy",
                    "date": "2026-06-05",
                },
                {
                    "link": "/b/tales/post-three/",
                    "cover": "/media/cover3.jpg",
                    "title": "Third Post Title",
                    "summary": "Summary of the third post.",
                    "kicker": "sci-fi",
                    "date": "2026-06-10",
                },
            ],
            "props": {
                "decorator": "rune",
            },
        }),
    );
    ctx.insert(
        "space",
        &serde_json::json!({
            "name": "The Rune Tales",
            "base_path": "/b/tales",
            "description": "Stories from the rune world.",
        }),
    );
    ctx.insert(
        "categories",
        &serde_json::json!([
            { "slug": "fiction", "name": "Fiction" },
            { "slug": "essays", "name": "Essays" },
        ]),
    );
    ctx.insert("site", &serde_json::json!({ "base_url": "" }));

    let html = engine
        .render("vanilla-base", "partials/hero.html", &ctx)
        .expect("hero partial renders without template error");

    // Outer decorator frame with the correct variant class.
    assert!(
        html.contains("hero-deco--rune"),
        "decorator class rendered; html snippet: {}",
        &html[..html.len().min(600)]
    );
    // Inner hero variant class.
    assert!(html.contains("hero--focus"), "hero style class rendered");
    // Focus mode sidebar: the marquee index element.
    assert!(
        html.contains("np-index"),
        "np-index sidebar rendered in focus mode"
    );
    // Focus lead article.
    assert!(html.contains("focus-lead"), "focus-lead article rendered");
    // No carousel markup in focus mode.
    assert!(
        !html.contains("sakka-carousel"),
        "carousel must not appear in focus mode"
    );
}

#[test]
fn hero_partial_carousel_mode_renders_expected_structure() {
    use tera::Context;
    // Verify partials/hero.html carousel mode renders carousel-slide elements.
    let themes_dir = scaffold_themes_dir();
    let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"])
        .expect("load vanilla-base scaffold theme");
    let mut ctx = Context::new();
    ctx.insert(
        "section",
        &serde_json::json!({
            "section_type": "hero",
            "style": "carousel",
            "mode": "carousel",
            "slots": [],
            "items": [
                {
                    "link": "/b/blog/slide-one/",
                    "cover": "/media/slide1.jpg",
                    "title": "Slide One",
                    "summary": "First slide summary.",
                    "kicker": "news",
                    "date": "2026-06-01",
                },
                {
                    "link": "/b/blog/slide-two/",
                    "cover": "/media/slide2.jpg",
                    "title": "Slide Two",
                    "summary": "Second slide summary.",
                    "kicker": "tech",
                    "date": "2026-06-02",
                },
            ],
            "props": {},
        }),
    );
    ctx.insert(
        "space",
        &serde_json::json!({
            "name": "Sample Blog",
            "base_path": "/b/blog",
            "description": "A sample blog.",
        }),
    );
    ctx.insert(
        "categories",
        &serde_json::json!([
            { "slug": "news", "name": "News" },
        ]),
    );
    ctx.insert("site", &serde_json::json!({ "base_url": "" }));

    let html = engine
        .render("vanilla-base", "partials/hero.html", &ctx)
        .expect("hero partial carousel renders without template error");

    // Carousel mode: the sakka-carousel hook and slide elements.
    assert!(
        html.contains("sakka-carousel"),
        "sakka-carousel class rendered"
    );
    assert!(
        html.contains("carousel-slide"),
        "carousel-slide articles rendered"
    );
    // No focus-mode sidebar in carousel mode.
    assert!(
        !html.contains("np-index"),
        "np-index must not appear in carousel mode"
    );
}

#[test]
fn hero_catalog_presence_and_css_blocks_in_vanilla_base() {
    // RED phase: fails until [heroes.focus], [heroes.carousel], [hero_decorators.rune]
    // are added to theme.toml and their CSS marker blocks are added to style.css.
    let dir = scaffold_themes_dir();

    // Catalog: focus + carousel hero styles are present with correct mode strings.
    let hero_styles: std::collections::HashMap<_, _> = theme_hero_styles(&dir, "vanilla-base")
        .into_iter()
        .collect();
    assert!(
        hero_styles.contains_key("focus"),
        "vanilla-base must declare [heroes.focus]; keys: {:?}",
        hero_styles.keys().collect::<Vec<_>>()
    );
    assert_eq!(
        hero_styles.get("focus").map(String::as_str),
        Some("focus"),
        "focus mode must be \"focus\"",
    );
    assert!(
        hero_styles.contains_key("carousel"),
        "vanilla-base must declare [heroes.carousel]",
    );
    assert_eq!(
        hero_styles.get("carousel").map(String::as_str),
        Some("carousel"),
        "carousel mode must be \"carousel\"",
    );

    // Catalog: rune decorator with accepts_image = true.
    let decos: std::collections::HashMap<_, _> = theme_hero_decorators(&dir, "vanilla-base")
        .into_iter()
        .collect();
    assert!(
        decos.contains_key("rune"),
        "vanilla-base must declare [hero_decorators.rune]; keys: {:?}",
        decos.keys().collect::<Vec<_>>()
    );
    assert_eq!(
        decos.get("rune").copied(),
        Some(true),
        "rune decorator must have accepts_image = true",
    );

    // CSS blocks: focus block is non-empty and contains .hero--focus.
    let focus_css = read_hero_css(&dir, "vanilla-base", "focus");
    assert!(
        !focus_css.is_empty(),
        "sakka-hero:focus CSS block must not be empty",
    );
    assert!(
        focus_css.contains(".hero--focus"),
        "sakka-hero:focus block must contain .hero--focus",
    );

    // CSS blocks: rune deco block is non-empty and contains .hero-deco--rune.
    let rune_css = read_hero_deco_css(&dir, "vanilla-base", "rune");
    assert!(
        !rune_css.is_empty(),
        "sakka-hero-deco:rune CSS block must not be empty",
    );
    assert!(
        rune_css.contains(".hero-deco--rune"),
        "sakka-hero-deco:rune block must contain .hero-deco--rune",
    );
}

#[test]
fn render_home_renders_catalog_hero_for_spaces_source() {
    // Wires the catalog-driven hero arm: resolve_home_sections now calls
    // resolve_hero + home_hero_feed (no longer dead_code) and the home
    // includes partials/hero.html (not the retired home_hero.html).
    let graph = build_test_graph();
    let sections =
        r#"[{"type":"hero","hero_style":"focus","decorator":"rune","source":"spaces","limit":5}]"#;
    let html = render_home(&scaffold_engine(), &graph, &scaffold_themes_dir(), sections)
        .expect("home renders with catalog hero");
    assert!(
        html.contains("hero-stage"),
        "home must render the catalog hero shell"
    );
    assert!(
        html.contains("hero--focus"),
        "focus hero style hook present"
    );
}

#[test]
fn hero_style_preview_renders_sample() {
    let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    // Skip if scaffold path differs in CI; the assertion is structural.
    if !themes.join("vanilla-base/theme.toml").exists() {
        return;
    }
    let html = render_hero_style_preview(&themes, "vanilla-base", "focus").unwrap();
    assert!(html.contains("hero--focus"));
}

#[test]
fn hero_decorator_preview_renders_sample() {
    let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    // Skip if scaffold path differs in CI; the assertion is structural.
    if !themes.join("vanilla-base/theme.toml").exists() {
        return;
    }
    let html = render_hero_decorator_preview(&themes, "vanilla-base", "rune").unwrap();
    assert!(html.contains("hero-deco--rune"));
}

#[test]
fn render_hero_fragment_uses_real_partial_with_section_props() {
    let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    // Skip if scaffold path differs in CI; the assertion is structural.
    if !themes.join("vanilla-base/theme.toml").exists() {
        return;
    }
    let props = serde_json::json!({
        "hero_style": "focus", "decorator": "rune", "top_bar": true,
        "sidebar_bg": "solid", "mascot_size": "lg",
    });
    let html = render_hero_fragment(&themes, "vanilla-base", &props).unwrap();
    assert!(html.contains("hero-stage"), "renders the real hero partial");
    assert!(html.contains("hero--focus"));
    assert!(
        html.contains("hero-deco--rune"),
        "carries the section's decorator"
    );
    assert!(
        !html.contains("<!DOCTYPE"),
        "fragment only — no page wrapper"
    );
}

/// The mascot src renders as `/media/{hero_image}`, so the stored value is
/// the media-relative path — and a legacy "media/…"-prefixed value (the old
/// hand-typed placeholder suggested it; the first media-picker wiring stored
/// it) must normalize to the same src instead of the 404ing
/// `/media/media/…` double prefix that made mascots invisibly break.
/// `hero_image` is normalized server-side (`normalize_media_src`) and the
/// template renders it through a single `{{ img }}` interpolation. Tera's
/// autoescape leaves `/` unescaped (only `< > & " '` are escaped), so the
/// resolved src keeps raw slashes — same as `item.cover` and the
/// card-visual `src` elsewhere in this file.
#[test]
fn hero_mascot_src_tolerates_media_prefixed_values() {
    let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    if !themes.join("vanilla-base/theme.toml").exists() {
        return;
    }
    for stored in ["test-mascot.png", "media/test-mascot.png"] {
        let props = serde_json::json!({
            "hero_style": "focus", "decorator": "rune", "hero_image": stored,
        });
        let html = render_hero_fragment(&themes, "vanilla-base", &props).unwrap();
        assert!(
            html.contains("/media/test-mascot.png"),
            "stored {stored:?} must render the media-relative src (Tera-escaped); got: {}",
            html.split("mascot-photo")
                .nth(1)
                .map(|s| &s[..s.len().min(120)])
                .unwrap_or("<no mascot>"),
        );
        assert!(
            !html.contains("media/media"),
            "stored {stored:?} must not double the /media prefix"
        );
    }
}

/// `hero_image` values can also be absolute URLs: an S3/CDN-backed media
/// library returns `{backend_base_url}/{filename}`, e.g.
/// `https://cdn.example.com/x.png` (see `config::backend_base_url_s3`).
/// `normalize_media_src` must pass an absolute URL or an already-rooted
/// path through unchanged, and only prefix `/media/` onto a bare local
/// filename — otherwise a CDN-backed mascot renders
/// `src="/media/https://cdn.example.com/x.png"` and 404s.
#[test]
fn hero_mascot_src_passes_through_absolute_and_rooted_urls() {
    let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    if !themes.join("vanilla-base/theme.toml").exists() {
        return;
    }
    let render_src = |hero_image: &str| {
        let props = serde_json::json!({
            "hero_style": "focus", "decorator": "rune", "hero_image": hero_image,
        });
        render_hero_fragment(&themes, "vanilla-base", &props).unwrap()
    };

    // An S3/CDN absolute URL passes through unchanged — no /media/ prefix.
    let html = render_src("https://cdn.example.com/x.png");
    assert!(
        html.contains("src=\"https://cdn.example.com/x.png\""),
        "absolute URL must render verbatim (Tera-escaped), no /media/ prefix; got: {}",
        html.split("mascot-photo")
            .nth(1)
            .map(|s| &s[..s.len().min(160)])
            .unwrap_or("<no mascot>"),
    );
    assert!(
        !html.contains("media/https"),
        "must not prefix /media/ onto an absolute URL"
    );

    // A bare local filename still gets the /media/ prefix.
    let html = render_src("mascot.png");
    assert!(
        html.contains("src=\"/media/mascot.png\""),
        "bare filename must still resolve to /media/mascot.png; got: {}",
        html.split("mascot-photo")
            .nth(1)
            .map(|s| &s[..s.len().min(160)])
            .unwrap_or("<no mascot>"),
    );

    // An already-rooted path passes through unchanged too.
    let html = render_src("/custom/x.png");
    assert!(
        html.contains("src=\"/custom/x.png\""),
        "rooted path must pass through unchanged; got: {}",
        html.split("mascot-photo")
            .nth(1)
            .map(|s| &s[..s.len().min(160)])
            .unwrap_or("<no mascot>"),
    );
}

#[test]
fn render_home_preview_reflects_card_style_chrome_and_mode() {
    let dir = scaffold_themes_dir();
    let graph = build_test_graph();
    let engine =
        TemplateEngine::load(&dir, &["vanilla-base"]).expect("load vanilla-base scaffold theme");

    // Use the correct JSON key ("type") that resolve_home_sections expects.
    let sections = r#"[{"type":"spaces","card_style":"minimal"}]"#;
    let chrome = PreviewChrome {
        footer_text: "MY FOOTER".into(),
        show_title: true,
        ..Default::default()
    };

    let html = render_home_preview(&engine, &graph, &dir, sections, &chrome, "dark").unwrap();

    assert!(
        html.contains("space-card--minimal"),
        "spaces section must render the chosen card_style"
    );
    assert!(
        html.contains("MY FOOTER"),
        "footer must reflect the unsaved chrome, not saved settings"
    );
    assert!(
        html.contains(r#"setAttribute('data-theme',"dark")"#)
            || html.contains(r#"data-theme="dark""#),
        "mode must be forced to dark"
    );
}

/// A minimal site-only graph (no spaces/content — irrelevant to `<html>`
/// attribute emission) with a chosen `admin_bar_style` override. Isolates
/// the test from `build_test_graph()`'s fixture, which always leaves the
/// setting unset.
fn graph_with_admin_bar_style(style: Option<&str>) -> ContentGraph {
    use crate::config::SiteConfig;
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
        admin_bar_style: style.map(str::to_string),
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
    ContentGraph::load(
        std::path::Path::new("__no_such_admin_bar_fixture_dir__"),
        config,
        false,
        None,
    )
    .expect("load site-only graph")
}

/// The stored instance setting becomes the reader bar's default via a
/// `<html data-admin-bar>` attribute — `site.admin_bar_style` was already
/// stored and editable but nothing rendered it, so it had no effect.
#[test]
fn admin_bar_style_setting_becomes_the_html_data_attribute() {
    let graph = graph_with_admin_bar_style(Some("strip"));
    let out = render_page(&scaffold_engine(), &graph, "Test Page", "html", "<p>hi</p>")
        .expect("render page");
    assert!(
        out.contains(r#"data-admin-bar="strip""#),
        "<html> should carry the instance admin-bar-style default when the setting is 'strip'; got: {}",
        out.lines()
            .find(|l| l.contains("<html"))
            .unwrap_or("<no <html> line>"),
    );
}

/// An unset instance setting must render an empty attribute — never the
/// literal "None", never a silently baked-in mode. reader.js's own
/// hardcoded 'floating' fallback (not the template) owns that default.
#[test]
fn admin_bar_style_unset_yields_empty_html_data_attribute() {
    let graph = graph_with_admin_bar_style(None);
    let out = render_page(&scaffold_engine(), &graph, "Test Page", "html", "<p>hi</p>")
        .expect("render page");
    assert!(
        out.contains("data-admin-bar=\"\">"),
        "unset admin_bar_style must render an empty attribute; got: {}",
        out.lines()
            .find(|l| l.contains("<html"))
            .unwrap_or("<no <html> line>"),
    );
}
