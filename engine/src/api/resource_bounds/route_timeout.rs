//! A category delete held past the 30 s route timeout. The route answers 504
//! when the timeout passes, but once the delete holds the project's write gate
//! it runs in a task of its own (`mutation_store::operation::run`): dropping
//! the request does not stop it, and it commits after the 504.

use super::category_delete::{CATEGORY, delete, seeded_with};
use super::support::{Instance, PUBLIC_SPACE, json_request, send};
use crate::api::web_config::ROUTE_TIMEOUT;
use crate::api::write_after_revocation::check_points::{count, pause_at};
use axum::http::StatusCode;
use sakka_db::test_support::HANG_LIMIT;
use std::time::{Duration, Instant};

/// The last check point the delete passes before it writes, in its own task:
/// the space write check. The write transaction it opens next, through
/// `begin_content_write_for_spaces`, has no check point.
const BEFORE_WRITE: &str = "request_policy::require_space_write";

const POSTS: usize = 3;
/// The account [`delete`] sends the request as.
const AUTHOR: &str = "rb-author";

fn slug(index: usize) -> String {
    format!("large-{index:04}")
}

/// The hit number of [`BEFORE_WRITE`] in a delete that runs to the end.
async fn before_write_hit() -> usize {
    let instance = seeded_with(POSTS, 0).await;
    let armed = count(AUTHOR);
    let answer = send(&instance.app, delete(&instance)).await;
    assert_eq!(answer.status, StatusCode::OK, "control: {}", answer.start);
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

/// The categories among [`CATEGORY`] and `general` of [`PUBLIC_SPACE`] that
/// hold the author's post `slug`.
async fn category_of(instance: &Instance, slug: &str) -> Vec<&'static str> {
    let mut found = Vec::new();
    for category in [CATEGORY, "general"] {
        if sakka_db::posts::find_author_id(&instance.state.pool, PUBLIC_SPACE, category, slug)
            .await
            .expect("post lookup")
            == Some(instance.author_id)
        {
            found.push(category);
        }
    }
    found
}

#[tokio::test]
async fn a_category_delete_past_the_route_timeout_answers_504_and_still_commits() {
    let hit = before_write_hit().await;
    let instance = seeded_with(POSTS, 0).await;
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
    pause
        .resume
        .send(())
        .expect("the delete was dropped with its request");

    let deadline = Instant::now() + HANG_LIMIT;
    while sakka_db::categories::exists(&instance.state.pool, PUBLIC_SPACE, CATEGORY)
        .await
        .expect("category lookup")
    {
        assert!(
            Instant::now() < deadline,
            "the delete did not commit after the 504"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let content = instance
        .state
        .project_dir
        .join("content")
        .join(PUBLIC_SPACE);
    for index in 0..POSTS {
        let slug = slug(index);
        assert_eq!(category_of(&instance, &slug).await, ["general"], "{slug}");
        assert!(
            content
                .join("general")
                .join(format!("{slug}.typ"))
                .is_file(),
            "{slug}"
        );
        assert!(
            !content.join(CATEGORY).join(format!("{slug}.typ")).exists(),
            "{slug}"
        );
    }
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
