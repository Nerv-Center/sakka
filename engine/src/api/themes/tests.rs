use super::*;

// ── resolve_theme_file: path traversal prevention ─────────────────

#[test]
fn theme_file_rejects_dot_dot() {
    let tmp = tempfile::TempDir::new().unwrap();
    let themes_dir = tmp.path().join("themes").join("default");
    std::fs::create_dir_all(&themes_dir).unwrap();
    std::fs::write(themes_dir.join("style.css"), "body{}").unwrap();

    assert!(resolve_theme_file(tmp.path(), "default", "../secret.txt").is_err());
    assert!(resolve_theme_file(tmp.path(), "default", "sub/../../etc").is_err());
}

#[test]
fn theme_file_rejects_null_bytes() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::create_dir_all(tmp.path().join("themes/default")).unwrap();

    assert!(resolve_theme_file(tmp.path(), "default", "style\0.css").is_err());
}

#[test]
fn theme_file_rejects_absolute_paths() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::create_dir_all(tmp.path().join("themes/default")).unwrap();

    assert!(resolve_theme_file(tmp.path(), "default", "/etc/passwd").is_err());
    assert!(resolve_theme_file(tmp.path(), "default", "\\Windows\\system32").is_err());
}

#[test]
fn theme_file_allows_valid_subpath() {
    let tmp = tempfile::TempDir::new().unwrap();
    let themes_dir = tmp.path().join("themes").join("default");
    let sub = themes_dir.join("partials");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("header.html"), "<h1>").unwrap();

    let result = resolve_theme_file(tmp.path(), "default", "partials/header.html");
    assert!(result.is_ok());
}
