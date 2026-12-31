use super::*;
#[test]
fn conflicting_pages_and_files_are_rejected_independently_of_write_order() {
    let mut routes = PublicRouteRegistry::default();
    routes.insert("/blogs/game/news/", "category:news").unwrap();
    assert!(
        routes
            .insert("/blogs/game/news/index.html", "page:news")
            .is_err()
    );
    assert!(routes.insert("/BLOGS/game/news/", "page:other").is_err());
    routes.insert("/blogs/game/feed.xml", "feed").unwrap();
    assert!(
        routes
            .insert("/blogs/game/feed.xml/child/", "page")
            .is_err()
    );
    let mut reverse = PublicRouteRegistry::default();
    reverse
        .insert("/blogs/game/feed.xml/child/", "page")
        .unwrap();
    assert!(reverse.insert("/blogs/game/feed.xml", "feed").is_err());
}
#[test]
fn a_page_cannot_take_the_address_of_a_file_the_build_writes() {
    for slug in [
        "index.html",
        "404.html",
        "feed.xml",
        "sitemap.xml",
        "search-index.json",
        "og-image.png",
        "index.html.br",
        "sitemap.xml.gz",
        "Index.HTML",
    ] {
        let mut routes = PublicRouteRegistry::with_site_files().unwrap();
        assert!(
            routes.insert(&format!("/{slug}/"), "page").is_err(),
            "{slug}"
        );
    }
    let mut routes = PublicRouteRegistry::with_site_files().unwrap();
    for slug in ["about", "404", "index", "v1.0"] {
        routes.insert(&format!("/{slug}/"), "page").unwrap();
    }
}
#[test]
fn traversal_aliases_and_nonlocal_paths_are_rejected() {
    for path in [
        "https://host.test/",
        "//host/",
        "relative/",
        "/a/../b/",
        "/a/%2e%2e/b/",
        "/a/%252e%252e/b/",
        "/a/%2fb/",
        "/a\\b/",
        "/a/?q=1",
        "/a/#x",
        "/CON/",
        "/x./",
    ] {
        assert!(
            PublicRouteRegistry::default().insert(path, "test").is_err(),
            "{path}"
        );
    }
}
