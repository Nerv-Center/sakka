//! Incremental category mirroring regressions.

use crate::{commit_to_codename, mirror_files};
use std::{fs, path::Path};
use tempfile::TempDir;

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

#[test]
fn mirror_updates_only_the_requested_category() {
    let project = TempDir::new().unwrap();
    let root = project.path();
    let mirror = root.join(".repos/public");
    write(root, "content/blog/how-to/post.typ", "Current post");
    write(root, "content/blog/how-to/drafts/new.typ", "New draft");
    write(root, "content/blog/general/other.typ", "Unsubmitted change");
    write(&mirror, "blog/how-to/post.typ", "Old post");
    write(&mirror, "blog/how-to/drafts/stale.typ", "Moved draft");
    write(&mirror, "blog/how-to/obsolete/stale.typ", "Deleted file");
    write(&mirror, "blog/general/other.typ", "Unrelated post");

    mirror_files(root, &mirror, &["content/blog/how-to"]).unwrap();

    assert_eq!(
        fs::read_to_string(mirror.join("blog/how-to/post.typ")).unwrap(),
        "Current post"
    );
    assert_eq!(
        fs::read_to_string(mirror.join("blog/how-to/drafts/new.typ")).unwrap(),
        "New draft"
    );
    assert!(!mirror.join("blog/how-to/drafts/stale.typ").exists());
    assert!(!mirror.join("blog/how-to/obsolete").exists());
    assert_eq!(
        fs::read_to_string(mirror.join("blog/general/other.typ")).unwrap(),
        "Unrelated post"
    );
}

#[test]
fn mirror_removes_a_missing_category_without_touching_siblings() {
    let project = TempDir::new().unwrap();
    let root = project.path();
    let mirror = root.join(".repos/public");
    write(root, "content/blog/general/current.typ", "Current post");
    write(&mirror, "blog/renamed/drafts/old.typ", "Old draft");
    write(&mirror, "blog/general/current.typ", "Current post");

    mirror_files(
        root,
        &mirror,
        &["content/blog/renamed", "content/blog/never-created"],
    )
    .unwrap();

    assert!(!mirror.join("blog/renamed").exists());
    assert!(!mirror.join("blog/never-created").exists());
    assert_eq!(
        fs::read_to_string(mirror.join("blog/general/current.typ")).unwrap(),
        "Current post"
    );
}

#[test]
fn mirror_reports_a_file_blocking_the_source_category() {
    let project = TempDir::new().unwrap();
    let root = project.path();
    let mirror = root.join(".repos/public");
    write(root, "content/blog", "Block the category lookup");

    let result = mirror_files(root, &mirror, &["content/blog/how-to"]);

    assert!(result.is_err(), "a blocked source lookup reported success");
}

#[cfg(unix)]
#[test]
fn mirror_rejects_directory_links_in_the_source_category() {
    let project = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    let root = project.path();
    let mirror = root.join(".repos/public");
    write(outside.path(), "post.typ", "Outside the category");
    fs::create_dir_all(root.join("content/blog/how-to")).unwrap();
    std::os::unix::fs::symlink(outside.path(), root.join("content/blog/how-to/linked")).unwrap();

    assert!(mirror_files(root, &mirror, &["content/blog/how-to"]).is_err());
    assert!(!mirror.join("blog/how-to/linked/post.typ").exists());
}

#[cfg(unix)]
#[test]
fn mirror_rejects_directory_links_in_the_destination_category() {
    let project = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    let root = project.path();
    let mirror = root.join(".repos/public");
    write(root, "content/blog/how-to/drafts/post.typ", "Current draft");
    write(outside.path(), "post.typ", "Outside the mirror");
    fs::create_dir_all(mirror.join("blog/how-to")).unwrap();
    std::os::unix::fs::symlink(outside.path(), mirror.join("blog/how-to/drafts")).unwrap();

    assert!(mirror_files(root, &mirror, &["content/blog/how-to"]).is_err());
    assert_eq!(
        fs::read_to_string(outside.path().join("post.typ")).unwrap(),
        "Outside the mirror"
    );
}

#[test]
fn mirror_failed_rename_leaves_no_changes_for_the_next_commit() {
    let project = TempDir::new().unwrap();
    let root = project.path();
    let mirror = root.join(".repos/public");
    let old = "content/blog/how-to/post.typ";
    write(root, old, "Original post");
    commit_to_codename(root, "public", &[old], "Seed mirror").unwrap();
    fs::remove_dir_all(root.join("content/blog/how-to")).unwrap();
    write(root, "content/blog/guides/post.typ", "Moved post");
    write(
        root,
        "content/blog/guides/nested/.git/marker",
        "Invalid entry",
    );

    let renamed = ["content/blog/how-to", "content/blog/guides"];
    assert!(commit_to_codename(root, "public", &renamed, "Rename category").is_err());

    let unrelated = "content/blog/general/other.typ";
    write(root, unrelated, "Unrelated post");
    let commit = commit_to_codename(root, "public", &[unrelated], "Add unrelated post")
        .unwrap()
        .unwrap();
    let repo = git2::Repository::open(&mirror).unwrap();
    assert_eq!(repo.head().unwrap().target(), Some(commit));
    let tree = repo.find_commit(commit).unwrap().tree().unwrap();
    let old = tree.get_path(Path::new("blog/how-to/post.typ")).unwrap();
    assert_eq!(
        repo.find_blob(old.id()).unwrap().content(),
        b"Original post"
    );
    assert!(tree.get_path(Path::new("blog/guides")).is_err());
    assert!(tree.get_path(Path::new("blog/general/other.typ")).is_ok());
    assert!(!mirror.join("blog/guides").exists());
}

#[test]
fn mirror_replaces_files_with_directories_and_directories_with_files() {
    let project = TempDir::new().unwrap();
    let root = project.path();
    let mirror = root.join(".repos/public");
    write(root, "content/blog/how-to/notes/post.typ", "Nested post");
    write(root, "content/blog/how-to/summary.typ", "New summary");
    write(&mirror, "blog/how-to/notes", "Old notes file");
    write(
        &mirror,
        "blog/how-to/summary.typ/old.typ",
        "Old summary folder",
    );

    mirror_files(root, &mirror, &["content/blog/how-to"]).unwrap();

    assert_eq!(
        fs::read_to_string(mirror.join("blog/how-to/notes/post.typ")).unwrap(),
        "Nested post"
    );
    assert_eq!(
        fs::read_to_string(mirror.join("blog/how-to/summary.typ")).unwrap(),
        "New summary"
    );
}

#[cfg(any(unix, windows))]
#[test]
fn mirror_rejects_hardlinked_files_in_source_or_destination() {
    for link_in_source in [true, false] {
        let project = TempDir::new().unwrap();
        let root = project.path();
        let mirror = root.join(".repos/public");
        write(root, "outside.typ", "Outside the category");
        let source = root.join("content/blog/how-to/post.typ");
        let destination = mirror.join("blog/how-to/post.typ");
        let (linked, ordinary) = if link_in_source {
            (&source, &destination)
        } else {
            (&destination, &source)
        };
        fs::create_dir_all(linked.parent().unwrap()).unwrap();
        fs::create_dir_all(ordinary.parent().unwrap()).unwrap();
        fs::hard_link(root.join("outside.typ"), linked).unwrap();
        fs::write(ordinary, "Original ordinary file").unwrap();

        assert!(mirror_files(root, &mirror, &["content/blog/how-to"]).is_err());
        assert_eq!(
            fs::read_to_string(ordinary).unwrap(),
            "Original ordinary file"
        );
        assert_eq!(fs::read_to_string(linked).unwrap(), "Outside the category");
        assert_eq!(
            fs::read_to_string(root.join("outside.typ")).unwrap(),
            "Outside the category"
        );
    }
}

#[test]
fn mirror_rejects_paths_outside_the_selected_content() {
    let project = TempDir::new().unwrap();
    let root = project.path();
    let mirror = root.join(".repos/public");
    write(root, "outside.typ", "Outside the category");
    write(&mirror, "blog/general/post.typ", "Existing mirror data");
    let absolute = root.join("outside.typ");
    for invalid in [
        "content",
        "content/blog/../../outside.typ",
        "content/.git/config",
        "outside.typ",
        absolute.to_str().unwrap(),
    ] {
        assert!(
            mirror_files(root, &mirror, &[invalid]).is_err(),
            "{invalid}"
        );
    }
    assert!(!mirror.join("outside.typ").exists());
    assert_eq!(
        fs::read_to_string(root.join("outside.typ")).unwrap(),
        "Outside the category"
    );
    assert_eq!(
        fs::read_to_string(mirror.join("blog/general/post.typ")).unwrap(),
        "Existing mirror data"
    );
}

#[test]
fn mirror_uses_source_spelling_for_overlapping_case_only_changes() {
    let project = TempDir::new().unwrap();
    let root = project.path();
    let mirror = root.join(".repos/public");
    write(root, "content/blog/how-to/Notes/post.typ", "Current post");
    write(&mirror, "blog/how-to/notes/post.typ", "Old post");

    let commit = commit_to_codename(
        root,
        "public",
        &[
            "content/blog/how-to/notes/post.typ",
            "content/blog/how-to",
            "content/blog/how-to/Notes/post.typ",
        ],
        "Refresh category",
    )
    .unwrap()
    .unwrap();
    let repo = git2::Repository::open(&mirror).unwrap();
    let tree = repo.find_commit(commit).unwrap().tree().unwrap();
    assert!(
        tree.get_path(Path::new("blog/how-to/Notes/post.typ"))
            .is_ok()
    );
    assert!(tree.get_path(Path::new("blog/how-to/notes")).is_err());

    let names: Vec<_> = fs::read_dir(mirror.join("blog/how-to"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, ["Notes"]);
    assert_eq!(
        fs::read_to_string(mirror.join("blog/how-to/Notes/post.typ")).unwrap(),
        "Current post"
    );
}
