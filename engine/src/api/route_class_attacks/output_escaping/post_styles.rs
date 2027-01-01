//! Inline styles in a post body reach every reader of the built page. A post
//! may colour, align and space its content; it must not place content over
//! the site around the article.
//!
//! The style filter does not know the theme's classes, so the default theme
//! also clips the element that holds a post. No test here lays out a page:
//! that the clip is in place is read from the theme's files.

use super::support::built_post;
use std::collections::HashMap;
use std::path::Path;

#[test]
fn a_built_post_keeps_colour_and_loses_positioning() {
    let page = built_post(
        "#html.elem(\"div\", attrs: (style: \"position:fixed; inset:0; color:#123456\"))[Notice]\n",
        &HashMap::new(),
    );
    assert!(
        page.contains("Notice"),
        "the content is on the page: {page}"
    );
    assert!(
        page.contains("<div style=\"color:#123456\">"),
        "the post keeps more or less than its colour: {page}"
    );
}

#[test]
fn every_template_puts_a_post_in_the_element_the_theme_clips() {
    let themes = Path::new(env!("CARGO_MANIFEST_DIR")).join("scaffold/themes");
    let read = |path: &Path| std::fs::read_to_string(path).expect("theme file");
    let mut templates = 0;
    for entry in walkdir::WalkDir::new(&themes) {
        let entry = entry.expect("walk the themes");
        if entry.path().extension().is_none_or(|kind| kind != "html") {
            continue;
        }
        let source = read(entry.path());
        for (at, _) in source.match_indices("{{ post.body") {
            templates += 1;
            let around = source[..at].trim_end();
            let parent = &around[around.rfind('<').expect("an element")..];
            assert!(
                parent.starts_with("<div class=\"post-body"),
                "{}: a post lies in {parent}",
                entry.path().display()
            );
        }
    }
    assert_eq!(templates, 2, "the post page and the wiki page");
    let css = read(&themes.join("vanilla-base/static/style/post.css"));
    let (_, rule) = css
        .split_once("\n.post-body, .sakka-post .sakka-prose {")
        .expect("a rule for the post body");
    let (rule, _) = rule.split_once('}').expect("the end of the rule");
    assert!(
        rule.contains("\n    clip-path: inset(-1.25rem -100vmax -1.25rem -1.25rem);\n"),
        "the theme clips a post to its own area: {rule}"
    );
}
