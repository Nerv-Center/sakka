//! A public build gives pages to public and unlisted posts in public and
//! unlisted spaces, and lists only public posts in public spaces. A post or
//! space visibility that is empty or not public, unlisted or private counts as
//! private.

use super::*;

/// The space visibilities a public build is checked against: the three
/// values, and values a hand-edited `_space.toml` or an unchecked write can
/// hold. Only `open` and `hidden` may get pages.
const SPACES: [(&str, &str); 6] = [
    ("open", "public"),
    ("hidden", "unlisted"),
    ("closed", "private"),
    ("empty", ""),
    ("capitalised", "Private"),
    ("members", "members"),
];

fn new_site(project: &Path) {
    fs::write(
        project.join("sakka.toml"),
        "title = \"Visibility\"\nbase_url = \"https://example.test\"\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(project).unwrap();
}

fn write_post(category: &Path, slug: &str, title: &str, extra: &str) {
    fs::create_dir_all(category).unwrap();
    fs::write(
        category.join(format!("{slug}.typ")),
        format!("---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\n{extra}---\n= {title}\n"),
    )
    .unwrap();
}

fn build_site(project: &Path) -> crate::publication::Snapshot {
    let output = project.join("public");
    crate::builder::build(
        project,
        &output,
        false,
        &Default::default(),
        "",
        &Default::default(),
        &[],
        None,
        false,
        None,
        &Default::default(),
    )
    .unwrap();
    crate::publication::Snapshot::open(&output).unwrap()
}

/// Only the `open` space gets listed, only `open` and `hidden` get pages.
fn assert_spaces_published(root: &Path) {
    for space in ["open", "hidden"] {
        assert!(
            root.join(format!("blogs/{space}/misc/post/index.html"))
                .exists(),
            "{space} space has no post page"
        );
    }
    for space in ["closed", "empty", "capitalised", "members"] {
        assert!(
            !root.join(format!("blogs/{space}")).exists(),
            "{space} space has public pages"
        );
    }
    for listing in ["feed.xml", "sitemap.xml", "search-index.json"] {
        let text = fs::read_to_string(root.join(listing)).unwrap();
        assert!(
            text.contains("blogs/open/misc/post/"),
            "{listing} leaves out the public space's post"
        );
        for space in ["hidden", "closed", "empty", "capitalised", "members"] {
            assert!(
                !text.contains(&format!("blogs/{space}/"))
                    && !text.contains(&format!("Post in {space}")),
                "{listing} lists the {space} space"
            );
        }
    }
}

#[test]
fn public_build_publishes_posts_by_visibility() {
    let tmp = TempDir::new().unwrap();
    new_site(tmp.path());
    let category = tmp.path().join("content/blog/misc");
    for (slug, visibility) in [
        ("public", "public"),
        ("unlisted", "unlisted"),
        ("private", "private"),
        ("empty", ""),
        ("capitalised", "Private"),
        ("members", "members"),
    ] {
        write_post(
            &category,
            slug,
            &format!("Title {slug}"),
            &format!("tags = [\"tag-{slug}\"]\nvisibility = \"{visibility}\"\n"),
        );
    }
    let snapshot = build_site(tmp.path());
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

/// A build from `_space.toml` files, as the CLI runs it.
#[test]
fn file_build_publishes_spaces_by_visibility() {
    let tmp = TempDir::new().unwrap();
    new_site(tmp.path());
    for (space, visibility) in SPACES {
        let directory = tmp.path().join("content").join(space);
        write_post(
            &directory.join("misc"),
            "post",
            &format!("Post in {space}"),
            "",
        );
        fs::write(
            directory.join("_space.toml"),
            format!("name = \"{space}\"\nvisibility = \"{visibility}\"\n"),
        )
        .unwrap();
    }

    let snapshot = build_site(tmp.path());
    assert_spaces_published(snapshot.path());
}

/// A build from the spaces table, as the server runs it.
#[cfg(feature = "serve")]
#[tokio::test]
async fn server_build_publishes_spaces_by_visibility() {
    let tmp = TempDir::new().unwrap();
    new_site(tmp.path());
    let pool = sakka_db::test_support::pool().await;
    for (space, visibility) in SPACES {
        sqlx::query(sakka_db::sq(
            "INSERT INTO spaces (slug, name, visibility) VALUES ($1, $2, $3)",
        ))
        .bind(space)
        .bind(space)
        .bind(visibility)
        .execute(&pool)
        .await
        .unwrap();
        write_post(
            &tmp.path().join("content").join(space).join("misc"),
            "post",
            &format!("Post in {space}"),
            "",
        );
    }
    let output = tmp.path().join("public");

    crate::builder::BuildQueue::new(tmp.path().into(), output.clone(), pool)
        .build()
        .await
        .unwrap();

    let snapshot = crate::publication::Snapshot::open(&output).unwrap();
    assert_spaces_published(snapshot.path());
}
