use super::step::{self, BatchLimits};
use super::{run_deletions_to_end, run_once};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tower::ServiceExt;

use crate::api::rbac_http_test::{create_test_user, seed_post_with_file};
use crate::serve::AppState;

const BATCH_LIMITS: BatchLimits = BatchLimits {
    posts: 2,
    journal_bytes: 2 * 1024 * 1024,
    records: 2,
    time: Duration::from_secs(3600),
};

async fn setup(posts: usize) -> (TempDir, Arc<AppState>, i64, String) {
    let tmp = tempfile::tempdir().unwrap();
    let (state, owner, token, _) =
        super::super::record_tests::fixture_with_slug(&tmp, true, "entry").await;
    step::set_test_limits(&state.project_dir, BATCH_LIMITS);
    for index in 0..posts - 1 {
        let slug = format!("post-{index}");
        seed_post_with_file(
            &state.pool,
            &state.project_dir,
            "news",
            "articles",
            &slug,
            owner,
            false,
            "public",
        )
        .await;
    }
    (tmp, state, owner, token)
}

async fn request(
    state: &Arc<AppState>,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header("cookie", format!("sakka_session={token}"));
    }
    let body = match body {
        Some(body) => {
            builder = builder.header("content-type", "application/json");
            Body::from(body.to_string())
        }
        None => Body::empty(),
    };
    let response = crate::api::router(state.clone())
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let value = serde_json::from_slice(&body)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned()));
    (status, value)
}

async fn delete(state: &Arc<AppState>, token: &str) -> (StatusCode, Value) {
    request(
        state,
        "DELETE",
        "/spaces/news/categories/articles",
        Some(token),
        Some(json!({})),
    )
    .await
}

async fn control(state: &Arc<AppState>, token: Option<&str>, action: &str) -> (StatusCode, Value) {
    request(
        state,
        "POST",
        &format!("/spaces/news/categories/articles/deletion/{action}"),
        token,
        None,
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
async fn stop_then_resume_then_finish() {
    let (_tmp, state, _owner, token) = setup(6).await;
    assert_eq!(delete(&state, &token).await.0, StatusCode::ACCEPTED);

    let (status, body) = control(&state, Some(&token), "stop").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["state"], "stopped");
    assert_eq!(body["stop_reason"], "stopped_by");
    assert_eq!(body["stop_detail"], "owner");
    assert!(
        !run_once(&state, sakka_content::dates::now_seconds())
            .await
            .unwrap()
    );
    assert_eq!(file_count(&state, "general"), 2);

    let (status, body) = control(&state, Some(&token), "resume").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["state"], "running");
    run_deletions_to_end(&state).await;
    assert!(
        !sakka_db::categories::exists(&state.pool, "news", "articles")
            .await
            .unwrap()
    );
    assert_eq!(file_count(&state, "general"), 6);
}

#[tokio::test]
async fn keep_leaves_the_category_with_its_remaining_posts() {
    let (_tmp, state, _owner, token) = setup(6).await;
    assert_eq!(delete(&state, &token).await.0, StatusCode::ACCEPTED);
    assert_eq!(
        control(&state, Some(&token), "stop").await.0,
        StatusCode::OK
    );

    let (status, body) = control(&state, Some(&token), "keep").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["state"], "kept");
    assert!(
        sakka_db::categories::exists(&state.pool, "news", "articles")
            .await
            .unwrap()
    );
    assert_eq!(file_count(&state, "articles"), 4);
    assert_eq!(file_count(&state, "general"), 2);
    let audits: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM audit_log WHERE action='category.delete_kept'")
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(audits, 1);
    assert!(
        !run_once(&state, sakka_content::dates::now_seconds())
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn control_routes_answer_409_in_the_wrong_state_and_404_without_a_delete() {
    let (_tmp, state, _owner, token) = setup(6).await;
    let (status, body) = control(&state, Some(&token), "stop").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "No delete of this category");

    assert_eq!(delete(&state, &token).await.0, StatusCode::ACCEPTED);
    for action in ["resume", "keep"] {
        let (status, body) = control(&state, Some(&token), action).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["error"], "This delete is running");
    }
    assert_eq!(
        control(&state, Some(&token), "stop").await.0,
        StatusCode::OK
    );
    let (status, body) = control(&state, Some(&token), "stop").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"], "This delete is stopped");
}

#[tokio::test]
async fn the_deletions_list_needs_write_access() {
    let (_tmp, state, _owner, token) = setup(6).await;
    assert_eq!(delete(&state, &token).await.0, StatusCode::ACCEPTED);

    let (status, _) = request(&state, "GET", "/spaces/news/category-deletions", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (reader, reader_token) =
        create_test_user(&state.pool, "reader", sakka_db::users::Role::User).await;
    sakka_db::permissions::set(&state.pool, reader, "news", "reader")
        .await
        .unwrap();
    let (status, _) = request(
        &state,
        "GET",
        "/spaces/news/category-deletions",
        Some(&reader_token),
        None,
    )
    .await;
    assert!(matches!(
        status,
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    ));

    let (status, body) = request(
        &state,
        "GET",
        "/spaces/news/category-deletions",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["category"], "articles");
    assert_eq!(body[0]["acting_name"], "owner");
}

#[tokio::test]
async fn the_public_category_list_shows_no_deletion() {
    let (_tmp, state, _owner, token) = setup(6).await;
    assert_eq!(delete(&state, &token).await.0, StatusCode::ACCEPTED);

    let (status, body) = request(&state, "GET", "/spaces/news/categories", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.as_array()
            .unwrap()
            .iter()
            .all(|category| !category.as_object().unwrap().contains_key("deleting"))
    );

    let (status, body) =
        request(&state, "GET", "/spaces/news/categories", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    let categories = body.as_array().unwrap();
    assert_eq!(
        categories
            .iter()
            .find(|category| category["slug"] == "articles")
            .unwrap()["deleting"],
        true
    );
    assert!(
        categories
            .iter()
            .filter(|category| category["slug"] != "articles")
            .all(|category| !category.as_object().unwrap().contains_key("deleting"))
    );
}
