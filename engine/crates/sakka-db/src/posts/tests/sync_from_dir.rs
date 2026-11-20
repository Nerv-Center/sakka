//! Directory sync and contributor reconciliation for the post index.
use super::*;

fn write_post(dir: &std::path::Path, space: &str, category: &str, slug: &str, title: &str) {
    let cat_dir = dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&cat_dir).unwrap();
    let content = format!(
        "---\ntitle = \"{}\"\ndate = \"2026-01-01\"\n---\n\nBody.\n",
        title
    );
    std::fs::write(cat_dir.join(format!("{}.typ", slug)), content).unwrap();
}

#[tokio::test]
async fn test_sync_from_dir() {
    let tmp = TempDir::new().unwrap();
    let pool = test_database().await;

    write_post(tmp.path(), "blog", "posts", "alpha", "Alpha Post");
    write_post(tmp.path(), "blog", "posts", "beta", "Beta Post");

    let content_dir = tmp.path().join("content");
    sync_from_dir(&pool, &content_dir).await.unwrap();

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(rows.len(), 2);
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    assert!(titles.contains(&"Alpha Post"));
    assert!(titles.contains(&"Beta Post"));
}

#[tokio::test]
async fn test_sync_deletes_removed_files() {
    let tmp = TempDir::new().unwrap();
    let pool = test_database().await;

    write_post(tmp.path(), "blog", "posts", "keep", "Keep");
    write_post(tmp.path(), "blog", "posts", "gone", "Gone");

    let content_dir = tmp.path().join("content");
    sync_from_dir(&pool, &content_dir).await.unwrap();
    assert_eq!(list_all(&pool, 1000, 0).await.unwrap().len(), 2);

    // Remove one file
    std::fs::remove_file(tmp.path().join("content/blog/posts/gone.typ")).unwrap();
    sync_from_dir(&pool, &content_dir).await.unwrap();

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].slug, "keep");
}

// ── Sync behaviour ─────────────────────────────────────────────────────────

/// Running sync twice on an unchanged directory must not duplicate rows.
#[tokio::test]
async fn test_sync_is_idempotent() {
    let tmp = TempDir::new().unwrap();
    let pool = test_database().await;

    write_post(tmp.path(), "blog", "posts", "alpha", "Alpha");
    let content_dir = tmp.path().join("content");

    sync_from_dir(&pool, &content_dir).await.unwrap();
    sync_from_dir(&pool, &content_dir).await.unwrap();

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(rows.len(), 1, "idempotent sync must not duplicate rows");
}

/// Files whose mtime hasn't changed since the last sync must NOT be
/// re-parsed.  We verify this by corrupting the DB row and checking it
/// is not restored by the second sync.
#[tokio::test]
async fn test_sync_skips_unchanged_files() {
    let tmp = TempDir::new().unwrap();
    let pool = test_database().await;

    write_post(tmp.path(), "blog", "posts", "stable", "Stable");
    let content_dir = tmp.path().join("content");
    sync_from_dir(&pool, &content_dir).await.unwrap();

    // Corrupt the DB row without touching the file.
    sqlx::query("UPDATE posts SET title = 'Corrupted' WHERE slug = 'stable'")
        .execute(&pool)
        .await
        .unwrap();

    // Second sync — file mtime is identical, row must NOT be re-parsed.
    sync_from_dir(&pool, &content_dir).await.unwrap();

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(
        rows[0].title, "Corrupted",
        "unchanged file must be skipped (mtime-based optimization)"
    );
}

/// A file that is rewritten after the last sync must be re-parsed and the
/// DB row updated.
#[tokio::test]
async fn test_sync_reparsed_after_file_change() {
    let tmp = TempDir::new().unwrap();
    let pool = test_database().await;

    write_post(tmp.path(), "blog", "posts", "article", "Original Title");
    let content_dir = tmp.path().join("content");
    sync_from_dir(&pool, &content_dir).await.unwrap();

    // Give the OS enough time to record a distinct mtime.
    std::thread::sleep(std::time::Duration::from_millis(10));
    write_post(tmp.path(), "blog", "posts", "article", "Updated Title");

    sync_from_dir(&pool, &content_dir).await.unwrap();

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(
        rows[0].title, "Updated Title",
        "modified file must be re-synced"
    );
}

// ── Bug reproduction: restore without DB upsert leaves stale index ────────

/// Simulates the git restore bug: file content changes on disk but
/// sync_from_dir skips it because file_mtime in the DB matches the
/// *previous* write (no upsert was called after restore).
///
/// This proves that if you update a file's content WITHOUT calling
/// upsert(), the next sync_from_dir silently skips it when the mtime
/// happens to match (which occurs when the restore + commit happen
/// within the same filesystem mtime granularity window).
#[tokio::test]
async fn test_restore_without_upsert_leaves_stale_db() {
    let pool = test_database().await;
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    // 1. Write original post and sync into DB
    write_post(root, "blog", "general", "mypost", "Original Title");
    sync_from_dir(&pool, &root.join("content")).await.unwrap();

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Original Title");
    let original_mtime = rows[0].file_mtime;

    // 2. Simulate git restore: overwrite the file with different content
    //    but preserve the same mtime (mimicking a fast restore where the
    //    filesystem clock hasn't ticked).
    write_post(root, "blog", "general", "mypost", "Restored Title");
    let post_path = root.join("content/blog/general/mypost.typ");
    // Force the mtime to match what's already in the DB
    let mtime_system =
        std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(original_mtime as u64);
    filetime::set_file_mtime(
        &post_path,
        filetime::FileTime::from_system_time(mtime_system),
    )
    .unwrap();

    // 3. Run sync_from_dir again — this is what happens on next server
    //    restart. Because mtime matches, the file is SKIPPED.
    sync_from_dir(&pool, &root.join("content")).await.unwrap();

    // 4. DB still has the OLD title — this is the bug.
    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].title, "Original Title",
        "BUG CONFIRMED: sync_from_dir skipped the restored file because \
         mtime matched, leaving stale metadata in the DB index"
    );

    // 5. THE FIX: calling upsert (as the restore handler now does)
    //    immediately syncs the DB, regardless of mtime.
    let raw = std::fs::read_to_string(&post_path).unwrap();
    let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(&raw).unwrap();
    let row = row_from_fm("blog", "general", "mypost", &fm, &post_path, None);
    upsert(&pool, &row).await.unwrap();

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(
        rows[0].title, "Restored Title",
        "After explicit upsert, the DB reflects the restored content"
    );
}

// ── Bug reproduction: cross-space category move leaves stale space ─────

/// When deleting a category and moving posts to a different space,
/// move_category_posts only updates the `category` column — the `space`
/// column stays as the source space. The files are on disk in the target
/// space but the DB still points to the old space.
#[tokio::test]
async fn test_cross_space_move_leaves_stale_space() {
    let pool = test_database().await;
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    // Create posts in space1/recipes
    write_post(root, "space1", "recipes", "post-a", "Post A");
    write_post(root, "space1", "recipes", "post-b", "Post B");
    sync_from_dir(&pool, &root.join("content")).await.unwrap();

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|r| r.space == "space1" && r.category == "recipes")
    );

    // Simulate cross-space move: move posts from space1/recipes → space2/general
    move_category_posts(&pool, "space1", "recipes", "space2", "general")
        .await
        .unwrap();

    // After fix: both space AND category are updated
    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(rows.len(), 2);
    for row in &rows {
        assert_eq!(row.category, "general", "category should be updated");
        assert_eq!(
            row.space, "space2",
            "space column must be updated to target space after cross-space move"
        );
    }
}

/// Same-space category move should update category but keep the space.
#[tokio::test]
async fn test_same_space_move_preserves_space() {
    let pool = test_database().await;
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    write_post(root, "blog", "recipes", "post-a", "Post A");
    sync_from_dir(&pool, &root.join("content")).await.unwrap();

    move_category_posts(&pool, "blog", "recipes", "blog", "general")
        .await
        .unwrap();

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].space, "blog");
    assert_eq!(rows[0].category, "general");
}

#[tokio::test]
async fn sync_from_dir_writes_contributors_from_codename_repo() {
    use std::process::Command;

    let pool = crate::test_support::pool().await;
    let td = tempfile::tempdir().unwrap();
    let project = td.path();

    // Create the space row WITH a codename so the lookup finds it.
    let space_row = crate::spaces::SpaceRow {
        slug: "docs".into(),
        name: "Docs".into(),
        description: None,
        theme: None,
        space_type: "wiki".into(),
        layout: None,
        sections_json: None,
        cover: None,
        cover_remix_id: None,
        visibility: sakka_content::content::space_visibility::SpaceVisibility::Public,
        default_visibility: None,
        default_license: None,
        sort_order: 0,
        backend_name: None,
        git_remote: Some("test-codename".into()),
        cover_video: None,
        card_label: None,
        accent_color: None,
        card_source: None,
        card_animation: None,
    };
    crate::spaces::insert(&pool, &space_row).await.unwrap();

    // Create the post on disk so sync's filesystem walk picks it up.
    let content_dir = project.join("content");
    let post_dir = content_dir.join("docs").join("general");
    std::fs::create_dir_all(&post_dir).unwrap();
    let post_path = post_dir.join("hello.typ");
    std::fs::write(
        &post_path,
        "---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\n---\nbody\n",
    )
    .unwrap();

    // Set up the codename repo at .repos/test-codename/ with the same post,
    // committed by three different authors.
    let repo_path = project.join(".repos").join("test-codename");
    std::fs::create_dir_all(&repo_path).unwrap();
    let inner_post_dir = repo_path.join("docs").join("general");
    std::fs::create_dir_all(&inner_post_dir).unwrap();
    let inner_post_path = inner_post_dir.join("hello.typ");

    let git = |args: &[&str]| {
        let status = Command::new("git")
            .args(args)
            .current_dir(&repo_path)
            .status()
            .expect("git command should run");
        assert!(status.success(), "git {:?} failed", args);
    };

    git(&["init", "-q"]);
    git(&["config", "user.name", "Sakka CMS"]);
    git(&["config", "user.email", "sakka@localhost"]);
    git(&["config", "commit.gpgsign", "false"]);

    // Commit 1: Alice (external).
    std::fs::write(&inner_post_path, "---\ntitle = \"Hello\"\n---\nfirst\n").unwrap();
    git(&["add", "."]);
    git(&[
        "-c",
        "user.name=Alice",
        "-c",
        "user.email=alice@external.com",
        "commit",
        "-q",
        "-m",
        "initial",
    ]);

    // Commit 2: Sakka CMS (must be filtered out).
    std::fs::write(&inner_post_path, "---\ntitle = \"Hello\"\n---\nsecond\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "sakka edit"]);

    // Commit 3: Bob (external).
    std::fs::write(&inner_post_path, "---\ntitle = \"Hello\"\n---\nthird\n").unwrap();
    git(&["add", "."]);
    git(&[
        "-c",
        "user.name=Bob",
        "-c",
        "user.email=bob@external.com",
        "commit",
        "-q",
        "-m",
        "follow-up",
    ]);

    sync_from_dir(&pool, &content_dir).await.unwrap();

    let rows = crate::post_contributors::list_for_post(&pool, "docs", "general", "hello")
        .await
        .unwrap();
    let identities: Vec<&str> = rows.iter().map(|r| r.identity.as_str()).collect();

    assert!(
        identities.contains(&"alice@external.com"),
        "alice should be tracked: got {:?}",
        identities
    );
    assert!(
        identities.contains(&"bob@external.com"),
        "bob should be tracked: got {:?}",
        identities
    );
    assert!(
        !identities.contains(&"sakka@localhost"),
        "Sakka CMS marker must be skipped: got {:?}",
        identities
    );

    // Also verify edit_count and timestamps survive the aggregation.
    let alice = rows
        .iter()
        .find(|r| r.identity == "alice@external.com")
        .unwrap();
    assert_eq!(alice.edit_count, 1, "alice committed once");
    let bob = rows
        .iter()
        .find(|r| r.identity == "bob@external.com")
        .unwrap();
    assert_eq!(bob.edit_count, 1, "bob committed once");
    assert!(
        bob.last_seen >= alice.last_seen,
        "bob's commit is newer than alice's: alice.last_seen={}, bob.last_seen={}",
        alice.last_seen,
        bob.last_seen
    );
}

#[tokio::test]
async fn sync_from_dir_skips_contributor_reconciliation_for_local_only_spaces() {
    let pool = crate::test_support::pool().await;
    let td = tempfile::tempdir().unwrap();
    let project = td.path();

    // Space with NO codename (git_remote = None).
    let space_row = crate::spaces::SpaceRow {
        slug: "personal".into(),
        name: "Personal".into(),
        description: None,
        theme: None,
        space_type: "wiki".into(),
        layout: None,
        sections_json: None,
        cover: None,
        cover_remix_id: None,
        visibility: sakka_content::content::space_visibility::SpaceVisibility::Private,
        default_visibility: None,
        default_license: None,
        sort_order: 0,
        backend_name: None,
        git_remote: None, // <-- no codename
        cover_video: None,
        card_label: None,
        accent_color: None,
        card_source: None,
        card_animation: None,
    };
    crate::spaces::insert(&pool, &space_row).await.unwrap();

    let content_dir = project.join("content");
    let post_dir = content_dir.join("personal").join("general");
    std::fs::create_dir_all(&post_dir).unwrap();
    std::fs::write(
        post_dir.join("note.typ"),
        "---\ntitle = \"Note\"\ndate = \"2026-01-01\"\n---\nbody\n",
    )
    .unwrap();

    sync_from_dir(&pool, &content_dir).await.unwrap();

    let rows = crate::post_contributors::list_for_post(&pool, "personal", "general", "note")
        .await
        .unwrap();
    assert_eq!(
        rows.len(),
        0,
        "local-only spaces should have no contributor rows from sync; got {:?}",
        rows
    );
}
