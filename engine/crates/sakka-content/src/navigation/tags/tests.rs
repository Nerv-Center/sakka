use super::*;
use proptest::prelude::*;

const QUOTED_PATH: &str = "~tag-4b6d5fd2e752c4a44f86a98aeea1f6e04d17073ab36e7688b1e27130112a8568";

#[test]
fn working_paths_and_original_case_are_preserved() {
    for tag in [
        "rust",
        "Rust",
        "日本語",
        "café",
        "hello world",
        "a&b",
        "don't",
        "v1.0",
    ] {
        assert_eq!(path_segment(tag), tag);
    }
    assert_eq!(url_segment("rust"), "rust");
    assert_eq!(url_segment("日本語"), "%E6%97%A5%E6%9C%AC%E8%AA%9E");
    assert_eq!(url_segment("hello world"), "hello%20world");
    assert_eq!(url_segment("a&b"), "a%26b");
    assert_eq!(url_segment("don't"), "don%27t");
}

#[test]
fn unsafe_names_are_bounded_and_cannot_impersonate_other_tags() {
    assert_eq!(path_segment("quote\"tag"), QUOTED_PATH);
    let mut paths = std::collections::HashSet::new();
    for tag in [
        "",
        "quote\"tag",
        "quote<tag",
        "quote>tag",
        "quote?tag",
        "quote/tag",
        "quote\\tag",
        "../escape",
        "/absolute",
        ".",
        "..",
        "CON",
        "nul.txt",
        "COM1",
        "LPT9",
        "trailing.",
        "trailing ",
        "a\0b",
        "a\nb",
        "100%",
        "c#",
        "a:b",
        "a|b",
        "a*b",
        "<script>alert(1)</script>",
        QUOTED_PATH,
    ] {
        let path = path_segment(tag);
        assert!(path.starts_with(HASH_PREFIX), "{tag:?}");
        assert_eq!(path.len(), HASH_PREFIX.len() + 64);
        assert!(output_file(&format!("/tags/{path}/")).is_ok());
        assert!(paths.insert(path), "distinct tag lost: {tag:?}");
    }
    assert_ne!(path_segment(&QUOTED_PATH.to_uppercase()), QUOTED_PATH);
    assert_ne!(
        path_segment(&"x".repeat(256)),
        path_segment(&"x".repeat(257))
    );
    assert_eq!(path_segment(&"x".repeat(255)), "x".repeat(255));
}

proptest! {
    #[test]
    fn every_label_maps_to_one_safe_bounded_directory(tag in ".{0,400}") {
        let path = path_segment(&tag);
        prop_assert!(!path.is_empty() && path.len() <= MAX_COMPONENT_BYTES);
        prop_assert!(!path.contains('/'));
        let route = format!("/tags/{path}/");
        prop_assert!(output_file(&route).is_ok());
        let query = format!("tag={}", url_segment(&tag));
        let decoded = url::form_urlencoded::parse(query.as_bytes()).next().unwrap().1;
        prop_assert_eq!(decoded.as_ref(), path.as_str());
    }

    #[test]
    fn distinct_labels_remain_distinct(first in ".{0,300}", second in ".{0,300}") {
        prop_assume!(first != second);
        prop_assert_ne!(path_segment(&first), path_segment(&second));
    }
}
