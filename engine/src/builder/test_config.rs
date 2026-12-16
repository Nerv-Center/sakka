//! The site configuration builder tests start from. Builds without the serve
//! feature use it too, so it stays out of the serve-only builder tests.

use sakka_content::config::SiteConfig;

pub(in crate::builder) fn minimal_config() -> SiteConfig {
    SiteConfig {
        title: "Test".into(),
        base_url: "https://example.com".into(),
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
    }
}
