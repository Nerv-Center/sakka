//! Space saves return the settings and counts captured by the saving writer.

use super::{
    AppState, Body, HANG_LIMIT, Request, ServiceExt, StatusCode, Value, gate_observe, operator,
    patch_request, saved_with_next_writer, timeout, to_bytes,
};
use crate::api::rbac_http_test::{grant_space_role, put_request, seed_space};
use sakka_db::{categories::CategoryRow, media::MediaRow};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

const SPACE: &str = "news";

async fn space_with_queued_recovery(
    visibility: &str,
) -> (tempfile::TempDir, Arc<AppState>, String) {
    let (tmp, mut state, author, session) = operator().await;
    seed_space(&state.pool, tmp.path(), SPACE, visibility).await;
    grant_space_role(&state.pool, author, SPACE, "space-admin").await;

    // These are DB-only saves. Pause admission on an interrupted file write
    // so the successor can queue behind the guard the save will use.
    crate::mutation_store::test_support::leave_pending_write(
        tmp.path(),
        "interrupted.txt",
        b"uncommitted",
    );

    // This fixture isolates response reads from the root queue's own lease.
    Arc::get_mut(&mut state).unwrap().commit_queue =
        sakka_git::CommitQueue::spawn(tmp.path().to_owned(), Duration::ZERO, || async { Ok(()) });
    (tmp, state, session)
}

async fn seed_private_files(state: &AppState) {
    for filename in ["news/document.pdf", "news/retained.pdf"] {
        sakka_db::media::upsert(
            &state.pool,
            &MediaRow {
                filename: filename.into(),
                content_type: "application/pdf".into(),
                size: 1,
                sha256: format!("sha-{filename}"),
                uploaded_at: 1,
                uploaded_by: None,
                backend: "local".into(),
                is_private: true,
                probe_json: None,
            },
        )
        .await
        .unwrap();
    }
    // A verified upload whose name can still serve earlier versions stays private.
    sqlx::query(
        "INSERT INTO media_uploads
         (filename, token, pending, verified, retain_authority, own_versions_only)
         VALUES ('news/retained.pdf', 'retained', FALSE, TRUE, TRUE, FALSE)",
    )
    .execute(&state.pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn patched_space_settings_answer_under_contention() {
    let (_tmp, state, session) = space_with_queued_recovery("private").await;
    seed_private_files(&state).await;
    let request = patch_request(
        "/settings/space/news?make_files_public=true",
        Some(&session),
        json!({"name": "Field Notes", "visibility": "unlisted"}),
    );

    let (_next, body) = saved_with_next_writer(&state, request).await;

    assert_eq!(body["values"]["name"], "Field Notes");
    assert_eq!(body["values"]["visibility"], "unlisted");
    assert_eq!(body["private_files"], 1);
    let id = body["build_id"].as_str().expect("expected a tracked build");
    assert!(state.build_queue.operation(id).is_some());
}

#[tokio::test]
async fn updated_space_answers_under_contention() {
    let (_tmp, state, session) = space_with_queued_recovery("public").await;
    sakka_db::categories::insert(
        &state.pool,
        &CategoryRow {
            space: SPACE.into(),
            slug: "general".into(),
            name: "General".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .unwrap();
    let request = put_request(
        "/spaces/news",
        Some(&session),
        json!({"name": "Research Notes", "theme": "owned"}),
    );

    let (_next, body) = saved_with_next_writer(&state, request).await;

    assert_eq!(body["slug"], SPACE);
    assert_eq!(body["name"], "Research Notes");
    assert_eq!(body["theme"], "owned");
    assert_eq!(body["category_count"], 1);
}

#[tokio::test]
async fn deleting_space_theme_waits_for_the_save_response_snapshot() {
    let (tmp, state, _, _) = operator().await;
    let username = "space-theme-removal";
    let (author, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        username,
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::operators::grant(&state.pool, author)
        .await
        .unwrap();
    seed_space(&state.pool, tmp.path(), SPACE, "public").await;
    grant_space_role(&state.pool, author, SPACE, "space-admin").await;
    let project = state.project_dir.canonicalize().unwrap();
    let (saved, resume) =
        crate::api::auth::credential_race_tests::install("space-update-saved", username);
    let app = crate::api::router(state.clone());
    let update = tokio::spawn(app.clone().oneshot(put_request(
        "/spaces/news",
        Some(&session),
        json!({"theme": "owned"}),
    )));
    timeout(HANG_LIMIT, saved)
        .await
        .expect("the update must reach its save")
        .unwrap();

    let delete = Request::delete("/theme-assignments/space.news")
        .header("cookie", format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    let delete = app.oneshot(delete);
    tokio::pin!(delete);
    let queued = timeout(HANG_LIMIT, async {
        tokio::select! {
            response = &mut delete => Some(response),
            () = async {
                while gate_observe::shared_waiting(&project) == 0 {
                    tokio::task::yield_now().await;
                }
            } => None,
        }
    })
    .await;
    resume.send(()).unwrap();

    let saved = timeout(HANG_LIMIT, update).await.unwrap().unwrap().unwrap();
    let delete_waited = queued.as_ref().is_ok_and(Option::is_none);
    let deleted = match queued {
        Ok(Some(response)) => response,
        _ => timeout(HANG_LIMIT, delete).await.unwrap(),
    }
    .unwrap();

    assert!(delete_waited, "the theme DELETE must queue behind the save");
    assert_eq!(saved.status(), StatusCode::OK);
    let bytes = to_bytes(saved.into_body(), 4096).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["theme"], "owned");
    assert_eq!(deleted.status(), StatusCode::OK);
    assert_eq!(
        sakka_db::theme_assignments::get(&state.pool, "space.news")
            .await
            .unwrap(),
        None
    );
}
