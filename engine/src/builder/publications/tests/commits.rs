//! Exercise publication commits against temporary source files and real Git mirrors.

use super::*;
use crate::builder::publications::commits::commit_succeeded;
use sakka_content::content::published_inputs::PublishedInputOverlay;
use sakka_db::publications::PostAction;
use std::{path::Path, time::Duration};

async fn activate(
    project: &Path,
    pool: &sakka_db::Pool,
    op: &Operation,
    overlay: &PublishedInputOverlay,
) {
    let generation = BuildGeneration::begin(&project.join("public")).unwrap();
    publications::start(pool, &op.id, generation.id())
        .await
        .unwrap();
    super::posts::record(pool, generation.id(), overlay).await;
    std::fs::write(generation.path().join("index.html"), "Accepted").unwrap();
    generation.publish().unwrap();
}

#[tokio::test]
async fn a_publish_that_moves_the_address_removes_the_old_file_from_the_mirror() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path();
    let (pool, actor, first) = super::posts::fixture(project).await;
    sqlx::query("UPDATE spaces SET git_remote='mirror' WHERE slug='news'")
        .execute(&pool)
        .await
        .unwrap();
    let queue = crate::source_git::queue(
        project.to_path_buf(),
        pool.clone(),
        Duration::from_millis(10),
    );
    let (op, overlay) = super::posts::captured(&pool, &actor, &first).await;
    activate(project, &pool, &op, &overlay).await;
    let next = BuildGeneration::begin(&project.join("public")).unwrap();
    let mut succeeded = Vec::new();
    reconcile(&pool, &next, project, &mut succeeded)
        .await
        .unwrap();
    assert_eq!(succeeded.len(), 1);
    assert_eq!(succeeded[0].previous_location, None);
    commit_succeeded(Some(&queue), &pool, &succeeded).await;
    assert!(
        project
            .join(".repos/mirror/news/articles/entry.typ")
            .exists()
    );
    drop(next);

    sqlx::query(sakka_db::sq(
        "INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) SELECT post_id,2,space,category,'moved',raw_post,source_hash,created_by,created_at FROM post_document_revisions WHERE post_id=$1 AND revision=1",
    )).bind(&first.post_id).execute(&pool).await.unwrap();
    sqlx::query(sakka_db::sq(
        "UPDATE post_document_heads SET slug='moved',slug_key=$1,draft_revision=2,revision_counter=2 WHERE post_id=$2",
    )).bind(sakka_content::navigation::routes::portable_key("moved")).bind(&first.post_id).execute(&pool).await.unwrap();
    let moved = sakka_db::post_documents::get_document(&pool, &actor.reader(), &first.post_id)
        .await
        .unwrap();
    let (op, overlay) = super::posts::captured(&pool, &actor, &moved).await;
    activate(project, &pool, &op, &overlay).await;
    let next = BuildGeneration::begin(&project.join("public")).unwrap();
    let mut succeeded = Vec::new();
    reconcile(&pool, &next, project, &mut succeeded)
        .await
        .unwrap();
    assert_eq!(succeeded.len(), 1);
    assert_eq!(succeeded[0].location.slug, "moved");
    assert_eq!(succeeded[0].previous_location, Some(first.location));
    assert!(!project.join("content/news/articles/entry.typ").exists());
    commit_succeeded(Some(&queue), &pool, &succeeded).await;
    assert!(
        !project
            .join(".repos/mirror/news/articles/entry.typ")
            .exists()
    );
    assert_eq!(
        std::fs::read(project.join(".repos/mirror/news/articles/moved.typ")).unwrap(),
        std::fs::read(project.join("content/news/articles/moved.typ")).unwrap()
    );
    let history =
        sakka_git::codename_file_history(project, "mirror", "news/articles/moved.typ", 10).unwrap();
    assert!(
        history[0]
            .message
            .starts_with("Publish news/articles/moved")
    );
}

#[tokio::test]
async fn a_successful_publish_commits_the_file_once() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path();
    let (pool, actor, first) = super::posts::fixture(project).await;
    sqlx::query("UPDATE spaces SET git_remote='mirror' WHERE slug='news'")
        .execute(&pool)
        .await
        .unwrap();
    let (op, overlay) = super::posts::captured(&pool, &actor, &first).await;
    sqlx::query("UPDATE post_publication_claims SET note='  Fixed a typo  ' WHERE operation_id=$1")
        .bind(&op.id)
        .execute(&pool)
        .await
        .unwrap();
    activate(project, &pool, &op, &overlay).await;
    let next = BuildGeneration::begin(&project.join("public")).unwrap();
    let mut succeeded = Vec::new();
    reconcile(&pool, &next, project, &mut succeeded)
        .await
        .unwrap();
    assert_eq!(succeeded.len(), 1);
    assert_eq!(succeeded[0].action, PostAction::Publish);
    assert_eq!(succeeded[0].title, "Captured A");
    let queue = crate::source_git::queue(
        project.to_path_buf(),
        pool.clone(),
        Duration::from_millis(10),
    );
    commit_succeeded(Some(&queue), &pool, &succeeded).await;
    let history =
        sakka_git::codename_file_history(project, "mirror", "news/articles/entry.typ", 10).unwrap();
    assert_eq!(history.len(), 1);
    assert!(
        history[0]
            .message
            .starts_with("Publish news/articles/entry: Captured A")
    );
    assert_eq!(history[0].note.as_deref(), Some("Fixed a typo"));
    assert_eq!(
        sakka_git::codename_file_at_version(
            project,
            "mirror",
            &history[0].full_id,
            "news/articles/entry.typ"
        )
        .unwrap()
        .unwrap(),
        std::fs::read_to_string(project.join("content/news/articles/entry.typ")).unwrap()
    );
    drop(next);
    let next = BuildGeneration::begin(&project.join("public")).unwrap();
    let mut replay = Vec::new();
    reconcile(&pool, &next, project, &mut replay).await.unwrap();
    assert!(replay.is_empty());
}

#[tokio::test]
async fn a_space_without_git_makes_no_commit() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path();
    let (pool, actor, first) = super::posts::fixture(project).await;
    let (op, overlay) = super::posts::captured(&pool, &actor, &first).await;
    activate(project, &pool, &op, &overlay).await;
    let next = BuildGeneration::begin(&project.join("public")).unwrap();
    let mut succeeded = Vec::new();
    reconcile(&pool, &next, project, &mut succeeded)
        .await
        .unwrap();
    assert_eq!(succeeded.len(), 1);
    let queue = crate::source_git::queue(
        project.to_path_buf(),
        pool.clone(),
        Duration::from_millis(10),
    );
    commit_succeeded(Some(&queue), &pool, &succeeded).await;
    assert!(!project.join(".repos").exists());
}

#[tokio::test]
async fn a_failing_commit_does_not_fail_the_publication() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path();
    let (pool, actor, first) = super::posts::fixture(project).await;
    sqlx::query("UPDATE spaces SET git_remote='mirror' WHERE slug='news'")
        .execute(&pool)
        .await
        .unwrap();
    let (op, overlay) = super::posts::captured(&pool, &actor, &first).await;
    activate(project, &pool, &op, &overlay).await;
    std::fs::write(project.join(".repos"), "").unwrap();
    let queue = crate::source_git::queue(
        project.to_path_buf(),
        pool.clone(),
        Duration::from_millis(10),
    );
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        let next = BuildGeneration::begin(&project.join("public")).unwrap();
        let mut succeeded = Vec::new();
        reconcile(&pool, &next, project, &mut succeeded)
            .await
            .unwrap();
        assert_eq!(succeeded.len(), 1);
        commit_succeeded(Some(&queue), &pool, &succeeded).await;
    })
    .await
    .unwrap();
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
    assert!(project.join(".repos").is_file());
}

#[tokio::test]
async fn a_failing_build_still_commits_a_publication_it_recovered() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path();
    let (pool, actor, first) = super::posts::fixture(project).await;
    sqlx::query("UPDATE spaces SET git_remote='mirror' WHERE slug='news'")
        .execute(&pool)
        .await
        .unwrap();
    let (op, overlay) = super::posts::captured(&pool, &actor, &first).await;
    activate(project, &pool, &op, &overlay).await;
    let commits = crate::source_git::queue(
        project.to_path_buf(),
        pool.clone(),
        Duration::from_millis(10),
    );
    let queue =
        crate::builder::BuildQueue::new(project.to_path_buf(), project.join("public"), pool);
    queue.set_commits(commits);
    assert!(queue.build().await.is_err());
    let history =
        sakka_git::codename_file_history(project, "mirror", "news/articles/entry.typ", 10).unwrap();
    assert_eq!(history.len(), 1);
    assert!(history[0].message.starts_with("Publish "));
}

#[tokio::test]
async fn publish_note_becomes_the_commit_body() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path();
    let (pool, actor, first) = crate::builder::publications::tests::posts::fixture(project).await;
    sqlx::query("UPDATE spaces SET git_remote='mirror' WHERE slug='news'")
        .execute(&pool)
        .await
        .unwrap();
    let result = publications::posts::enqueue_post_with(
        &pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
        publications::posts::PublishOptions {
            note: Some("  Fixed the date  "),
            ..Default::default()
        },
    )
    .await;
    assert!(result.is_ok(), "publish with note must succeed: {result:?}");
    let op = result.unwrap();
    let publications::Input::Post(input) = publications::input(&pool, &op).await.unwrap() else {
        panic!()
    };
    let overlay = publications::posts::list_published_inputs(&pool, Some(&input))
        .await
        .unwrap();
    activate(project, &pool, &op, &overlay).await;
    let next = BuildGeneration::begin(&project.join("public")).unwrap();
    let mut succeeded = Vec::new();
    reconcile(&pool, &next, project, &mut succeeded)
        .await
        .unwrap();
    assert_eq!(succeeded.len(), 1);
    let queue = crate::source_git::queue(
        project.to_path_buf(),
        pool.clone(),
        Duration::from_millis(10),
    );
    commit_succeeded(Some(&queue), &pool, &succeeded).await;
    let history =
        sakka_git::codename_file_history(project, "mirror", "news/articles/entry.typ", 10).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].note.as_deref(), Some("Fixed the date"));
    assert_eq!(
        history[0].message,
        "Publish news/articles/entry: Captured A"
    );
}
