//! Verifies that all post responses use the database timestamp unit.
use super::*;

#[test]
fn file_modified_matches_indexed_milliseconds() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("post.typ");
    let file = std::fs::File::create(&path).unwrap();
    let timestamp = std::time::UNIX_EPOCH + std::time::Duration::from_millis(1_791_849_600_123);
    file.set_times(std::fs::FileTimes::new().set_modified(timestamp))
        .unwrap();
    let indexed = sakka_db::posts::file_mtime_ms(&path).unwrap();
    assert_eq!(indexed, 1_791_849_600_123);
    assert_eq!(read_post_mtime(&path), Some(indexed));
}

#[test]
fn missing_modified_is_unknown() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(read_post_mtime(&tmp.path().join("missing.typ")), None);
}
