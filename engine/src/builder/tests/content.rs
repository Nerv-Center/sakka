//! Builder content regression tests.

use super::*;

#[test]
fn parallel_compile_matches_sequential() {
    use rayon::prelude::*;
    use sakka_content::compiler::typst_compiler::compile_typst;

    let bodies = vec![
        "= Hello\nParagraph one.".to_string(),
        "= World\nParagraph two.".to_string(),
        "= Third\n- item a\n- item b".to_string(),
    ];
    let lib_sources = vec![];
    let label = "Reveal";
    let media = "/media/".to_string();

    let sequential: Vec<_> = bodies
        .iter()
        .map(|b| compile_typst(b, &lib_sources, label, &media))
        .collect();

    let parallel: Vec<_> = bodies
        .par_iter()
        .map(|b| compile_typst(b, &lib_sources, label, &media))
        .collect();

    assert_eq!(sequential.len(), parallel.len());
    for (s, p) in sequential.iter().zip(parallel.iter()) {
        assert!(s.is_ok(), "sequential compile failed");
        assert!(p.is_ok(), "parallel compile failed");
        assert_eq!(s.as_ref().unwrap(), p.as_ref().unwrap());
    }
}

#[test]
fn post_nav_category_siblings() {
    // 3 posts in the same category — middle post should have both prev and next
    let (_tmp, graph) = graph_with_dated_posts(&[
        ("blog", "cat", "old", "Old Post", "2026-01-01"),
        ("blog", "cat", "mid", "Mid Post", "2026-01-15"),
        ("blog", "cat", "new", "New Post", "2026-02-01"),
    ]);
    let cats = graph.categories_of(graph.spaces()[0].0);
    let cat_id = cats[0].0;
    let siblings = graph.contents_of(cat_id);
    // date-descending: new, mid, old
    assert_eq!(siblings[0].1.frontmatter.title, "New Post");
    assert_eq!(siblings[1].1.frontmatter.title, "Mid Post");
    assert_eq!(siblings[2].1.frontmatter.title, "Old Post");

    // Mid is at position 1: prev=Old (pos+1), next=New (pos-1)
    let mid_id = siblings[1].0;
    let pos = siblings.iter().position(|(cid, _)| *cid == mid_id).unwrap();
    assert_eq!(pos, 1);
    assert!(pos + 1 < siblings.len()); // has prev (older)
    assert!(pos > 0); // has next (newer)
}

#[test]
fn post_nav_space_crosses_categories() {
    // Posts in two categories — space-level nav should cross between them
    let (_tmp, graph) = graph_with_dated_posts(&[
        ("blog", "tutorials", "tut1", "Tutorial 1", "2026-01-01"),
        ("blog", "news", "news1", "News 1", "2026-01-15"),
        ("blog", "tutorials", "tut2", "Tutorial 2", "2026-02-01"),
    ]);
    let space_id = graph.spaces()[0].0;
    let cats = graph.categories_of(space_id);

    // Collect all posts in the space, sorted by date descending
    let mut space_posts: Vec<_> = cats
        .iter()
        .flat_map(|(cid, _)| graph.contents_of(*cid))
        .filter(|(_, d)| !d.frontmatter.draft)
        .collect();
    space_posts.sort_by(|(_, a), (_, b)| b.frontmatter.date.cmp(&a.frontmatter.date));

    // Order: tut2 (Feb), news1 (Jan 15), tut1 (Jan 1)
    assert_eq!(space_posts[0].1.frontmatter.title, "Tutorial 2");
    assert_eq!(space_posts[1].1.frontmatter.title, "News 1");
    assert_eq!(space_posts[2].1.frontmatter.title, "Tutorial 1");

    // news1 is alone in its category — no category siblings
    // but at space level, prev=tut1, next=tut2
    let news1_id = space_posts[1].0;
    let pos = space_posts
        .iter()
        .position(|(cid, _)| *cid == news1_id)
        .unwrap();
    assert_eq!(pos, 1);
    // Space prev (older) = tut1
    assert_eq!(space_posts[pos + 1].1.frontmatter.title, "Tutorial 1");
    // Space next (newer) = tut2
    assert_eq!(space_posts[pos - 1].1.frontmatter.title, "Tutorial 2");
}

#[test]
fn post_nav_space_not_needed_when_category_covers() {
    // Two posts in the same category — category nav covers both directions
    // Space-level nav would be redundant
    let (_tmp, graph) = graph_with_dated_posts(&[
        ("blog", "cat", "first", "First", "2026-01-01"),
        ("blog", "cat", "second", "Second", "2026-02-01"),
    ]);
    let space_id = graph.spaces()[0].0;
    let cats = graph.categories_of(space_id);
    let cat_id = cats[0].0;
    let siblings = graph.contents_of(cat_id);

    // second (newer) at pos 0, first (older) at pos 1
    // For "second": has_cat_prev=true (first), no cat_next (boundary)
    // For "first": no cat_prev (boundary), has_cat_next=true (second)
    // Space-level only kicks in for directions without category nav
    let first_pos = siblings
        .iter()
        .position(|(_, d)| d.frontmatter.title == "First")
        .unwrap();
    let second_pos = siblings
        .iter()
        .position(|(_, d)| d.frontmatter.title == "Second")
        .unwrap();
    // "Second" is newest → pos 0, "First" is oldest → pos 1
    assert_eq!(second_pos, 0);
    assert_eq!(first_pos, 1);
    // "Second" has prev (First) but no next in category
    assert!(second_pos + 1 < siblings.len()); // has_cat_prev
    assert_eq!(second_pos, 0); // !has_cat_next (no pos-1)
}
