use super::*;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use std::sync::Arc;
use tempfile::TempDir;
use tower::ServiceExt;

use crate::api::rbac_http_test::{
    create_test_user, grant_space_role, make_state, seed_post_with_file, seed_space,
};
use crate::serve::AppState;

async fn fixture(posts: usize) -> (TempDir, Arc<AppState>, String) {
    let tmp = tempfile::tempdir().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, &state.project_dir, "news", "public").await;
    let (editor, token) =
        create_test_user(&state.pool, "editor", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, editor, "news", "editor").await;
    sqlx::query(
        "INSERT INTO categories(space,slug,name)
         VALUES('news','articles','Articles'),
               ('news','archive','Archive'),
               ('news','other','Other')",
    )
    .execute(&state.pool)
    .await
    .unwrap();
    for index in 0..posts {
        let slug = format!("post-{index}");
        seed_post_with_file(
            &state.pool,
            &state.project_dir,
            "news",
            "articles",
            &slug,
            editor,
            false,
            "public",
        )
        .await;
    }
    (tmp, state, token)
}

async fn request(
    state: &Arc<AppState>,
    method: &str,
    uri: &str,
    token: &str,
    body: Value,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header("cookie", format!("sakka_session={token}"))
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&body).unwrap())
}

async fn delete(state: &Arc<AppState>, token: &str, body: Value) -> (StatusCode, Value) {
    request(
        state,
        "DELETE",
        "/spaces/news/categories/articles",
        token,
        body,
    )
    .await
}

fn file_count(state: &AppState, category: &str) -> usize {
    std::fs::read_dir(
        state
            .project_dir
            .join("content")
            .join("news")
            .join(category),
    )
    .unwrap()
    .filter_map(Result::ok)
    .filter(|entry| {
        entry
            .path()
            .extension()
            .and_then(|extension| extension.to_str())
            == Some("typ")
    })
    .count()
}

#[tokio::test]
async fn a_delete_within_one_batch_answers_as_before() {
    let (_tmp, state, token) = fixture(3).await;
    step::set_test_limits(
        &state.project_dir,
        step::BatchLimits {
            time: std::time::Duration::from_secs(3600),
            ..step::BatchLimits::DEFAULT
        },
    );

    let (status, body) = delete(&state, &token, json!({})).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({
            "deleted": "articles",
            "moved_to_target": 0,
            "moved_to_general": 3,
        })
    );
    assert!(
        !sakka_db::categories::exists(&state.pool, "news", "articles")
            .await
            .unwrap()
    );
    assert!(
        sakka_db::category_deletions::unended(&state.pool, "news", "articles")
            .await
            .unwrap()
            .is_none()
    );
    let (count,) = sqlx::query_as::<_, (i64,)>(
        "SELECT COUNT(*) FROM category_deletions WHERE space='news' AND category='articles'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(count, 1);
    let state_name = sqlx::query_scalar::<_, String>(
        "SELECT state FROM category_deletions WHERE space='news' AND category='articles'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(state_name, "finished");
}

#[tokio::test]
async fn a_larger_delete_answers_202_and_leaves_a_running_job() {
    let (_tmp, state, token) = fixture(5).await;
    step::set_test_limits(
        &state.project_dir,
        step::BatchLimits {
            posts: 2,
            time: std::time::Duration::from_secs(3600),
            ..step::BatchLimits::DEFAULT
        },
    );

    let (status, body) = delete(&state, &token, json!({})).await;

    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(body["deletion"]["state"], "running");
    assert_eq!(body["deletion"]["remaining"], 3);
    assert_eq!(body["deletion"]["moved_to_general"], 2);
    let deletion_id = body["deletion"]["id"].as_i64().unwrap();
    let (state_name, remaining, moved_to_general): (String, i64, i64) = sqlx::query_as(
        "SELECT state, remaining, moved_to_general
           FROM category_deletions WHERE id=$1",
    )
    .bind(deletion_id)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(state_name, "running");
    assert_eq!(remaining, 3);
    assert_eq!(moved_to_general, 2);
    assert_eq!(file_count(&state, "general"), 2);
    assert_eq!(file_count(&state, "articles"), 3);
}

/// The start of a delete looks up one file for each post of the category. Done
/// on a runtime thread, that holds up every other request on the thread.
#[tokio::test]
async fn the_files_of_a_category_are_looked_up_off_the_runtime_thread() {
    let (_tmp, state, token) = fixture(5).await;
    step::set_test_limits(
        &state.project_dir,
        step::BatchLimits {
            posts: 2,
            time: std::time::Duration::from_secs(3600),
            ..step::BatchLimits::DEFAULT
        },
    );
    let (status, body) = delete(&state, &token, json!({})).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");

    let looked_up: Vec<_> = super::scan::LOOKED_UP_ON
        .lock()
        .unwrap()
        .iter()
        .filter(|(file, _)| file.starts_with(&state.project_dir))
        .cloned()
        .collect();
    assert_eq!(looked_up.len(), 5 + 2, "all posts, then the first batch");
    let runtime = std::thread::current().id();
    assert!(
        looked_up.iter().all(|(_, thread)| *thread != runtime),
        "{looked_up:?} on {runtime:?}"
    );
}

#[tokio::test]
async fn a_second_delete_of_the_category_answers_409() {
    let (_tmp, state, token) = fixture(5).await;
    step::set_test_limits(
        &state.project_dir,
        step::BatchLimits {
            posts: 2,
            time: std::time::Duration::from_secs(3600),
            ..step::BatchLimits::DEFAULT
        },
    );
    assert_eq!(
        delete(&state, &token, json!({})).await.0,
        StatusCode::ACCEPTED
    );

    let (status, body) = delete(&state, &token, json!({})).await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"], "This category is being deleted");
}

#[tokio::test]
async fn deleting_the_target_of_a_running_delete_answers_409() {
    let (_tmp, state, token) = fixture(5).await;
    step::set_test_limits(
        &state.project_dir,
        step::BatchLimits {
            posts: 2,
            time: std::time::Duration::from_secs(3600),
            ..step::BatchLimits::DEFAULT
        },
    );
    let (status, _) = delete(
        &state,
        &token,
        json!({"selected_posts": ["post-0"], "target_category": "archive"}),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    let (status, body) = request(
        &state,
        "DELETE",
        "/spaces/news/categories/archive",
        &token,
        json!({}),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body["error"],
        "This category is the destination of a delete in progress"
    );
}

#[tokio::test]
async fn choosing_a_category_being_deleted_as_target_answers_409() {
    let (_tmp, state, token) = fixture(5).await;
    step::set_test_limits(
        &state.project_dir,
        step::BatchLimits {
            posts: 2,
            time: std::time::Duration::from_secs(3600),
            ..step::BatchLimits::DEFAULT
        },
    );
    assert_eq!(
        delete(&state, &token, json!({})).await.0,
        StatusCode::ACCEPTED
    );
    let (editor, _) =
        create_test_user(&state.pool, "extra-editor", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, editor, "news", "editor").await;
    seed_post_with_file(
        &state.pool,
        &state.project_dir,
        "news",
        "other",
        "extra",
        editor,
        false,
        "public",
    )
    .await;

    let (status, body) = request(
        &state,
        "DELETE",
        "/spaces/news/categories/other",
        &token,
        json!({"selected_posts": ["extra"], "target_category": "articles"}),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"], "The target category is being deleted");
}

/// The site build leaves such a category out, and with it the posts moved there.
#[tokio::test]
async fn posts_do_not_move_into_a_stored_category_with_a_reserved_name() {
    let (_tmp, state, token) = fixture(1).await;
    let stored = sakka_db::categories::CategoryRow {
        space: "news".into(),
        slug: "con".into(),
        name: "Con".into(),
        description: None,
        icon: None,
        color: None,
        sort_order: 0,
    };
    sakka_db::categories::insert(&state.pool, &stored)
        .await
        .unwrap();
    let body = json!({"selected_posts": ["post-0"], "target_category": "con"});
    let (status, body) = delete(&state, &token, body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"], "This name is reserved");

    // No post goes there. Windows opens a device under that name, so a server
    // there refuses every request that names it.
    let expected = if cfg!(windows) {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::OK
    };
    let (status, body) = delete(&state, &token, json!({"target_category": "con"})).await;
    assert_eq!(status, expected, "{body}");
}

#[tokio::test]
async fn updating_a_category_being_deleted_answers_409() {
    let (_tmp, state, token) = fixture(5).await;
    step::set_test_limits(
        &state.project_dir,
        step::BatchLimits {
            posts: 2,
            time: std::time::Duration::from_secs(3600),
            ..step::BatchLimits::DEFAULT
        },
    );
    assert_eq!(
        delete(&state, &token, json!({})).await.0,
        StatusCode::ACCEPTED
    );

    for body in [json!({"name": "Stories"}), json!({"description": "x"})] {
        let (status, body) = request(
            &state,
            "PUT",
            "/spaces/news/categories/articles",
            &token,
            body,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["error"], "This category is being deleted");
    }
}

#[tokio::test]
async fn renaming_the_target_of_a_running_delete_answers_409() {
    let (_tmp, state, token) = fixture(5).await;
    step::set_test_limits(
        &state.project_dir,
        step::BatchLimits {
            posts: 2,
            time: std::time::Duration::from_secs(3600),
            ..step::BatchLimits::DEFAULT
        },
    );
    let (status, _) = delete(
        &state,
        &token,
        json!({"selected_posts": ["post-0"], "target_category": "archive"}),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    let (status, body) = request(
        &state,
        "PUT",
        "/spaces/news/categories/archive",
        &token,
        json!({"name": "Old"}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body["error"],
        "This category is the destination of a delete in progress"
    );

    let (status, _) = request(
        &state,
        "PUT",
        "/spaces/news/categories/archive",
        &token,
        json!({"description": "Kept"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_conflict_anywhere_in_the_category_refuses_before_anything_moves() {
    let (_tmp, state, token) = fixture(5).await;
    step::set_test_limits(
        &state.project_dir,
        step::BatchLimits {
            posts: 2,
            time: std::time::Duration::from_secs(3600),
            ..step::BatchLimits::DEFAULT
        },
    );
    std::fs::write(
        state
            .project_dir
            .join("content")
            .join("news")
            .join("general")
            .join("post-4.typ"),
        b"occupied",
    )
    .unwrap();

    let (status, body) = delete(&state, &token, json!({})).await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body["error"],
        "Post 'post-4' already exists in target category"
    );
    assert_eq!(file_count(&state, "articles"), 5);
    let count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM category_deletions WHERE space='news' AND category='articles'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn the_request_checks_the_whole_category_before_the_gate() {
    let (_tmp, state, token) = fixture(1).await;
    std::fs::write(
        state
            .project_dir
            .join("content")
            .join("news")
            .join("articles")
            .join("notes.txt"),
        b"not a post",
    )
    .unwrap();
    let gate = crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool)
        .await
        .unwrap();

    let (status, body) = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        delete(&state, &token, json!({})),
    )
    .await
    .unwrap();
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body["error"],
        "Move non-post files out of the category before deleting it"
    );
    drop(gate);
}
