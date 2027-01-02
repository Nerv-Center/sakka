//! Create and rename return the committed post even with a writer queued behind them.

use super::{operator, saved_with_next_writer};
use crate::api::rbac_http_test::{
    create_test_user, get_request, grant_space_role, make_state, post_request, put_request,
    seed_space,
};
use crate::serve::AppState;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use sakka_content::content::frontmatter::parse_frontmatter;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use tempfile::TempDir;
use tower::ServiceExt;

const SPACE: &str = "news";
const CATEGORY: &str = "general";
const MIRROR: &str = "fixture";
const POSTS: &str = "/spaces/news/general/posts";
const PUBLISH_AT: &str = "2099-01-01T12:00:00Z";

async fn seed_post_space(state: &AppState, author: i64, mirrored: bool) {
    seed_space(&state.pool, &state.project_dir, SPACE, "public").await;
    grant_space_role(&state.pool, author, SPACE, "author").await;
    if mirrored {
        sqlx::query(sakka_db::sq(
            "UPDATE spaces SET git_remote = $1 WHERE slug = $2",
        ))
        .bind(MIRROR)
        .bind(SPACE)
        .execute(&state.pool)
        .await
        .unwrap();
    }
}

fn assert_saved_post(answer: &Value, path: &Path, slug: &str, title: &str) {
    let source = std::fs::read_to_string(path).unwrap();
    let (frontmatter, _) = parse_frontmatter(&source).unwrap();
    assert_eq!(frontmatter.title, title);
    assert_eq!(frontmatter.publish_at.as_deref(), Some(PUBLISH_AT));
    assert_eq!(answer["title"], title);
    assert_eq!(answer["slug"], slug);
    assert_eq!(answer["publish_at"], PUBLISH_AT);
    assert_eq!(answer["draft"], false);
    assert_eq!(answer["visibility"], "public");
    let modified = answer["modified"].as_i64().unwrap();
    assert!(modified > 0);
    assert_eq!(modified, sakka_db::posts::file_mtime_ms(path).unwrap());
}

async fn assert_first_revision(
    state: &AppState,
    slug: &str,
    mirrored: bool,
    previous: Option<&str>,
    note: Option<&str>,
) {
    let start = sakka_db::posts::history_start_oid(&state.pool, SPACE, CATEGORY, slug)
        .await
        .unwrap();
    let head = sakka_git::codename_head_oid(&state.project_dir, MIRROR);
    if !mirrored {
        assert!(start.is_none());
        assert!(head.is_none());
        return;
    }
    let head = head.expect("the mirror must be committed before the response");
    assert_ne!(Some(head.as_str()), previous);
    assert_eq!(start.as_deref(), Some(head.as_str()));
    let file = format!("{SPACE}/{CATEGORY}/{slug}.typ");
    let revisions =
        sakka_git::codename_file_history_since(&state.project_dir, MIRROR, &file, &head, 2)
            .unwrap();
    let [revision] = revisions.as_slice() else {
        panic!("expected exactly one owner-readable revision, got {revisions:?}");
    };
    assert_eq!(revision.full_id, head);
    assert_eq!(revision.note.as_deref(), note);
}

async fn created_post(mirrored: bool) {
    let (tmp, state, author, session) = operator().await;
    seed_post_space(&state, author, mirrored).await;
    let request = post_request(
        POSTS,
        Some(&session),
        json!({
            "title": "Scheduled post",
            "slug": "created",
            "body": "= Scheduled post",
            "draft": false,
            "publish_at": PUBLISH_AT,
        }),
    );
    let (_next, answer) = saved_with_next_writer(&state, request).await;

    let saved = tmp.path().join("content/news/general/created.typ");
    assert_saved_post(&answer, &saved, "created", "Scheduled post");
    assert_eq!(answer.get("schedule_blocked"), None);
    assert_first_revision(&state, "created", mirrored, None, None).await;
}

#[tokio::test]
async fn created_post_answers_under_contention() {
    created_post(false).await;
}

#[tokio::test]
async fn created_post_answers_under_contention_with_mirror() {
    created_post(true).await;
}

async fn renamed_post(mirrored: bool) {
    let (tmp, state, author, session) = operator().await;
    seed_post_space(&state, author, mirrored).await;
    let old_relative = "content/news/general/original.typ";
    let old_path = tmp.path().join(old_relative);
    let source = format!(
        "---\ntitle = \"Original\"\ndate = \"2026-01-01\"\npublish_at = \"{PUBLISH_AT}\"\n---\n= Original\n"
    );
    std::fs::write(&old_path, &source).unwrap();
    let (frontmatter, _) = parse_frontmatter(&source).unwrap();
    let row = sakka_db::posts::row_from_fm(
        SPACE,
        CATEGORY,
        "original",
        &frontmatter,
        &old_path,
        Some(author),
    );
    sakka_db::posts::upsert(&state.pool, &row).await.unwrap();
    // Restoring write access leaves the existing schedule refusal in effect.
    grant_space_role(&state.pool, author, SPACE, "reader").await;
    grant_space_role(&state.pool, author, SPACE, "author").await;
    let previous = mirrored.then(|| {
        sakka_git::commit_to_codename(tmp.path(), MIRROR, &[old_relative], "Seed original post")
            .unwrap()
            .unwrap()
            .to_string()
    });

    let note = "Rename the scheduled post";
    let request = put_request(
        &format!("{POSTS}/original"),
        Some(&session),
        json!({
            "title": "Renamed post",
            "slug": "renamed",
            "note": note,
            "expected_state": {
                "draft": false,
                "publish_at": PUBLISH_AT,
                "visibility": "public",
                "schedule_blocked": true,
            },
        }),
    );
    let (_next, answer) = saved_with_next_writer(&state, request).await;

    assert!(!old_path.exists());
    let saved = tmp.path().join("content/news/general/renamed.typ");
    assert_saved_post(&answer, &saved, "renamed", "Renamed post");
    assert_eq!(answer["schedule_blocked"], true);
    assert_first_revision(&state, "renamed", mirrored, previous.as_deref(), Some(note)).await;
}

#[tokio::test]
async fn renamed_post_answers_under_contention() {
    renamed_post(false).await;
}

#[tokio::test]
async fn renamed_post_answers_under_contention_with_mirror() {
    renamed_post(true).await;
}

const LEGACY_FILE: &str = "news/general/legacy.typ";
const OTHER_FILE: &str = "news/general/other.typ";

async fn legacy_mirror() -> (TempDir, Arc<AppState>, String, String, String) {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (author, session) =
        create_test_user(&state.pool, "legacy-author", sakka_db::users::Role::User).await;
    seed_post_space(&state, author, true).await;
    let path = tmp.path().join("content").join(LEGACY_FILE);
    let rel = format!("content/{LEGACY_FILE}");
    std::fs::write(
        &path,
        "---\ntitle = 'Prior draft'\ndate = '2026-01-01'\ndraft = true\nvisibility = 'private'\n---\n= Prior owner's draft\n",
    )
    .unwrap();
    let predecessor = sakka_git::commit_to_codename(tmp.path(), MIRROR, &[&rel], "Prior draft")
        .unwrap()
        .unwrap()
        .to_string();

    let (frontmatter, body) =
        parse_frontmatter("---\ntitle = 'Legacy post'\ndate = '2026-01-01'\n---\n= Current post\n")
            .unwrap();
    let source = frontmatter.serialize_with_body(&body).unwrap();
    std::fs::write(&path, source).unwrap();
    let row =
        sakka_db::posts::row_from_fm(SPACE, CATEGORY, "legacy", &frontmatter, &path, Some(author));
    sakka_db::posts::upsert(&state.pool, &row).await.unwrap();
    std::fs::write(tmp.path().join("content").join(OTHER_FILE), "= Other\n").unwrap();
    let other = format!("content/{OTHER_FILE}");
    let head =
        sakka_git::commit_to_codename(tmp.path(), MIRROR, &[&rel, &other], "Current sources")
            .unwrap()
            .unwrap()
            .to_string();
    (tmp, state, session, predecessor, head)
}

async fn send(state: &Arc<AppState>, request: Request<Body>, status: StatusCode) -> Value {
    let response = tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        crate::api::router(state.clone()).oneshot(request),
    )
    .await
    .unwrap()
    .unwrap();
    let actual_status = response.status();
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(actual_status, status, "{}", String::from_utf8_lossy(&body));
    serde_json::from_slice(&body).unwrap()
}

async fn assert_history_closed(state: &Arc<AppState>, session: &str, predecessor: &str) {
    let post = send(
        state,
        get_request(&format!("{POSTS}/legacy"), Some(session)),
        StatusCode::OK,
    )
    .await;
    assert_eq!(post["slug"], "legacy");

    let history = send(
        state,
        get_request("/git/history/news/general/legacy", Some(session)),
        StatusCode::OK,
    )
    .await;
    assert_eq!(history, json!([]));
    let unavailable = send(
        state,
        get_request(
            &format!("/git/version/{predecessor}/news/general/legacy"),
            Some(session),
        ),
        StatusCode::NOT_FOUND,
    )
    .await;
    assert_eq!(unavailable["error"], "Version not found");
    assert!(
        sakka_db::posts::history_start_oid(&state.pool, SPACE, CATEGORY, "legacy")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn unrelated_mirror_commit_cannot_start_history() {
    let (tmp, state, session, predecessor, before) = legacy_mirror().await;
    let mirror = tmp.path().join(".repos").join(MIRROR);
    std::fs::write(mirror.join(OTHER_FILE), "= Unrelated edit\n").unwrap();

    let answer = send(
        &state,
        put_request(&format!("{POSTS}/legacy"), Some(&session), json!({})),
        StatusCode::OK,
    )
    .await;
    assert_eq!(answer["title"], "Legacy post");
    let head = sakka_git::codename_head_oid(tmp.path(), MIRROR).unwrap();
    assert_ne!(head, before);
    let mirrored_other =
        sakka_git::codename_file_at_version(tmp.path(), MIRROR, &head, OTHER_FILE).unwrap();
    assert_eq!(mirrored_other.as_deref(), Some("= Unrelated edit\n"));
    assert!(sakka_git::codename_head_matches_source(
        tmp.path(),
        MIRROR,
        LEGACY_FILE
    ));
    assert!(
        sakka_git::codename_file_history_since(tmp.path(), MIRROR, LEGACY_FILE, &head, 1)
            .unwrap()
            .is_empty()
    );
    assert_history_closed(&state, &session, &predecessor).await;
}

#[tokio::test]
async fn failed_mirror_commit_leaves_history_closed() {
    let (tmp, state, session, predecessor, before) = legacy_mirror().await;
    let mirror = tmp.path().join(".repos").join(MIRROR);
    let parked = tmp.path().join(".repos").join("parked");
    std::fs::rename(&mirror, &parked).unwrap();
    std::fs::write(&mirror, b"mirror unavailable").unwrap();

    let answer = send(
        &state,
        put_request(
            &format!("{POSTS}/legacy"),
            Some(&session),
            json!({"title": "Saved locally"}),
        ),
        StatusCode::OK,
    )
    .await;
    assert_eq!(answer["title"], "Saved locally");
    let source = std::fs::read_to_string(tmp.path().join("content").join(LEGACY_FILE)).unwrap();
    assert_eq!(parse_frontmatter(&source).unwrap().0.title, "Saved locally");
    assert_eq!(std::fs::read(&mirror).unwrap(), b"mirror unavailable");

    // Restore the seeded mirror so the owner's history requests run against a
    // readable repository containing the predecessor, with no newer commit.
    std::fs::remove_file(&mirror).unwrap();
    std::fs::rename(&parked, &mirror).unwrap();
    assert_eq!(
        sakka_git::codename_head_oid(tmp.path(), MIRROR).as_deref(),
        Some(before.as_str())
    );
    assert_history_closed(&state, &session, &predecessor).await;
}
