//! Git repository operations and version history regressions.

use super::*;
use std::sync::{Arc, Barrier};
use tempfile::TempDir;

mod mirror;
mod mutation_store;
mod queue;

/// Longest wait for a call that a test only expects to finish: a call that
/// never returns fails the test after this long. It does not measure speed,
/// which depends on the machine and its load; a test that checks speed uses
/// its own bound. Same value as `sakka_db::test_support::HANG_LIMIT`.
pub(crate) const HANG_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

/// Set up a minimal git repo with themes directory and an initial template.
/// Root repo tracks themes/* and lib/* (NOT content — that's in codename repos).
fn setup_project(tmp: &Path) {
    // Create theme structure (root repo tracks themes/)
    let theme_dir = tmp.join("themes").join("default");
    std::fs::create_dir_all(&theme_dir).unwrap();
    std::fs::write(
        theme_dir.join("layout.html"),
        "<html><body>{{ content }}</body></html>\n",
    )
    .unwrap();

    // sakka.toml so git is enabled
    std::fs::write(
        tmp.join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"\"\n\n[git]\nenabled = true\n",
    )
    .unwrap();

    // Initialize repo with initial commit
    commit_content(tmp, "Initial content").unwrap();
}

#[test]
fn sequential_commits_all_recorded() {
    let tmp = TempDir::new().unwrap();
    setup_project(tmp.path());

    let file_path = tmp.path().join("themes/default/layout.html");

    for i in 0..10 {
        std::fs::write(
            &file_path,
            format!("<html><body>Version {}</body></html>\n", i),
        )
        .unwrap();
        let result = commit_content(tmp.path(), &format!("Update #{}", i));
        assert!(result.is_ok(), "Commit #{} failed: {:?}", i, result.err());
        assert!(result.unwrap().is_some(), "Commit #{} had no changes", i);
    }

    let repo = Repository::open(tmp.path()).unwrap();
    let count = count_commits(&repo);
    assert!(count >= 11, "Expected at least 11 commits, got {}", count);

    let history = file_history(tmp.path(), "themes/default/layout.html", 100).unwrap();
    assert_eq!(
        history.len(),
        11,
        "Expected 11 file-level changes (1 create + 10 updates), got {}",
        history.len()
    );
}

#[test]
fn concurrent_commits_no_corruption() {
    let tmp = TempDir::new().unwrap();
    setup_project(tmp.path());

    let n_threads = 8;
    let barrier = Arc::new(Barrier::new(n_threads));
    let project_dir = tmp.path().to_path_buf();

    let handles: Vec<_> = (0..n_threads)
        .map(|i| {
            let barrier = Arc::clone(&barrier);
            let dir = project_dir.clone();
            std::thread::spawn(move || {
                // Each thread creates its own file to avoid write conflicts
                let file_path = dir
                    .join("themes/default")
                    .join(format!("partial-{}.html", i));
                std::fs::write(&file_path, format!("<div>Thread {} content</div>\n", i)).unwrap();

                // Synchronize all threads to commit at the same time
                barrier.wait();

                commit_content(&dir, &format!("Thread {} commit", i))
            })
        })
        .collect();

    let mut successes = 0;
    let mut errors = 0;

    for handle in handles {
        match handle.join().unwrap() {
            Ok(Some(_)) => successes += 1,
            Ok(None) => {} // no changes (another thread already committed this)
            Err(_) => errors += 1,
        }
    }

    // At least some commits should succeed
    assert!(successes > 0, "No concurrent commits succeeded");

    // Verify the repo is not corrupted — we can still open it and read history
    let repo = Repository::open(tmp.path()).unwrap();
    let head = repo.head().unwrap();
    let _commit = head.peel_to_commit().unwrap();
    let _tree = _commit.tree().unwrap();

    // All post files should exist on disk
    for i in 0..n_threads {
        let path = project_dir
            .join("themes/default")
            .join(format!("partial-{}.html", i));
        assert!(
            path.exists(),
            "partial-{}.html missing after concurrent commits",
            i
        );
    }

    // The repo should be in a valid state — history should be walkable
    let total = count_commits(&repo);
    assert!(total >= 2, "Expected at least 2 commits, got {}", total);

    eprintln!(
        "Concurrent commit results: {} successes, {} errors, {} total commits",
        successes, errors, total
    );
}

#[test]
fn concurrent_updates_same_file() {
    // This is the dangerous case: multiple threads modifying the same file simultaneously
    let tmp = TempDir::new().unwrap();
    setup_project(tmp.path());

    let n_threads = 5;
    let barrier = Arc::new(Barrier::new(n_threads));
    let project_dir = tmp.path().to_path_buf();

    let handles: Vec<_> = (0..n_threads)
        .map(|i| {
            let barrier = Arc::clone(&barrier);
            let dir = project_dir.clone();
            std::thread::spawn(move || {
                let file_path = dir.join("themes/default/layout.html");
                std::fs::write(
                    &file_path,
                    format!("<html><body>Version from thread {}</body></html>\n", i),
                )
                .unwrap();

                barrier.wait();

                commit_content(&dir, &format!("Thread {} update", i))
            })
        })
        .collect();

    let mut successes = 0;
    let mut errors = 0;

    for handle in handles {
        match handle.join().unwrap() {
            Ok(Some(_)) => successes += 1,
            Ok(None) => {} // no diff vs HEAD
            Err(_) => errors += 1,
        }
    }

    // Verify repo integrity — this is the key assertion
    let repo = Repository::open(tmp.path()).unwrap();
    let head = repo.head().unwrap();
    let commit = head.peel_to_commit().unwrap();
    let tree = commit.tree().unwrap();

    // Tree must be valid and contain the file
    assert!(
        tree.get_path(Path::new("themes/default/layout.html"))
            .is_ok(),
        "layout.html missing from HEAD tree after concurrent updates"
    );

    // The file on disk should have content from one of the threads
    let content = std::fs::read_to_string(project_dir.join("themes/default/layout.html")).unwrap();
    assert!(
        content.contains("Version from thread"),
        "File content corrupted: {}",
        content
    );

    eprintln!(
        "Same-file concurrent results: {} successes, {} errors",
        successes, errors
    );
}

#[test]
fn commit_no_changes_returns_none() {
    let tmp = TempDir::new().unwrap();
    setup_project(tmp.path());

    // Commit again without changing anything
    let result = commit_content(tmp.path(), "No-op commit").unwrap();
    assert!(result.is_none(), "Expected None for no-change commit");
}

#[test]
fn squash_collapses_consecutive_edits() {
    let tmp = TempDir::new().unwrap();
    setup_project(tmp.path());

    let file_path = tmp.path().join("themes/default/layout.html");
    let rel_path = "themes/default/layout.html";

    for i in 0..5 {
        std::fs::write(&file_path, format!("<html>Edit {}</html>\n", i)).unwrap();
        commit_content(tmp.path(), &format!("Draft save #{}", i)).unwrap();
    }

    let repo = Repository::open(tmp.path()).unwrap();
    let before_count = count_commits(&repo);
    drop(repo);

    std::fs::write(&file_path, "<html>Published!</html>\n").unwrap();
    let result = squash_post_commits(tmp.path(), rel_path, "Publish theme");
    assert!(result.is_ok(), "Squash failed: {:?}", result.err());

    let repo = Repository::open(tmp.path()).unwrap();
    let after_count = count_commits(&repo);

    assert!(
        after_count < before_count,
        "Squash should reduce commit count: before={}, after={}",
        before_count,
        after_count
    );
}

#[test]
fn file_diff_rejects_an_invalid_path_instead_of_showing_every_file() {
    let tmp = TempDir::new().unwrap();
    setup_project(tmp.path());
    let repo = Repository::open(tmp.path()).unwrap();
    let head = repo
        .head()
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id()
        .to_string();

    let lines = file_diff(tmp.path(), &head, "themes/default/layout.html").unwrap();
    assert!(!lines.is_empty());
    assert!(file_diff(tmp.path(), &head, "themes/\0layout.html").is_err());
}

#[test]
fn file_history_returns_correct_entries() {
    let tmp = TempDir::new().unwrap();
    setup_project(tmp.path());

    let file_path = tmp.path().join("themes/default/layout.html");

    for i in 0..3 {
        std::fs::write(&file_path, format!("<html>Revision {}</html>\n", i)).unwrap();
        commit_content(tmp.path(), &format!("Update: rev{}", i)).unwrap();
    }

    let history = file_history(tmp.path(), "themes/default/layout.html", 100).unwrap();

    assert_eq!(
        history.len(),
        4,
        "Expected 4 history entries, got {}",
        history.len()
    );

    let messages: Vec<&str> = history.iter().map(|e| e.message.as_str()).collect();
    assert!(
        messages.iter().any(|m| m.contains("rev0")),
        "rev0 missing from {:?}",
        messages
    );
    assert!(
        messages.iter().any(|m| m.contains("rev1")),
        "rev1 missing from {:?}",
        messages
    );
    assert!(
        messages.iter().any(|m| m.contains("rev2")),
        "rev2 missing from {:?}",
        messages
    );
}

#[test]
fn file_at_version_roundtrip() {
    let tmp = TempDir::new().unwrap();
    setup_project(tmp.path());

    let file_path = tmp.path().join("themes/default/layout.html");
    let original = std::fs::read_to_string(&file_path).unwrap();

    std::fs::write(&file_path, "<html>Modified</html>\n").unwrap();
    commit_content(tmp.path(), "Modify layout").unwrap();

    let history = file_history(tmp.path(), "themes/default/layout.html", 100).unwrap();
    assert!(history.len() >= 2);

    let initial = history
        .iter()
        .find(|e| e.message.contains("Initial"))
        .unwrap();
    let old_version =
        file_at_version(tmp.path(), &initial.full_id, "themes/default/layout.html").unwrap();

    assert_eq!(old_version.unwrap(), original);
}

// --- Codename repo tests ---

#[test]
fn commit_to_codename_creates_repo_and_commits() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    let content_dir = root.join("content/blog/general");
    std::fs::create_dir_all(&content_dir).unwrap();
    std::fs::write(
        content_dir.join("hello.typ"),
        "#set page(paper: \"a4\")\nHello",
    )
    .unwrap();

    let result = commit_to_codename(
        root,
        "public",
        &["content/blog/general/hello.typ"],
        "Create hello post",
    )
    .unwrap();

    assert!(result.is_some());
    assert!(root.join(".repos/public/blog/general/hello.typ").exists());

    let history = codename_file_history(root, "public", "blog/general/hello.typ", 10).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].message, "Create hello post");
}

#[test]
fn commit_to_codename_no_changes_returns_none() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    let content_dir = root.join("content/blog/general");
    std::fs::create_dir_all(&content_dir).unwrap();
    std::fs::write(content_dir.join("hello.typ"), "Hello").unwrap();

    commit_to_codename(root, "public", &["content/blog/general/hello.typ"], "First").unwrap();

    let result = commit_to_codename(
        root,
        "public",
        &["content/blog/general/hello.typ"],
        "No change",
    )
    .unwrap();

    assert!(result.is_none());
}

#[test]
fn full_mirror_space_copies_recursively() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    let blog = root.join("content/blog/general");
    std::fs::create_dir_all(&blog).unwrap();
    std::fs::write(blog.join("a.typ"), "Post A").unwrap();
    std::fs::write(blog.join("b.typ"), "Post B").unwrap();

    let tutorials = root.join("content/blog/tutorials");
    std::fs::create_dir_all(&tutorials).unwrap();
    std::fs::write(tutorials.join("c.typ"), "Post C").unwrap();

    full_mirror_space(root, "public", "blog").unwrap();

    assert!(root.join(".repos/public/blog/general/a.typ").exists());
    assert!(root.join(".repos/public/blog/general/b.typ").exists());
    assert!(root.join(".repos/public/blog/tutorials/c.typ").exists());
}

#[test]
fn mirror_handles_file_deletion() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    let content_dir = root.join("content/blog/general");
    std::fs::create_dir_all(&content_dir).unwrap();
    std::fs::write(content_dir.join("hello.typ"), "Hello").unwrap();

    commit_to_codename(
        root,
        "public",
        &["content/blog/general/hello.typ"],
        "Create",
    )
    .unwrap();
    assert!(root.join(".repos/public/blog/general/hello.typ").exists());

    std::fs::remove_file(content_dir.join("hello.typ")).unwrap();
    commit_to_codename(
        root,
        "public",
        &["content/blog/general/hello.typ"],
        "Delete",
    )
    .unwrap();
    assert!(!root.join(".repos/public/blog/general/hello.typ").exists());
}

#[test]
fn owner_history_stops_at_reused_path_and_requires_matching_working_copy() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let path = root.join("content/blog/general/reused.typ");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let changed = ["content/blog/general/reused.typ"];

    std::fs::write(&path, "Private predecessor").unwrap();
    let old = commit_to_codename(root, "public", &changed, "Old post")
        .unwrap()
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    commit_to_codename(root, "public", &changed, "Delete old post")
        .unwrap()
        .unwrap();
    std::fs::write(&path, "New public post").unwrap();
    let new = commit_to_codename(root, "public", &changed, "New post")
        .unwrap()
        .unwrap();
    std::fs::write(&path, "Edited public post").unwrap();
    let edit = commit_to_codename(root, "public", &changed, "Edit new post")
        .unwrap()
        .unwrap();

    let full = codename_file_history(root, "public", "blog/general/reused.typ", 10).unwrap();
    assert!(full.iter().any(|entry| entry.full_id == old.to_string()));
    let active =
        codename_file_history_current_incarnation(root, "public", "blog/general/reused.typ", 10)
            .unwrap();
    assert_eq!(active.len(), 2);
    assert_eq!(active[0].full_id, edit.to_string());
    assert_eq!(active[1].full_id, new.to_string());
    assert!(!active.iter().any(|entry| entry.full_id == old.to_string()));

    std::fs::write(&path, "Uncommitted replacement").unwrap();
    assert!(
        codename_file_history_current_incarnation(root, "public", "blog/general/reused.typ", 10)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn codename_restore_writes_to_both_locations() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    let content_dir = root.join("content/blog/general");
    std::fs::create_dir_all(&content_dir).unwrap();
    std::fs::write(content_dir.join("hello.typ"), "Version 1").unwrap();

    let oid = commit_to_codename(root, "pub", &["content/blog/general/hello.typ"], "V1")
        .unwrap()
        .unwrap();

    std::fs::write(content_dir.join("hello.typ"), "Version 2").unwrap();
    commit_to_codename(root, "pub", &["content/blog/general/hello.typ"], "V2").unwrap();

    let short_id = format!("{}", oid);
    codename_restore_file(root, "pub", &short_id, "content/blog/general/hello.typ").unwrap();

    assert_eq!(
        std::fs::read_to_string(content_dir.join("hello.typ")).unwrap(),
        "Version 1"
    );
    assert_eq!(
        std::fs::read_to_string(root.join(".repos/pub/blog/general/hello.typ")).unwrap(),
        "Version 1"
    );
}

#[test]
fn two_codenames_independent() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    let c1 = root.join("content/blog/general");
    std::fs::create_dir_all(&c1).unwrap();
    std::fs::write(c1.join("a.typ"), "A").unwrap();

    let c2 = root.join("content/wiki/general");
    std::fs::create_dir_all(&c2).unwrap();
    std::fs::write(c2.join("b.typ"), "B").unwrap();

    let r1 = commit_to_codename(root, "public", &["content/blog/general/a.typ"], "Blog post");
    let r2 = commit_to_codename(
        root,
        "private",
        &["content/wiki/general/b.typ"],
        "Wiki page",
    );

    assert!(r1.unwrap().is_some());
    assert!(r2.unwrap().is_some());

    // Each repo has its own history
    let h1 = codename_file_history(root, "public", "blog/general/a.typ", 10).unwrap();
    let h2 = codename_file_history(root, "private", "wiki/general/b.typ", 10).unwrap();
    assert_eq!(h1.len(), 1);
    assert_eq!(h2.len(), 1);
}

#[test]
fn codename_repo_status_works() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    // Not initialized yet
    let status = codename_repo_status(root, "public").unwrap();
    assert!(!status.initialized);

    // Create a commit
    let content_dir = root.join("content/blog/general");
    std::fs::create_dir_all(&content_dir).unwrap();
    std::fs::write(content_dir.join("a.typ"), "A").unwrap();
    commit_to_codename(root, "public", &["content/blog/general/a.typ"], "First").unwrap();

    let status = codename_repo_status(root, "public").unwrap();
    assert!(status.initialized);
    assert_eq!(status.total_versions, 1);
}

#[test]
fn migrate_untrack_content_is_idempotent() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    open_or_init(root).unwrap();

    migrate_root_repo_untrack_content(root).unwrap();

    let gitignore = std::fs::read_to_string(root.join(".gitignore")).unwrap();
    assert!(gitignore.contains("content/"));
    assert!(gitignore.contains(".repos/"));

    // Run again
    migrate_root_repo_untrack_content(root).unwrap();

    let gitignore = std::fs::read_to_string(root.join(".gitignore")).unwrap();
    assert_eq!(gitignore.matches("content/").count(), 1);
    assert_eq!(gitignore.matches(".repos/").count(), 1);
}

#[test]
fn full_codename_workflow() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    open_or_init(root).unwrap();
    migrate_root_repo_untrack_content(root).unwrap();

    let blog_dir = root.join("content/blog/general");
    std::fs::create_dir_all(&blog_dir).unwrap();
    std::fs::write(blog_dir.join("hello.typ"), "Version 1").unwrap();

    full_mirror_space(root, "public", "blog").unwrap();
    let oid1 = commit_to_codename(
        root,
        "public",
        &["content/blog/general/hello.typ"],
        "Create hello",
    )
    .unwrap();
    assert!(oid1.is_some());

    std::fs::write(blog_dir.join("hello.typ"), "Version 2").unwrap();
    let oid2 = commit_to_codename(
        root,
        "public",
        &["content/blog/general/hello.typ"],
        "Update hello",
    )
    .unwrap();
    assert!(oid2.is_some());

    let history = codename_file_history(root, "public", "blog/general/hello.typ", 10).unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].message, "Update hello");
    assert_eq!(history[1].message, "Create hello");

    // Restore to version 1
    let v1_id = &history[1].full_id;
    codename_restore_file(root, "public", v1_id, "content/blog/general/hello.typ").unwrap();

    let restored = std::fs::read_to_string(blog_dir.join("hello.typ")).unwrap();
    assert_eq!(restored, "Version 1");

    let cn_status = codename_repo_status(root, "public").unwrap();
    assert!(cn_status.initialized);
    assert!(cn_status.total_versions >= 2);
}

// -----------------------------------------------------------------------
// Regression tests — prove bugs exist BEFORE fixing
// -----------------------------------------------------------------------

/// BUG: Codename repos have no squash support. When a draft post is saved
/// 5 times then published, squash_post_commits only works on the root repo.
/// The codename repo retains all 5 individual commits instead of collapsing
/// them into one "Publish" commit.
///
/// Expected after fix: a `squash_in_codename` function collapses consecutive
/// single-file commits in a codename repo, producing 1 commit from 5 edits.
#[test]
fn regression_codename_squash_not_supported() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    let content_dir = root.join("content/blog/general");
    std::fs::create_dir_all(&content_dir).unwrap();

    // Simulate 5 draft saves
    for i in 0..5 {
        std::fs::write(content_dir.join("hello.typ"), format!("Draft edit {}", i)).unwrap();
        commit_to_codename(
            root,
            "public",
            &["content/blog/general/hello.typ"],
            &format!("Save draft {}", i),
        )
        .unwrap();
    }

    let history = codename_file_history(root, "public", "blog/general/hello.typ", 10).unwrap();
    assert_eq!(
        history.len(),
        5,
        "pre-squash: should have 5 individual commits"
    );

    // Publish: squash consecutive single-file edits into one commit
    std::fs::write(content_dir.join("hello.typ"), "Published version").unwrap();
    squash_in_codename(
        root,
        "public",
        &["content/blog/general/hello.typ"],
        "blog/general/hello.typ",
        "Publish hello",
    )
    .unwrap();

    let final_history =
        codename_file_history(root, "public", "blog/general/hello.typ", 10).unwrap();
    // The 5 draft edits collapse into 1 squashed "Publish" commit,
    // plus the initial commit (which can't be squashed into) = 2 total
    assert_eq!(
        final_history.len(),
        2,
        "codename repo squash should collapse drafts: initial + squashed publish = 2"
    );
    assert_eq!(final_history[0].message, "Publish hello");
}

#[test]
fn log_for_path_returns_per_commit_metadata() {
    let td = tempfile::tempdir().unwrap();
    let repo = Repository::init(td.path()).unwrap();

    // Initial commit with file A.
    let file_a = td.path().join("a.txt");
    std::fs::write(&file_a, "first").unwrap();
    {
        let mut idx = repo.index().unwrap();
        idx.add_path(Path::new("a.txt")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig =
            git2::Signature::new("Alice", "alice@example.com", &git2::Time::new(1000, 0)).unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
            .unwrap();
    }

    // Second commit modifying A.
    std::fs::write(&file_a, "second").unwrap();
    {
        let mut idx = repo.index().unwrap();
        idx.add_path(Path::new("a.txt")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let parent_oid = repo.head().unwrap().target().unwrap();
        let parent = repo.find_commit(parent_oid).unwrap();
        let sig =
            git2::Signature::new("Bob", "bob@example.com", &git2::Time::new(2000, 0)).unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "update", &tree, &[&parent])
            .unwrap();
    }

    let commits = log_for_path(td.path(), "a.txt").unwrap();
    assert_eq!(commits.len(), 2, "two commits touched a.txt");
    // Newest first (matches `git log` default).
    assert_eq!(commits[0].email, "bob@example.com");
    assert_eq!(commits[0].author_name, "Bob");
    assert_eq!(commits[0].timestamp, 2000);
    assert_eq!(commits[1].email, "alice@example.com");
    assert_eq!(commits[1].author_name, "Alice");
    assert_eq!(commits[1].timestamp, 1000);
}

#[test]
fn log_for_path_returns_empty_for_untracked_file() {
    let td = tempfile::tempdir().unwrap();
    let repo = Repository::init(td.path()).unwrap();
    // Make at least one commit so HEAD exists.
    let file_a = td.path().join("a.txt");
    std::fs::write(&file_a, "x").unwrap();
    let mut idx = repo.index().unwrap();
    idx.add_path(Path::new("a.txt")).unwrap();
    idx.write().unwrap();
    let tree_oid = idx.write_tree().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    let sig = git2::Signature::new("X", "x@x", &git2::Time::new(1, 0)).unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
        .unwrap();

    let commits = log_for_path(td.path(), "never-existed.txt").unwrap();
    assert_eq!(commits.len(), 0);
}

#[test]
fn file_history_prints_commit_time_as_rfc3339() {
    let td = tempfile::tempdir().unwrap();
    let repo = Repository::init(td.path()).unwrap();
    std::fs::write(td.path().join("a.txt"), "x").unwrap();
    let mut idx = repo.index().unwrap();
    idx.add_path(Path::new("a.txt")).unwrap();
    idx.write().unwrap();
    let tree = repo.find_tree(idx.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::new("X", "x@x", &git2::Time::new(1000, 0)).unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
        .unwrap();

    let history = file_history(td.path(), "a.txt", 10).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].timestamp, "1970-01-01T00:16:40+00:00");
}

/// BUG: root repo's commit_content_impl still stages content/* alongside
/// themes/* and lib/*. After the per-space-git migration, content should
/// ONLY be tracked in codename repos, not in the root repo. Any content
/// change committed via the root path leaks into root repo history.
#[test]
fn regression_root_repo_still_stages_content() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    // Init root repo
    open_or_init(root).unwrap();

    // Create a content file and a theme file
    let content_dir = root.join("content/blog/general");
    std::fs::create_dir_all(&content_dir).unwrap();
    std::fs::write(content_dir.join("post.typ"), "A post").unwrap();

    let theme_dir = root.join("themes/default");
    std::fs::create_dir_all(&theme_dir).unwrap();
    std::fs::write(theme_dir.join("layout.html"), "<html>").unwrap();

    // Commit via root repo
    let oid = commit_content(root, "Mixed commit").unwrap();
    assert!(oid.is_some());

    // Check what was committed — content should NOT appear in root repo
    let history = file_history(root, "content/blog/general/post.typ", 10).unwrap();
    assert_eq!(
        history.len(),
        0,
        "BUG: root repo should NOT track content/ — content belongs in codename repos"
    );

    // But themes should still be tracked
    let theme_history = file_history(root, "themes/default/layout.html", 10).unwrap();
    assert_eq!(
        theme_history.len(),
        1,
        "root repo should still track themes/"
    );
}
