//! A base URL stored with a trailing slash must not double the slash in
//! published links.

use super::*;

#[test]
fn a_stored_trailing_slash_does_not_double_slashes_in_links() {
    let tmp = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("sakka.toml"),
        "title='Links'
base_url='https://example.test/'
",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let category = tmp.path().join("content/blog/news");
    fs::create_dir_all(&category).unwrap();
    fs::write(
        category.parent().unwrap().join("_space.toml"),
        "name='blog'
space_type='blog'
",
    )
    .unwrap();
    fs::write(
        category.join("post-1.typ"),
        "---
title='Post 1'
date='2026-01-01'
---
= Post 1
",
    )
    .unwrap();

    let output = tmp.path().join("public");
    crate::builder::build(
        tmp.path(),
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
    .expect("the site builds");

    let snapshot = crate::publication::Snapshot::open(&output).unwrap();
    let sitemap = fs::read_to_string(snapshot.path().join("sitemap.xml")).unwrap();
    assert!(
        sitemap.contains("<loc>https://example.test/"),
        "the sitemap uses the base URL:
{sitemap}"
    );
    assert!(
        !sitemap.contains("https://example.test//"),
        "a stored trailing slash must not double in links:
{sitemap}"
    );
}
