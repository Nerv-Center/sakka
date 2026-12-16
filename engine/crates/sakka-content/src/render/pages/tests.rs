//! Page rendering regression tests.
use super::*;

#[test]
fn license_meta_known_slugs() {
    let (name, badge, url) = license_meta("CC-BY-4.0");
    assert_eq!(name, "CC BY 4.0");
    assert_eq!(badge, "by.svg");
    assert!(url.contains("creativecommons.org"));

    let (name, badge, url) = license_meta("CC0-1.0");
    assert_eq!(name, "CC0 1.0");
    assert_eq!(badge, "cc-zero.svg");
    assert!(url.contains("publicdomain"));

    let (name, badge, url) = license_meta("GFDL-1.3");
    assert_eq!(name, "GFDL 1.3");
    assert_eq!(badge, "gfdl.svg");
    assert!(url.contains("gnu.org"));
}

#[test]
fn license_meta_unknown_returns_empty() {
    let (name, badge, url) = license_meta("MIT");
    assert_eq!(name, "");
    assert_eq!(badge, "");
    assert_eq!(url, "");
}

#[test]
fn license_meta_all_rights_reserved_returns_empty() {
    let (name, badge, url) = license_meta("All Rights Reserved");
    assert_eq!(name, "");
    assert_eq!(badge, "");
    assert_eq!(url, "");
}

#[test]
fn read_time_empty() {
    assert_eq!(read_time(""), 0);
}

#[test]
fn read_time_short_post() {
    // 50 words → 1 min
    let html = "word ".repeat(50);
    assert_eq!(read_time(&html), 1);
}

#[test]
fn read_time_long_post() {
    // 600 words → 3 min
    let html = "word ".repeat(600);
    assert_eq!(read_time(&html), 3);
}

#[test]
fn read_time_strips_html_tags() {
    let html = "<p>one <strong>two</strong> three</p>";
    assert_eq!(read_time(html), 1);
}

#[test]
fn slugify_basic() {
    assert_eq!(slugify("Hello World"), "hello-world");
}

#[test]
fn slugify_special_chars() {
    assert_eq!(slugify("What's up? (Yes!)"), "what-s-up-yes");
}

#[test]
fn extract_toc_no_headings() {
    let (html, toc) = extract_toc("<p>No headings here</p>");
    assert_eq!(html, "<p>No headings here</p>");
    assert!(toc.is_empty());
}

#[test]
fn extract_toc_injects_ids() {
    let (html, toc) = extract_toc("<h2>Introduction</h2><p>text</p><h3>Details</h3>");
    assert!(html.contains(r#"<h2 id="introduction">"#));
    assert!(html.contains(r#"<h3 id="details">"#));
    assert_eq!(toc.len(), 2);
    assert_eq!(toc[0].level, 2);
    assert_eq!(toc[0].text, "Introduction");
    assert_eq!(toc[1].level, 3);
    assert_eq!(toc[1].text, "Details");
}

#[test]
fn extract_toc_deduplicates_ids() {
    let (html, toc) = extract_toc("<h2>Intro</h2><h2>Intro</h2>");
    assert!(html.contains(r#"id="intro""#));
    assert!(html.contains(r#"id="intro-1""#));
    assert_eq!(toc.len(), 2);
    assert_eq!(toc[0].id, "intro");
    assert_eq!(toc[1].id, "intro-1");
}

#[test]
fn extract_toc_strips_inner_tags() {
    let (_, toc) = extract_toc("<h2>Hello <code>world</code></h2>");
    assert_eq!(toc[0].text, "Hello world");
}

fn dummy_post(title: &str) -> PostView {
    PostView {
        date_iso: String::new(),
        byline: String::new(),
        title: title.to_string(),
        date: String::new(),
        tags: Vec::new(),
        summary: String::new(),
        slug: String::new(),
        body: String::new(),
        url: String::new(),
        sticky: false,
        visibility: crate::content::post_visibility::PostVisibility::Public,
        parent: String::new(),
        license: String::new(),
        license_name: String::new(),
        license_badge: String::new(),
        license_url: String::new(),
        cover: String::new(),
        og_image: String::new(),
        read_time: 0,
        toc: Vec::new(),
    }
}

pub(super) fn make_posts(n: usize) -> Vec<PostView> {
    (0..n).map(|i| dummy_post(&format!("Post {}", i))).collect()
}

#[test]
fn allocate_cards_gets_all_posts() {
    use crate::content::space::expand_preset;
    let sections = expand_preset("cards");
    let views = allocate_posts_to_sections(
        &sections,
        make_posts(10),
        &Default::default(),
        &Default::default(),
    );
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].section_type, "posts");
    assert_eq!(views[0].posts.len(), 10);
}

#[test]
fn allocate_magazine_splits_hero_and_grid() {
    use crate::content::space::expand_preset;
    let sections = expand_preset("magazine");
    let views = allocate_posts_to_sections(
        &sections,
        make_posts(10),
        &Default::default(),
        &Default::default(),
    );
    assert_eq!(views.len(), 2);
    assert_eq!(views[0].section_type, "posts"); // hero style, limit 4
    assert_eq!(views[0].posts.len(), 4);
    assert_eq!(views[1].section_type, "posts"); // grid style, the rest
    assert_eq!(views[1].posts.len(), 6);
}

#[test]
fn allocate_broadsheet_three_sections() {
    use crate::content::space::expand_preset;
    let sections = expand_preset("broadsheet");
    let views = allocate_posts_to_sections(
        &sections,
        make_posts(12),
        &Default::default(),
        &Default::default(),
    );
    assert_eq!(views.len(), 3);
    assert_eq!(views[0].section_type, "masthead");
    assert_eq!(views[0].posts.len(), 0);
    assert_eq!(views[1].section_type, "posts"); // lead style, limit 5
    assert_eq!(views[1].posts.len(), 5);
    assert_eq!(views[2].section_type, "posts"); // columns style, the rest
    assert_eq!(views[2].posts.len(), 7);
}

#[test]
fn allocate_fewer_posts_than_demand() {
    use crate::content::space::expand_preset;
    let sections = expand_preset("magazine");
    let views = allocate_posts_to_sections(
        &sections,
        make_posts(2),
        &Default::default(),
        &Default::default(),
    );
    // Hero wants 4 but only 2 available
    assert_eq!(views[0].posts.len(), 2);
    // Grid gets nothing
    assert_eq!(views[1].posts.len(), 0);
}

#[test]
fn allocate_empty_posts() {
    use crate::content::space::expand_preset;
    let sections = expand_preset("broadsheet");
    let views = allocate_posts_to_sections(
        &sections,
        Vec::new(),
        &Default::default(),
        &Default::default(),
    );
    assert_eq!(views[0].posts.len(), 0);
    assert_eq!(views[1].posts.len(), 0);
    assert_eq!(views[2].posts.len(), 0);
}

#[test]
fn allocate_preserves_post_order() {
    use crate::content::space::expand_preset;
    let sections = expand_preset("magazine");
    let posts = make_posts(8);
    let views =
        allocate_posts_to_sections(&sections, posts, &Default::default(), &Default::default());
    // Hero gets first 4, grid gets next 4
    assert_eq!(views[0].posts[0].title, "Post 0");
    assert_eq!(views[0].posts[3].title, "Post 3");
    assert_eq!(views[1].posts[0].title, "Post 4");
    assert_eq!(views[1].posts[3].title, "Post 7");
}

#[test]
fn month_label_valid_date() {
    assert_eq!(month_label("2026-03-10"), "March 2026");
    assert_eq!(month_label("2025-01-01"), "January 2025");
    assert_eq!(month_label("2024-12-31"), "December 2024");
}

#[test]
fn month_label_invalid_falls_back() {
    assert_eq!(month_label("not-a-date"), "not-a-date");
    assert_eq!(month_label(""), "");
}

#[test]
fn group_notes_by_month_groups_correctly() {
    let notes = vec![
        make_note("A", "2026-03-15"),
        make_note("B", "2026-03-10"),
        make_note("C", "2026-02-20"),
        make_note("D", "2026-02-01"),
        make_note("E", "2026-01-05"),
    ];
    let groups = group_notes_by_month(notes);
    assert_eq!(groups.len(), 3);
    assert_eq!(groups[0].label, "March 2026");
    assert_eq!(groups[0].notes.len(), 2);
    assert_eq!(groups[1].label, "February 2026");
    assert_eq!(groups[1].notes.len(), 2);
    assert_eq!(groups[2].label, "January 2026");
    assert_eq!(groups[2].notes.len(), 1);
}

#[test]
fn group_notes_by_month_single_group() {
    let notes = vec![make_note("A", "2026-03-15"), make_note("B", "2026-03-01")];
    let groups = group_notes_by_month(notes);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].notes.len(), 2);
}

#[test]
fn group_notes_by_month_empty() {
    let groups = group_notes_by_month(vec![]);
    assert!(groups.is_empty());
}

fn make_note(title: &str, date: &str) -> NoteView {
    NoteView {
        title: title.to_string(),
        date: date.to_string(),
        tags: vec![],
        summary: String::new(),
        url: String::new(),
        backlinks: vec![],
        backlink_count: 0,
    }
}

// ── Block renderer security regression tests ─────────────────────

// Regression: escape_attr must escape quotes to prevent attribute breakout.
// Previously used ammonia::clean which does NOT escape attribute contexts.
#[test]
fn regression_escape_attr_prevents_attribute_injection() {
    let malicious = r#"" onclick="alert(1)"#;
    let escaped = escape_attr(malicious);
    assert!(!escaped.contains('"'), "double quotes must be escaped");
    assert!(escaped.contains("&quot;"));
}

#[test]
fn regression_escape_attr_handles_all_special_chars() {
    assert_eq!(escape_attr("<script>"), "&lt;script&gt;");
    assert_eq!(escape_attr("a&b"), "a&amp;b");
    assert_eq!(escape_attr("it's"), "it&#x27;s");
    assert_eq!(escape_attr("normal text"), "normal text");
}

// Regression: width in image block must reject CSS injection.
// Previously passed through ammonia which doesn't sanitize CSS values.
#[test]
fn regression_sanitize_css_dimension_rejects_injection() {
    // Valid values pass through
    assert_eq!(sanitize_css_dimension("100px"), "100px");
    assert_eq!(sanitize_css_dimension("50%"), "50%");
    assert_eq!(sanitize_css_dimension("auto"), "auto");
    assert_eq!(sanitize_css_dimension("10.5rem"), "10.5rem");

    // Injection attempts are rejected (returns empty)
    assert_eq!(sanitize_css_dimension(r#"100px" onload="alert(1)"#), "");
    assert_eq!(sanitize_css_dimension("100px; background: red"), "");
    assert_eq!(sanitize_css_dimension("expression(alert(1))"), "");
}

// Regression: render_block_image uses escape_attr for src/alt, not ammonia.
// The attack: a " in the value breaks out of the attribute, allowing
// injection of new attributes like onload=. After escaping, " becomes
// &quot; which the browser treats as literal text inside the attribute.
#[test]
fn regression_image_block_escapes_attributes() {
    let block = serde_json::json!({
        "type": "image",
        "src": "photo\"onload=alert(1).jpg",
        "alt": "desc\"onclick=alert(2)",
        "caption": "",
    });
    let mut html = String::new();
    render_block_image(&mut html, &block);
    // The raw " must be escaped to &quot; so the attribute doesn't break out
    assert!(html.contains("&quot;"), "quotes must be entity-escaped");
    // The attribute value must be fully enclosed in quotes — no unquoted onload
    // after the src attribute. Count quote pairs to verify structure.
    assert!(
        html.contains(r#"src="/media/photo&quot;onload=alert(1).jpg""#),
        "src must contain escaped quote, not a real attribute break"
    );
    assert!(
        html.contains(r#"alt="desc&quot;onclick=alert(2)""#),
        "alt must contain escaped quote"
    );
}

#[test]
fn image_block_without_alt_renders_placeholder() {
    let blocks = serde_json::json!([{"type":"image","src":"photo.jpg"}]);
    let html = render_blocks(&blocks.to_string());
    assert!(
        html.contains(&format!(
            "alt=\"{}\"",
            crate::render::library_media::LIBRARY_ALT
        )) || html.contains("alt=\"&#xE000;library-alt&#xE000;\""),
        "library alt placeholder missing: {html}"
    );
}

#[test]
fn decorative_image_block_renders_empty_alt() {
    let blocks = serde_json::json!([{
        "type":"image",
        "src":"photo.jpg",
        "alt":"x",
        "alt_decorative":true
    }]);
    let html = render_blocks(&blocks.to_string());
    assert!(html.contains(r#"alt=""#), "{html}");
}

// Regression: render_block_links uses escape_attr for href, not ammonia.
#[test]
fn regression_links_block_escapes_href() {
    let block = serde_json::json!({
        "type": "links",
        "items": [{ "label": "Click", "url": "https://evil.com\" onclick=\"alert(1)", "icon": "" }]
    });
    let mut html = String::new();
    render_block_links(&mut html, &block);
    // The " in the URL must be escaped so the href attribute doesn't break.
    // The escaped href value should be fully contained within quotes.
    assert!(
        html.contains("&quot;"),
        "quotes must be entity-escaped in href"
    );
    assert!(
        html.contains(r#"href="https://evil.com&quot; onclick=&quot;alert(1)"#),
        "href must contain escaped quotes, not break into a real onclick attribute"
    );
}

#[test]
fn space_view_serializes_theme() {
    let view = SpaceView {
        name: "Kernel".into(),
        slug: "kernel".into(),
        base_path: "/b/kernel".into(),
        description: String::new(),
        post_count: 0,
        space_type: "blog".into(),
        latest_post: None,
        cover: String::new(),
        cover_video: String::new(),
        cover_focal: String::new(),
        theme: "terminal".into(),
        card_label: String::new(),
        accent_color: String::new(),
        card_visual: CardVisual::Og {
            src: "/b/kernel/og-image.png".into(),
        },
    };
    let json = serde_json::to_value(&view).unwrap();
    assert_eq!(json["theme"], "terminal");
}

mod proptests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn slugify_never_panics(s in "\\PC*") {
            let _ = slugify(&s);
        }

        #[test]
        fn slugify_output_is_lowercase_alphanumeric_hyphens(s in "\\PC{1,100}") {
            let out = slugify(&s);
            if !out.is_empty() {
                prop_assert!(out.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                    "non-slug char in: {}", out);
                prop_assert!(!out.starts_with('-'), "starts with hyphen: {}", out);
                prop_assert!(!out.ends_with('-'), "ends with hyphen: {}", out);
                prop_assert!(!out.contains("--"), "consecutive hyphens: {}", out);
            }
        }

        #[test]
        fn slugify_idempotent(s in "\\PC{1,100}") {
            let once = slugify(&s);
            let twice = slugify(&once);
            prop_assert_eq!(once, twice);
        }

        #[test]
        fn license_meta_never_panics(s in "\\PC*") {
            let (name, badge, url) = license_meta(&s);
            // Unknown slugs return empty strings
            if !["CC-BY-4.0", "CC-BY-SA-4.0", "CC-BY-NC-4.0", "CC-BY-NC-SA-4.0",
                 "CC-BY-ND-4.0", "CC-BY-NC-ND-4.0", "CC0-1.0", "GFDL-1.3"].contains(&s.as_str()) {
                prop_assert!(name.is_empty() && badge.is_empty() && url.is_empty());
            }
        }

        #[test]
        fn month_label_never_panics(s in "\\PC*") {
            let _ = month_label(&s);
        }

        #[test]
        fn month_label_valid_dates_format(y in 1000u32..9999, m in 1usize..=12) {
            let date = format!("{}-{:02}-01", y, m);
            let label = month_label(&date);
            prop_assert!(label.contains(&y.to_string()), "year missing: {}", label);
            prop_assert!(!label.contains('-'), "raw date leaked: {}", label);
        }

        #[test]
        fn month_label_invalid_returns_input(s in "[^0-9-]{1,20}") {
            let label = month_label(&s);
            prop_assert_eq!(label, s);
        }

        // ── read_time proptests ─────────────────────────────

        #[test]
        fn read_time_never_panics(s in "\\PC{0,500}") {
            let _ = read_time(&s);
        }

        #[test]
        fn read_time_monotonic(
            words_a in proptest::collection::vec("[a-z]{3,8}", 1..50),
            words_b in proptest::collection::vec("[a-z]{3,8}", 50..200),
        ) {
            let short = format!("<p>{}</p>", words_a.join(" "));
            let long  = format!("<p>{}</p>", words_b.join(" "));
            prop_assert!(read_time(&long) >= read_time(&short),
                "longer text should have >= read_time");
        }
    }
}

#[test]
fn featured_from_post_maps_fields() {
    let p = PostView {
        date_iso: "2026-04-01".into(),
        byline: String::new(),
        title: "Lisbon in spring".into(),
        date: "2026-04-01".into(),
        tags: vec!["travel".into(), "europe".into()],
        summary: "A trip".into(),
        slug: "lisbon".into(),
        body: String::new(),
        url: "/b/travel/lisbon/".into(),
        sticky: false,
        visibility: crate::content::post_visibility::PostVisibility::Public,
        parent: String::new(),
        license: String::new(),
        license_name: String::new(),
        license_badge: String::new(),
        license_url: String::new(),
        cover: "/media/lisbon.jpg".into(),
        og_image: String::new(),
        read_time: 4,
        toc: vec![],
    };
    let f = featured_from_post(&p);
    assert_eq!(f.title, "Lisbon in spring");
    assert_eq!(f.summary, "A trip");
    assert_eq!(f.cover, "/media/lisbon.jpg");
    assert_eq!(f.kicker, "travel"); // first tag
    assert_eq!(f.link, "/b/travel/lisbon/");
    assert_eq!(f.date, "2026-04-01");
}

#[test]
fn card_visual_image_picks_a_displayable_src() {
    use crate::content::space::CardVisual;
    assert_eq!(
        card_visual_image(&CardVisual::Cover {
            src: "/media/c.jpg".into()
        }),
        "/media/c.jpg"
    );
    assert_eq!(
        card_visual_image(&CardVisual::Og {
            src: "/b/x/og-image.png".into()
        }),
        "/b/x/og-image.png"
    );
    assert_eq!(
        card_visual_image(&CardVisual::Video {
            src: "/media/v.mp4".into(),
            poster: "/media/p.jpg".into()
        }),
        "/media/p.jpg"
    );
    assert_eq!(
        card_visual_image(&CardVisual::Animation {
            anim: "drift".into()
        }),
        ""
    );
    assert_eq!(card_visual_image(&CardVisual::None), "");
}

#[test]
fn featured_from_space_maps_fields_and_blanks_date() {
    use crate::content::space::CardVisual;
    let s = SpaceView {
        name: "Travel".into(),
        slug: "travel".into(),
        base_path: "/b/travel".into(),
        description: "wanderings".into(),
        post_count: 3,
        space_type: "blog".into(),
        latest_post: None,
        cover: "travel.jpg".into(),
        cover_video: String::new(),
        cover_focal: String::new(),
        theme: String::new(),
        card_label: String::new(),
        accent_color: String::new(),
        card_visual: CardVisual::Cover {
            src: "/media/travel.jpg".into(),
        },
    };
    let f = featured_from_space(&s);
    assert_eq!(f.title, "Travel");
    assert_eq!(f.summary, "wanderings");
    assert_eq!(f.cover, "/media/travel.jpg");
    assert_eq!(f.kicker, "Blog"); // capitalized space_type
    assert_eq!(f.link, "/b/travel/"); // base_path + trailing slash
    assert_eq!(f.date, ""); // spaces have no date
}

#[test]
fn home_hero_feed_spaces_excludes_unlisted_and_private_blogs() {
    let graph = crate::content::graph::build_visibility_test_graph();
    let all_posts = all_public_posts(&graph);
    let spaces_list = build_spaces_list(&graph);
    let feed = home_hero_feed(&graph, &all_posts, &spaces_list, "spaces", 10);
    let titles: Vec<&str> = feed.iter().map(|f| f.title.as_str()).collect();
    assert_eq!(titles, vec!["openblog"], "only the public blog may surface");
}

#[test]
fn home_hero_feed_recent_excludes_private_posts_and_posts_in_hidden_blogs() {
    let graph = crate::content::graph::build_visibility_test_graph();
    let all_posts = all_public_posts(&graph);
    let spaces_list = build_spaces_list(&graph);
    let feed = home_hero_feed(&graph, &all_posts, &spaces_list, "recent", 10);
    let titles: Vec<&str> = feed.iter().map(|f| f.title.as_str()).collect();
    assert_eq!(
        titles,
        vec!["live-post"],
        "only the public post in the public blog may surface"
    );
}

/// Regression: the space card counted every post in the public build's graph,
/// which keeps unlisted posts (they have pages), so the card promised one
/// more post than the space's listing showed.
#[test]
fn space_card_counts_only_the_posts_its_listing_shows() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("sakka.toml"), "title='Test'\nbase_url=''\n").unwrap();
    let category = tmp.path().join("content/example/general");
    std::fs::create_dir_all(&category).unwrap();
    for (slug, fields) in [
        ("live", ""),
        ("unlisted", "visibility='unlisted'\n"),
        ("private", "visibility='private'\n"),
        ("draft", "draft=true\n"),
        ("scheduled", "publish_at='2099-01-01T00:00:00Z'\n"),
    ] {
        std::fs::write(
            category.join(format!("{slug}.typ")),
            format!("---\ntitle='{slug}'\ndate='2026-01-01'\n{fields}---\nBody"),
        )
        .unwrap();
    }
    let config = crate::config::SiteConfig::load(tmp.path()).unwrap();
    let graph = ContentGraph::load(&tmp.path().join("content"), config, false, None).unwrap();

    let listed: Vec<_> = all_public_posts(&graph)
        .into_iter()
        .map(|id| graph.content(id).slug.as_str())
        .collect();
    assert_eq!(listed, ["live"]);
    let cards = build_spaces_list(&graph);
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].post_count, listed.len());
}

#[test]
fn home_hero_feed_respects_limit_and_unknown_source_is_empty() {
    let graph = crate::content::graph::build_visibility_test_graph();
    let all_posts = all_public_posts(&graph);
    let spaces_list = build_spaces_list(&graph);
    assert!(home_hero_feed(&graph, &all_posts, &spaces_list, "spaces", 0).is_empty());
    assert!(
        home_hero_feed(&graph, &all_posts, &spaces_list, "picked", 10).is_empty(),
        "picked is not a home source"
    );
    assert!(home_hero_feed(&graph, &all_posts, &spaces_list, "bogus", 10).is_empty());
}

fn render_scaffold_page(mode: &str, body: &str) -> String {
    let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    let engine = TemplateEngine::load(&themes, &["vanilla-base"]).unwrap();
    render_page(
        &engine,
        &crate::content::graph::build_test_graph(),
        "Test page",
        mode,
        body,
    )
    .unwrap()
}

#[test]
fn a_block_page_marks_only_its_text_blocks_as_prose() {
    let blocks = serde_json::json!([
        {"type": "text", "heading": "One", "body": "<p>One</p>"},
        {"type": "image", "src": "a.png"},
        {"type": "links", "items": [{"label": "A", "url": "/a", "icon": "/media/a.png"}]},
        {"type": "spacer", "size": "md"},
        {"type": "embed", "html": "<ul><li>Embedded</li></ul>"},
        {"type": "text", "body": "<p>Two</p>"},
    ]);
    let html = render_scaffold_page("block", &blocks.to_string());
    assert_eq!(html.matches("sakka-prose").count(), 2, "{html}");
    assert_eq!(
        html.matches(r#"class="page-block page-block--text sakka-prose""#)
            .count(),
        2,
        "{html}"
    );
}

#[test]
fn a_code_page_has_no_prose() {
    let html = render_scaffold_page("code", "<ul><li>Hand-written</li></ul>");
    assert!(html.contains("Hand-written"), "{html}");
    assert!(!html.contains("sakka-prose"), "{html}");
}
