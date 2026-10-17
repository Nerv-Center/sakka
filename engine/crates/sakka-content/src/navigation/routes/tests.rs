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
