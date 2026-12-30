//! A category delete held past the 30 s route timeout. The route answers 504
//! when the timeout passes, but once the delete holds the project's write gate
//! it runs in a task of its own (`mutation_store::operation::run`): dropping
//! the request does not stop it, and it commits after the 504.

use super::category_delete::{CATEGORY, committed, delete, finish_delete, posts_in, seeded_with};
use super::support::{Instance, PUBLIC_SPACE, json_request, send};
use crate::api::categories::{self, BatchLimits};
use crate::api::web_config::ROUTE_TIMEOUT;
use crate::api::write_after_revocation::check_points::{count, pause_at};
use axum::http::StatusCode;
use sakka_db::test_support::HANG_LIMIT;
use std::time::{Duration, Instant};

/// The last check point the delete passes before it writes: the first one in
/// its own task, once it holds the write gate. The access checks and the
/// category scan before it run in the request, so a request dropped there
/// writes nothing. The write transaction the task opens next, through
/// `begin_content_write_for_spaces`, has no check point.
const BEFORE_WRITE: &str = "categories::deletion::delete";

const POSTS: usize = 3;
/// The account [`delete`] sends the request as.
const AUTHOR: &str = "rb-author";

/// Even three posts can exceed the first batch time limit on a busy server.
/// Require another batch without depending on the speed of the machine.
async fn batched_delete() -> Instance {
    let instance = seeded_with(POSTS, 0).await;
    categories::set_test_limits(
        &instance.state.project_dir,
        BatchLimits {
            posts: 1,
            ..BatchLimits::DEFAULT
        },
    );
    instance
}

/// The hit number of [`BEFORE_WRITE`] in a request that returns after its first batch.
async fn before_write_hit() -> usize {
    let instance = batched_delete().await;
    let armed = count(AUTHOR);
    let answer = send(&instance.app, delete(&instance)).await;
    assert_eq!(
        answer.status,
        StatusCode::ACCEPTED,
        "control: {}",
        answer.start
    );
    let hits = armed.hits();
    let at: Vec<usize> = hits
        .iter()
        .enumerate()
        .filter(|(_, label)| **label == BEFORE_WRITE)
        .map(|(hit, _)| hit)
        .collect();
    let [hit] = at[..] else {
        panic!("{BEFORE_WRITE} is not hit exactly once: {hits:?}");
    };
    hit
}

#[tokio::test]
async fn a_category_delete_past_the_route_timeout_answers_504_and_still_commits() {
    let hit = before_write_hit().await;
    let instance = batched_delete().await;
    let (_armed, pause) = pause_at(AUTHOR, hit);
    let sent = tokio::spawn({
        let (app, request) = (instance.app.clone(), delete(&instance));
        async move { send(&app, request).await }
    });
    let (_, label) = tokio::time::timeout(HANG_LIMIT, pause.started)
        .await
        .expect("the delete reached its last check point before writing")
        .expect("pause");
    assert_eq!(label, BEFORE_WRITE);

    let answer = tokio::time::timeout(ROUTE_TIMEOUT + HANG_LIMIT, sent)
        .await
        .expect("the route timeout answered")
        .expect("request task");
    assert_eq!(
        answer.status,
        StatusCode::GATEWAY_TIMEOUT,
        "{}",
        answer.start
    );
    assert!(
        sakka_db::categories::exists(&instance.state.pool, PUBLIC_SPACE, CATEGORY)
            .await
            .expect("category lookup"),
        "the category is gone before the held delete went on"
    );
    let resumed = Instant::now();
    pause
        .resume
        .send(())
        .expect("the delete was dropped with its request");
    finish_delete(&instance, resumed).await;
    assert_eq!(posts_in(&instance, "general").await, (POSTS as i64, POSTS));
    assert_eq!(posts_in(&instance, CATEGORY).await, (0, 0));
    // The project's write gate was released: the next write goes through.
    let created = send(
        &instance.app,
        json_request(
            &instance.space_admin,
            "POST",
            &format!("/spaces/{PUBLIC_SPACE}/categories"),
            &serde_json::json!({ "name": "after" }),
        ),
    )
    .await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.start);
}

/// The commit wait outlasts the pool's acquire timeout. A delete past the
/// route timeout holds its connection until it commits, and the SQLite test
/// database has only one; here every connection of the pool is held.
#[tokio::test]
async fn the_commit_wait_outlasts_a_pool_with_every_connection_held() {
    let instance = seeded_with(0, 0).await;
    let pool = &instance.state.pool;
    let acquire_timeout = pool.options().get_acquire_timeout();
    let mut held = Vec::new();
    for _ in 0..pool.options().get_max_connections() {
        held.push(pool.acquire().await.expect("connection"));
    }
    let release = async move {
        tokio::time::sleep(acquire_timeout + Duration::from_secs(1)).await;
        sqlx::query("DELETE FROM categories WHERE space = $1 AND slug = $2")
            .bind(PUBLIC_SPACE)
            .bind(CATEGORY)
            .execute(&mut *held[0])
            .await
            .expect("delete category");
        drop(held);
    };
    let (waited, ()) = tokio::join!(committed(&instance, Instant::now()), release);
    assert!(waited > acquire_timeout, "{waited:?}");
}
