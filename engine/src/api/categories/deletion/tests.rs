//! Category deletion observes one source at a time after path preflight.

use super::*;

#[test]
fn later_post_is_read_only_after_the_first_observation() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("source");
    std::fs::create_dir(&source).unwrap();
    let raw = |title: &str| format!("---\ntitle = \"{title}\"\ndate = \"2026-11-11\"\n---\nBody\n");
    let first = source.join("one.typ");
    let second = source.join("two.typ");
    std::fs::write(&first, raw("Before")).unwrap();
    std::fs::write(&second, raw("Before")).unwrap();
    let slugs = scan_category(&source, &source.join("_category.toml")).unwrap();
    let paths: Vec<_> = slugs
        .iter()
        .map(|slug| (slug.clone(), source.join(format!("{slug}.typ"))))
        .collect();
    observe_post(&paths[0].1).unwrap();
    let later = paths[1].1.clone();
    std::fs::write(later, raw("Changed after first observation")).unwrap();
    let (_, fm) = observe_post(&paths[1].1).unwrap();
    assert_eq!(fm.title, "Changed after first observation");
}
