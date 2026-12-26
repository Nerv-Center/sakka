//! Builds retry stale public input without losing the queued publication.
//! Real temporary projects exercise activation and the bounded retry limit.

use crate::api::auth::credential_race_tests::install;
use crate::builder::BuildQueue;
use crate::builder::publications::tests::file_edits::{fixture, page};
use axum::http::StatusCode;
use sakka_content::content::source_envelope::SourceEnvelope;
use sakka_db::post_documents::{self, CreateFromFileRequest, PostLocation, SaveKind, SaveMode};
use sakka_db::publications::{self, posts::enqueue_post};
use std::fs;
use tokio::time::timeout;

#[tokio::test]
async fn a_concurrent_first_save_during_a_build_still_publishes() {
    let (tmp, pool, actor, first) = fixture().await;
    let project = tmp.path();
    let text = "---\ntitle='Legacy'\ndate='2026-10-27'\n---\nLegacy body";
    fs::write(project.join("content/news/articles/legacy.typ"), text).unwrap();
    sakka_db::posts::sync_from_dir(&pool, &project.join("content"))
        .await
        .unwrap();
    // An author may only first-save a file post they own.
    sqlx::query(sakka_db::sq(
        "UPDATE posts SET author_id=$1 WHERE slug='legacy'",
    ))
    .bind(actor.user_id)
    .execute(&pool)
    .await
    .unwrap();
    let op = enqueue_post(
        &pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let (started, resume) = install("build-before-public-guard", &project.to_string_lossy());
    let queue = BuildQueue::new(project.into(), project.join("public"), pool.clone());
    let build = tokio::spawn({
        let queue = queue.clone();
        async move { queue.build().await }
    });
    timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    post_documents::create_from_file(
        &pool,
        actor.grant(),
        CreateFromFileRequest {
            location: PostLocation {
                space: "news".into(),
                category: "articles".into(),
                slug: "legacy".into(),
            },
            file_raw: text.into(),
            expected_source_hash: post_documents::source_hash(text),
            document: SourceEnvelope::parse(text.into()).unwrap().draft(),
            mode: SaveMode {
                kind: SaveKind::Explicit,
                edit_session: None,
                schedule_version: None,
            },
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap();
    resume.send(()).unwrap();
    timeout(sakka_db::test_support::HANG_LIMIT, build)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(queue.attempts(), 2);
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
    assert_eq!(page(project, "entry").await.0, StatusCode::OK);
    assert_eq!(page(project, "legacy").await.0, StatusCode::OK);
}

#[tokio::test]
async fn a_build_that_keeps_seeing_changes_fails_after_three_attempts() {
    let (tmp, pool, actor, first) = fixture().await;
    let project = tmp.path();
    let op = enqueue_post(
        &pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let mut gate = install("build-before-public-guard", &project.to_string_lossy());
    let queue = BuildQueue::new(project.into(), project.join("public"), pool.clone());
    let build = tokio::spawn({
        let queue = queue.clone();
        async move { queue.build().await }
    });
    for attempt in 1..=3 {
        let (started, resume) = gate;
        timeout(sakka_db::test_support::HANG_LIMIT, started)
            .await
            .unwrap()
            .unwrap();
        let next =
            (attempt < 3).then(|| install("build-before-public-guard", &project.to_string_lossy()));
        sqlx::query("UPDATE public_build_state SET revision=revision+1 WHERE id=1")
            .execute(&pool)
            .await
            .unwrap();
        resume.send(()).unwrap();
        if let Some(next) = next {
            gate = next;
        } else {
            break;
        }
    }
    let error = timeout(sakka_db::test_support::HANG_LIMIT, build)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Public content changed during this build")
    );
    assert_eq!(queue.attempts(), 3);
    let failed = publications::get(&pool, &op.id).await.unwrap().unwrap();
    assert_eq!(failed.status, "failed");
    assert_eq!(
        failed.details.as_deref(),
        Some("Site build failed before activation. Check the server logs and publish again.")
    );
}

#[tokio::test]
async fn other_build_errors_are_not_retried() {
    let (tmp, pool, actor, first) = fixture().await;
    let project = tmp.path();
    fs::write(
        project.join("content/news/articles/broken.typ"),
        "---\ntitle='Broken'\ndate='2026-10-27'\n---\n#this-function-does-not-exist()",
    )
    .unwrap();
    sakka_db::posts::sync_from_dir(&pool, &project.join("content"))
        .await
        .unwrap();
    let op = enqueue_post(
        &pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let queue = BuildQueue::new(project.into(), project.join("public"), pool.clone());
    let build = tokio::spawn({
        let queue = queue.clone();
        async move { queue.build().await }
    });
    let error = timeout(sakka_db::test_support::HANG_LIMIT, build)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert!(error.to_string().contains("Failed to compile"));
    assert_eq!(queue.attempts(), 1);
    let failed = publications::get(&pool, &op.id).await.unwrap().unwrap();
    assert_eq!(failed.status, "failed");
    assert_eq!(
        failed.details.as_deref(),
        Some("Site build failed before activation. Check the server logs and publish again.")
    );
    // The failed publication may have been the cause, so the next build counts
    // as the first one. That build has none left and would fail every time.
    assert_eq!(queue.last_started(), None);
    queue.build().await.unwrap_err();
    assert!(queue.last_started().is_some());
}
