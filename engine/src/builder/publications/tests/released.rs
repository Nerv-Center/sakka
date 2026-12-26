//! A post with a publication time that was saved in the editor is public after
//! that time, although nobody changes anything on the site.

use crate::builder::BuildQueue;
use crate::builder::publications::tests::file_edits::{fixture, page};
use axum::http::StatusCode;
use sakka_db::post_documents::PostLocation;
use sakka_db::test_support::{HANG_LIMIT, cleanup, post_from_file};

#[tokio::test]
async fn a_saved_post_is_served_after_its_time() {
    let (tmp, pool, actor, _) = fixture().await;
    let project = tmp.path();
    let queue = BuildQueue::new(project.into(), project.join("public"), pool.clone());
    queue.build().await.unwrap();
    // The time lies after that build and has come once the clock passes it.
    let built = queue.last_started().unwrap();
    let publish_at = jiff::Timestamp::from_second(built.as_second() + 1).unwrap();
    let raw =
        format!("---\ntitle='Due'\ndate='2026-10-27'\npublish_at='{publish_at}'\n---\nDue body");
    std::fs::write(project.join("content/news/articles/due.typ"), &raw).unwrap();
    sakka_db::posts::sync_from_dir(&pool, &project.join("content"))
        .await
        .unwrap();
    // An author may only first-save a file post they own.
    sqlx::query(sakka_db::sq(
        "UPDATE posts SET author_id=$1 WHERE slug='due'",
    ))
    .bind(actor.user_id)
    .execute(&pool)
    .await
    .unwrap();
    let at = PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: "due".into(),
    };
    post_from_file(&pool, actor.grant(), &at, &raw)
        .await
        .unwrap();
    while sakka_content::dates::now() < publish_at {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(page(project, "due").await.0, StatusCode::NOT_FOUND);
    let tick = || {
        let now = sakka_content::dates::now();
        let renames = crate::media_renames::MediaRenames::default();
        let (pool, queue) = (&pool, &queue);
        async move { crate::post_schedules::run_tick(project, pool, queue, &renames, now).await }
    };
    tokio::time::timeout(HANG_LIMIT, tick())
        .await
        .unwrap()
        .unwrap();
    let (status, body) = page(project, "due").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Due body"));
    let requested = queue.requested();
    tokio::time::timeout(HANG_LIMIT, tick())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(queue.requested(), requested);
    cleanup(pool).await;
}
