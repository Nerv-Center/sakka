//! Exercises cache retention through complete staged builds and publication.

use super::*;
use crate::cache::BuildCache;

fn rebuild(project: &Path, output: &Path) {
    crate::builder::build(
        project,
        output,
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
}

/// The number of cards in the project's card store.
fn stored_cards(project: &Path) -> usize {
    fs::read_dir(project.join(".sakka-cards"))
        .unwrap()
        .filter(|entry| {
            entry
                .as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|ext| ext == "png")
        })
        .count()
}

#[test]
fn complete_rebuild_prunes_deleted_and_renamed_post_cache_entries() {
    let project = TempDir::new().unwrap();
    fs::write(
        project.path().join("sakka.toml"),
        "title = \"Cache retention\"\nbase_url = \"https://example.com\"\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(project.path()).unwrap();
    let category = project.path().join("content/blog/notes");
    fs::create_dir_all(&category).unwrap();
    let removed_space = project.path().join("content/removed-space");
    fs::create_dir_all(&removed_space).unwrap();
    fs::write(removed_space.join("_space.toml"), "name = \"Removed\"\n").unwrap();
    for name in ["keep", "deleted", "old-name"] {
        fs::write(
            category.join(format!("{name}.typ")),
            format!("---\ntitle = \"{name}\"\ndate = \"2026-01-01\"\n---\n= {name}"),
        )
        .unwrap();
    }
    let output = project.path().join("public");
    rebuild(project.path(), &output);
    let before = BuildCache::load(project.path());
    assert_eq!(before.posts.len(), 3);
    // Three post cards, both space cards and the site card.
    assert_eq!(stored_cards(project.path()), 6);

    fs::remove_file(category.join("deleted.typ")).unwrap();
    fs::rename(category.join("old-name.typ"), category.join("new-name.typ")).unwrap();
    fs::remove_file(removed_space.join("_space.toml")).unwrap();
    fs::remove_dir(&removed_space).unwrap();
    rebuild(project.path(), &output);

    // Verify publication independently: removed routes must disappear while
    // the unchanged route and renamed post remain in the active generation.
    let active = crate::publication::Snapshot::open(&output).unwrap();
    let published = active.path().join("blogs/blog/notes");
    assert!(!published.join("deleted/index.html").exists());
    assert!(!published.join("old-name/index.html").exists());
    assert!(published.join("keep/index.html").exists());
    assert!(published.join("new-name/index.html").exists());
    assert!(published.join("keep/og-image.png").exists());
    assert!(published.join("new-name/og-image.png").exists());
    assert!(
        !active
            .path()
            .join("blogs/removed-space/index.html")
            .exists()
    );

    let after = BuildCache::load(project.path());
    let stale_posts: Vec<_> = after
        .posts
        .keys()
        .filter(|key| key.ends_with("/deleted") || key.ends_with("/old-name"))
        .collect();
    assert!(
        stale_posts.is_empty(),
        "deleted/renamed entries survived a complete rebuild: posts={stale_posts:?}"
    );
    assert_eq!(after.posts.len(), 2);
    // `keep`, the renamed post, whose card text is unchanged and so shares
    // the old name's card, the `blog` space and the site.
    assert_eq!(stored_cards(project.path()), 4);
    let keep_key = before
        .posts
        .keys()
        .find(|key| key.ends_with("/keep"))
        .unwrap();
    assert_eq!(after.posts[keep_key].hash, before.posts[keep_key].hash);
    assert_eq!(after.posts[keep_key].html, before.posts[keep_key].html);
}

/// A compiled post stored by another engine version, with every other part of
/// its key unchanged.
#[test]
fn a_post_cached_by_an_older_engine_is_compiled_again() {
    let project = TempDir::new().unwrap();
    fs::write(
        project.path().join("sakka.toml"),
        "title = \"Cache versions\"
base_url = \"https://example.com\"
",
    )
    .unwrap();
    crate::commands::restore_default_theme(project.path()).unwrap();
    let category = project.path().join("content/blog/notes");
    fs::create_dir_all(&category).unwrap();
    let body = "= Heading

Freshly compiled body.
";
    fs::write(
        category.join("post.typ"),
        format!(
            "---
title = \"Post\"
date = \"2026-01-01\"
---
{body}"
        ),
    )
    .unwrap();
    let output = project.path().join("public");
    rebuild(project.path(), &output);

    let mut cache = BuildCache::load(project.path());
    let (key, stored) = cache.posts.iter().next().unwrap();
    let (key, stored_hash) = (key.clone(), stored.hash);
    let helper_hash = crate::cache::multi_hash(&[]).to_string();
    let hash_of =
        |version| crate::cache::compile_hash(version, &helper_hash, "", "/media", body, &[]);
    assert_eq!(
        stored_hash,
        hash_of(env!("CARGO_PKG_VERSION")),
        "the build makes its key from other parts than this test"
    );
    let older_hash = hash_of("0.0.1");
    cache.insert(key, older_hash, "<script>stale()</script>".into());
    cache.save(project.path()).unwrap();

    rebuild(project.path(), &output);

    let active = crate::publication::Snapshot::open(&output).unwrap();
    let page = fs::read_to_string(active.path().join("blogs/blog/notes/post/index.html")).unwrap();
    assert!(!page.contains("stale()"), "cached HTML survived: {page}");
    assert!(page.contains("Freshly compiled body."), "{page}");
}
