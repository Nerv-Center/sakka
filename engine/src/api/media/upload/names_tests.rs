//! Numbered upload names.
use super::names::*;

#[test]
fn numbered_puts_the_number_before_the_last_extension() {
    for (name, n, expected) in [
        ("photo.jpg", 2, "photo-2.jpg"),
        ("space/photo.jpg", 3, "space/photo-3.jpg"),
        ("README", 2, "README-2"),
        ("a.tar.gz", 2, "a.tar-2.gz"),
    ] {
        assert_eq!(numbered(name, n), expected);
    }
}

#[test]
fn candidates_start_with_the_name_and_stop_at_100() {
    let names: Vec<_> = candidates("photo.jpg").collect();
    assert_eq!(names.len(), 100);
    assert_eq!(names[0], "photo.jpg");
    assert!(names[1].ends_with("-2.jpg"));
    assert!(names[99].ends_with("-100.jpg"));
}
