//! Check the category deletion routes against the committed space mirrors.

use super::{BATCH_LIMITS, content_dir, files, job, json_request, run_once, step};
use crate::api::rbac_http_test::{
    create_test_user, grant_space_role, make_state, seed_post_with_file, seed_space,
};
use crate::serve::AppState;
use axum::http::StatusCode;
use sakka_db::test_support::HANG_LIMIT;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use tempfile::TempDir;
use tokio::time::timeout;
use tower::ServiceExt;

const CATEGORY_ROUTE: &str = "/spaces/news/categories/articles";
const SOURCE_POSTS: [(&str, bool); 6] = [
    ("general-draft", true),
    ("general-notes", true),
    ("general-post", false),
    ("selected-draft", true),
    ("selected-notes", true),
    ("selected-outline", true),
];

async fn setup(posts: &[(&str, bool)]) -> (TempDir, Arc<AppState>, i64, String) {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, &state.project_dir, "news", "public").await;
    let (editor, token) =
        create_test_user(&state.pool, "editor", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, editor, "news", "editor").await;
    for (slug, draft) in posts {
        seed_post_with_file(
            &state.pool,
            &state.project_dir,
            "news",
            "articles",
            slug,
            editor,
            *draft,
            "public",
        )
        .await;
    }
    seed_post_with_file(
        &state.pool,
        &state.project_dir,
        "news",
        "general",
        "existing",
        editor,
        false,
        "public",
    )
    .await;
    (tmp, state, editor, token)
}

async fn seed_target(state: &AppState, editor: i64, space: &str) {
    if space != "news" {
        seed_space(&state.pool, &state.project_dir, space, "public").await;
        grant_space_role(&state.pool, editor, space, "editor").await;
    }
    seed_post_with_file(
        &state.pool,
        &state.project_dir,
        space,
        "saved",
        "existing",
        editor,
        false,
        "public",
    )
    .await;
}

async fn seed_mirror(state: &AppState, space: &str, categories: &[&str]) -> String {
    let mut paths = Vec::new();
    for category in categories {
        paths.extend(
            files(&content_dir(state, space, category))
                .into_iter()
                .map(|file| format!("content/{space}/{category}/{file}")),
        );
    }
    let paths: Vec<_> = paths.iter().map(String::as_str).collect();
    let head = sakka_git::commit_to_codename(&state.project_dir, space, &paths, "Seed mirror")
        .unwrap()
        .unwrap();
    sqlx::query("UPDATE spaces SET git_remote = $1 WHERE slug = $1")
        .bind(space)
        .execute(&state.pool)
        .await
        .unwrap();
    head.to_string()
}

async fn request(
    state: &Arc<AppState>,
    token: &str,
    method: &str,
    route: &str,
    body: Value,
    expected: StatusCode,
) -> Value {
    let response = crate::api::router(state.clone())
        .oneshot(json_request(method, route, token, body))
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    assert_eq!(status, expected, "{}", String::from_utf8_lossy(&bytes));
    serde_json::from_slice(&bytes).unwrap()
}

async fn drain_git(state: &AppState) {
    // A waiting request to the same worker drains earlier codename commits
    // without adding any mirror paths or codename commit messages.
    timeout(
        HANG_LIMIT,
        state.commit_queue.commit("Drain Git queue".into()),
    )
    .await
    .expect("the Git queue did not drain");
}

fn assert_mirror_head(state: &AppState, space: &str, expected: &str) {
    assert_eq!(
        sakka_git::codename_head_oid(&state.project_dir, space).as_deref(),
        Some(expected),
        "the mirror for {space} changed before the job ended"
    );
}

fn assert_category_in_head(state: &AppState, space: &str, category: &str, expected: &[String]) {
    let repo = git2::Repository::open(state.project_dir.join(".repos").join(space)).unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    let tree = head.tree().unwrap();
    assert!(
        tree.iter()
            .filter(|entry| entry.kind() == Some(git2::ObjectType::Tree))
            .all(|entry| entry.name().unwrap() == space),
        "the mirror for {space} contains another space's folder"
    );
    let path = format!("{space}/{category}");
    let entry = tree.get_path(Path::new(&path));
    if expected.is_empty() {
        assert_eq!(
            entry.err().map(|error| error.code()),
            Some(git2::ErrorCode::NotFound),
            "the mirror HEAD still contains {path}"
        );
        return;
    }
    let entry = entry.unwrap_or_else(|error| panic!("the mirror HEAD is missing {path}: {error}"));
    let directory = repo.find_tree(entry.id()).unwrap();
    let mut names: Vec<_> = directory
        .iter()
        .map(|entry| entry.name().unwrap().to_owned())
        .collect();
    names.sort_unstable();
    assert_eq!(names, expected, "files in the mirror HEAD at {path}");
    for file in expected {
        let rel = format!("{path}/{file}");
        assert!(
            sakka_git::codename_head_matches_source(&state.project_dir, space, &rel),
            "the mirror HEAD does not match the source {rel}"
        );
    }
}

fn cross_space_selection() -> Value {
    json!({
        "target_space": "archive",
        "target_category": "saved",
        "selected_posts": ["selected-draft", "selected-notes", "selected-outline"],
    })
}

#[tokio::test]
async fn mirror_updates_only_at_the_end_of_a_batched_delete() {
    let (_tmp, state, editor, token) = setup(&SOURCE_POSTS).await;
    seed_target(&state, editor, "archive").await;
    let source_head = seed_mirror(&state, "news", &["articles", "general"]).await;
    let target_head = seed_mirror(&state, "archive", &["saved"]).await;
    // A single-post final batch cannot touch both destinations. The mirror
    // still needs to reconcile the posts moved to both across the job.
    step::set_test_limits(
        &state.project_dir,
        step::BatchLimits {
            posts: 1,
            ..BATCH_LIMITS
        },
    );

    let body = request(
        &state,
        &token,
        "DELETE",
        CATEGORY_ROUTE,
        cross_space_selection(),
        StatusCode::ACCEPTED,
    )
    .await;
    assert_eq!(body["deletion"]["remaining"], 5);
    for remaining in (1..=5).rev() {
        let progress = job(&state, "articles").await;
        assert_eq!(progress.state, "running");
        assert_eq!(progress.remaining, remaining);
        drain_git(&state).await;
        assert_mirror_head(&state, "news", &source_head);
        assert_mirror_head(&state, "archive", &target_head);
        assert!(
            run_once(&state, sakka_content::dates::now_seconds())
                .await
                .unwrap()
        );
    }
    let finished = job(&state, "articles").await;
    assert_eq!(finished.state, "finished");
    assert_eq!(finished.moved_to_general, 3);
    assert_eq!(finished.moved_to_target, 3);
    drain_git(&state).await;
    assert_category_in_head(&state, "news", "articles", &[]);
    let general = ["existing", "general-draft", "general-notes", "general-post"];
    let target = [
        "existing",
        "selected-draft",
        "selected-notes",
        "selected-outline",
    ];
    assert_category_in_head(
        &state,
        "news",
        "general",
        &general.map(|slug| format!("{slug}.typ")),
    );
    assert_category_in_head(
        &state,
        "archive",
        "saved",
        &target.map(|slug| format!("{slug}.typ")),
    );
}

#[tokio::test]
async fn mirror_updates_for_a_direct_delete_inside_one_space() {
    let (_tmp, state, editor, token) = setup(&[("draft", true), ("published", false)]).await;
    seed_target(&state, editor, "news").await;
    seed_mirror(&state, "news", &["articles", "general", "saved"]).await;
    step::set_test_limits(&state.project_dir, BATCH_LIMITS);

    let body = request(
        &state,
        &token,
        "DELETE",
        CATEGORY_ROUTE,
        json!({"target_category": "saved", "selected_posts": ["draft"]}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        body,
        json!({"deleted": "articles", "moved_to_target": 1, "moved_to_general": 1})
    );
    drain_git(&state).await;
    assert_category_in_head(&state, "news", "articles", &[]);
    assert_category_in_head(
        &state,
        "news",
        "general",
        &["existing.typ".into(), "published.typ".into()],
    );
    assert_category_in_head(
        &state,
        "news",
        "saved",
        &["draft.typ".into(), "existing.typ".into()],
    );
}

#[tokio::test]
async fn mirror_keeps_remaining_drafts_and_reconciles_both_destinations() {
    let (_tmp, state, editor, token) = setup(&SOURCE_POSTS).await;
    seed_target(&state, editor, "archive").await;
    let source_head = seed_mirror(&state, "news", &["articles", "general"]).await;
    let target_head = seed_mirror(&state, "archive", &["saved"]).await;
    step::set_test_limits(&state.project_dir, BATCH_LIMITS);

    request(
        &state,
        &token,
        "DELETE",
        CATEGORY_ROUTE,
        cross_space_selection(),
        StatusCode::ACCEPTED,
    )
    .await;
    assert!(
        run_once(&state, sakka_content::dates::now_seconds())
            .await
            .unwrap()
    );
    request(
        &state,
        &token,
        "POST",
        &format!("{CATEGORY_ROUTE}/deletion/stop"),
        json!({}),
        StatusCode::OK,
    )
    .await;
    drain_git(&state).await;
    assert_mirror_head(&state, "news", &source_head);
    assert_mirror_head(&state, "archive", &target_head);

    let kept = request(
        &state,
        &token,
        "POST",
        &format!("{CATEGORY_ROUTE}/deletion/keep"),
        json!({}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(kept["state"], "kept");
    let remaining = files(&content_dir(&state, "news", "articles"));
    let general = files(&content_dir(&state, "news", "general"));
    let target = files(&content_dir(&state, "archive", "saved"));
    assert_eq!(remaining.len(), 2);
    assert!(general.len() > 1 && target.len() > 1);
    assert_eq!(general.len() + target.len(), 6);
    drain_git(&state).await;
    // Four of the six posts moved, regardless of filesystem enumeration
    // order. Five are drafts, so both the remaining and moved files include drafts.
    assert_category_in_head(&state, "news", "articles", &remaining);
    assert_category_in_head(&state, "news", "general", &general);
    assert_category_in_head(&state, "archive", "saved", &target);
}
