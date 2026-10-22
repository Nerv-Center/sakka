//! A public build gives pages to public and unlisted posts and lists only
//! public ones. A visibility that is empty or not public, unlisted or private
//! counts as private.

use super::*;

#[test]
fn public_build_publishes_posts_by_visibility() {
    let tmp = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Visibility\"\nbase_url = \"https://example.test\"\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let category = tmp.path().join("content/blog/misc");
    fs::create_dir_all(&category).unwrap();
    for (slug, visibility) in [
        ("public", "public"),
        ("unlisted", "unlisted"),
        ("private", "private"),
        ("empty", ""),
        ("capitalised", "Private"),
        ("members", "members"),
    ] {
        fs::write(
            category.join(format!("{slug}.typ")),
            format!(
                "---\ntitle = \"Title {slug}\"\ndate = \"2026-01-01\"\ntags = [\"tag-{slug}\"]\nvisibility = \"{visibility}\"\n---\n= Body {slug}\n"
            ),
        )
        .unwrap();
    }
    let output = tmp.path().join("public");
    crate::builder::build(
        tmp.path(),
        &output,
        false,
        &Default::default(),
        "",
        "[]",
        &[],
        None,
        false,
        None,
        &Default::default(),
    )
    .unwrap();
    let snapshot = crate::publication::Snapshot::open(&output).unwrap();
    let root = snapshot.path();

    for slug in ["public", "unlisted"] {
        assert!(
            root.join(format!("blogs/blog/misc/{slug}/index.html"))
                .exists(),
            "{slug} post has no page"
        );
    }
    for slug in ["private", "empty", "capitalised", "members"] {
        assert!(
            !root
                .join(format!("blogs/blog/misc/{slug}/index.html"))
                .exists(),
            "{slug} post has a public page"
        );
    }
    assert!(root.join("blogs/blog/tags/tag-public/index.html").exists());
    assert_eq!(
        fs::read_dir(root.join("blogs/blog/tags")).unwrap().count(),
        1,
        "only the public post's tag has a page"
    );
    for listing in [
        "feed.xml",
        "sitemap.xml",
        "search-index.json",
        "blogs/blog/feed.xml",
        "blogs/blog/index.html",
        "blogs/blog/misc/index.html",
    ] {
        let text = fs::read_to_string(root.join(listing)).unwrap();
        assert!(
            text.contains("blogs/blog/misc/public/"),
            "{listing} leaves out the public post"
        );
        for slug in ["unlisted", "private", "empty", "capitalised", "members"] {
            assert!(
                !text.contains(&format!("blogs/blog/misc/{slug}/"))
                    && !text.contains(&format!("Title {slug}")),
                "{listing} lists the {slug} post"
            );
        }
    }
}
