//! Attributes of the theme's `<html>` element.
use super::scope_threading_tests::scaffold_engine;
use super::*;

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
