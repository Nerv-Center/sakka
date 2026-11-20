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

#[test]
fn updated_fallback_reads_lenient_dates() {
    let tmp = tempfile::tempdir().unwrap();
    let updated =
        |date: &str| file_mtime_or_date_fallback(tmp.path(), "news", "general", "missing", date);
    assert_eq!(updated("2026-1-5"), 1_767_571_200);
    assert_eq!(updated("2026-01-05"), 1_767_571_200);
    assert_eq!(updated("2026-01-05T00:00:00Z"), 0);
    assert_eq!(updated(""), 0);
}
