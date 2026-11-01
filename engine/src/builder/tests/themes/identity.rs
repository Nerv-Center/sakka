//! Loading a theme's structural skin: `identity.css`, then `identity/*.css`.

use super::*;
use crate::builder::tests::stylesheet_order::outermost_block;

/// `inject_theme_identity` over a theme holding `files`, relative to its
/// folder, returning what it added after the stylesheet's own `:root{}`.
fn inject_identity_files(files: &[(&str, &str)]) -> String {
    let tmp = TempDir::new().unwrap();
    let themes_dir = tmp.path().join("themes");
    let theme_dir = themes_dir.join("skinned");
    fs::create_dir_all(&theme_dir).unwrap();
    for (path, css) in files {
        let path = theme_dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, css).unwrap();
    }
    let out_dir = tmp.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    fs::write(out_dir.join("style.css"), ":root{}").unwrap();

    inject_theme_identity(&themes_dir, "skinned", &out_dir).unwrap();

    let css = fs::read_to_string(out_dir.join("style.css")).unwrap();
    css.strip_prefix(":root{}").unwrap().to_string()
}

#[test]
fn identity_folder_follows_identity_css_in_name_order_in_one_wrapper() {
    let added = inject_identity_files(&[
        // Created out of name order: a read that skips the sort shows up on a
        // filesystem that lists entries by hash or creation order.
        ("identity/30-third.css", ".third{color:red}"),
        ("identity/10-first.css", ".first{color:red}"),
        ("identity/50-fifth.css", ".fifth{color:red}"),
        ("identity/20-second.css", ".second{color:red}"),
        ("identity/40-fourth.css", ".fourth{color:red}"),
        ("identity.css", ".root{color:red}"),
        ("identity/notes.txt", ".not-css{color:red}"),
        ("identity/nested/30-deep.css", ".nested{color:red}"),
    ]);

    let position = |selector: &str| {
        added
            .find(selector)
            .unwrap_or_else(|| panic!("{selector} is missing:\n{added}"))
    };
    let order = [
        ".root{", ".first{", ".second{", ".third{", ".fourth{", ".fifth{",
    ]
    .map(position);
    assert!(order.is_sorted(), "rule order is wrong:\n{added}");
    assert!(
        !added.contains(".not-css"),
        "only .css files are read:\n{added}"
    );
    assert!(
        !added.contains(".nested"),
        "subfolders are not read:\n{added}"
    );
    assert_eq!(
        added.matches("@layer theme {").count(),
        1,
        "one wrapper:\n{added}"
    );
    assert_eq!(
        outermost_block(&added, ".fifth{").as_deref(),
        Some("@layer theme"),
        "the last file stays inside the wrapper:\n{added}"
    );
}

#[test]
fn identity_folder_works_without_identity_css() {
    let added = inject_identity_files(&[("identity/one.css", ".one{color:red}")]);
    assert_eq!(
        outermost_block(&added, ".one{").as_deref(),
        Some("@layer theme")
    );
}

#[test]
fn a_theme_without_identity_files_gains_nothing() {
    assert_eq!(inject_identity_files(&[]), "");
}

#[test]
fn an_unreadable_identity_file_aborts_publication() {
    for broken in ["identity.css", "identity"] {
        let tmp = TempDir::new().unwrap();
        let themes_dir = tmp.path().join("themes");
        let theme_dir = themes_dir.join("skinned");
        fs::create_dir_all(&theme_dir).unwrap();
        // A folder where a file is expected and the reverse.
        if broken == "identity" {
            fs::write(theme_dir.join(broken), "not a folder").unwrap();
        } else {
            fs::create_dir_all(theme_dir.join(broken)).unwrap();
        }
        let out_dir = tmp.path().join("out");
        fs::create_dir_all(&out_dir).unwrap();
        fs::write(out_dir.join("style.css"), ":root{}").unwrap();

        assert!(
            inject_theme_identity(&themes_dir, "skinned", &out_dir).is_err(),
            "a broken {broken} must abort publication"
        );
    }
}

#[test]
fn an_identity_link_cannot_read_outside_the_theme() {
    let tmp = TempDir::new().unwrap();
    let outside = tmp.path().join("outside.css");
    fs::write(&outside, ".outside{color:red}").unwrap();
    let themes_dir = tmp.path().join("themes");
    let theme_dir = themes_dir.join("skinned");
    fs::create_dir_all(theme_dir.join("identity")).unwrap();
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&outside, theme_dir.join("identity/link.css"));
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&outside, theme_dir.join("identity/link.css"));
    if linked.is_err() {
        // Creating a link needs a privilege this Windows account may not hold.
        return;
    }
    let out_dir = tmp.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    fs::write(out_dir.join("style.css"), ":root{}").unwrap();

    assert!(inject_theme_identity(&themes_dir, "skinned", &out_dir).is_err());
    let css = fs::read_to_string(out_dir.join("style.css")).unwrap();
    assert!(!css.contains(".outside"), "{css}");
}
