//! A second server can take a media file over while a request of this one
//! still works on it. The request must then change nothing, and must leave
//! the file to the server that has it.

use crate::api::rbac_http_test::{create_test_user, make_state, put_request};
use axum::http::Request;
use sakka_db::test_support::HANG_LIMIT;
use tower::ServiceExt;

/// Send `request` as `username`, let another server take `filename` over
/// while the request waits at `pause`, and assert that it fails and leaves
/// the file taken.
pub(in crate::api::media) async fn assert_stopped(
    state: &std::sync::Arc<crate::serve::AppState>,
    (pause, username): (&'static str, &str),
    request: Request<axum::body::Body>,
    filename: &str,
) {
    let (mut started, resume) = crate::api::auth::credential_race_tests::install(pause, username);
    let mut answer = tokio::spawn(crate::api::router(state.clone()).oneshot(request));
    let status = tokio::time::timeout(HANG_LIMIT, async {
        tokio::select! {
            answer = &mut answer => {
                panic!("answered before {pause}: {}", answer.unwrap().unwrap().status());
            }
            started = &mut started => started.unwrap(),
        }
        take_over(&state.pool, filename).await;
        resume.send(()).unwrap();
        answer.await.unwrap().unwrap().status()
    })
    .await
    .expect("the request is answered");
    assert!(!status.is_success(), "{pause}: {status}");
    assert_taken(&state.pool, filename).await;
}

/// What another server that takes the claim on `filename` over writes.
pub(in crate::api::media) async fn take_over(pool: &sakka_db::Pool, filename: &str) {
    let taken = sqlx::query(sakka_db::sq(
        "UPDATE media_uploads SET token = 'another server' WHERE filename = $1",
    ))
    .bind(filename)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(taken.rows_affected(), 1, "{filename} was claimed");
}

pub(in crate::api::media) async fn assert_taken(pool: &sakka_db::Pool, filename: &str) {
    let claim: Option<(String, bool)> = sqlx::query_as(sakka_db::sq(
        "SELECT token, pending FROM media_uploads WHERE filename = $1",
    ))
    .bind(filename)
    .fetch_optional(pool)
    .await
    .unwrap();
    assert_eq!(claim, Some(("another server".to_owned(), true)));
}

/// Ask for `change` at `path` for a private image, which another server takes
/// over at `pause`. Returns the image's row and details afterwards.
async fn change_taken_over(
    pause: &'static str,
    path: &str,
    change: serde_json::Value,
) -> (sakka_db::media::MediaRow, Option<String>) {
    const USER: &str = "photographer";
    const FILE: &str = "harbour.png";
    let tmp = tempfile::tempdir().unwrap();
    let state = make_state(tmp.path()).await;
    let (user, session) = create_test_user(&state.pool, USER, sakka_db::users::Role::User).await;
    let row = sakka_db::media::MediaRow {
        filename: FILE.into(),
        content_type: "image/png".into(),
        size: 1,
        sha256: "sha-harbour".into(),
        uploaded_at: 1,
        uploaded_by: Some(user),
        backend: "local".into(),
        is_private: true,
        probe_json: None,
    };
    sakka_db::media::upsert(&state.pool, &row).await.unwrap();
    let request = put_request(&format!("{path}/{FILE}"), Some(&session), change);
    assert_stopped(&state, (pause, USER), request, FILE).await;
    let row = sakka_db::media::find(&state.pool, FILE)
        .await
        .unwrap()
        .unwrap();
    let alt_text: Option<Option<String>> = sqlx::query_scalar(sakka_db::sq(
        "SELECT alt_text FROM media_metadata WHERE filename = $1",
    ))
    .bind(FILE)
    .fetch_optional(&state.pool)
    .await
    .unwrap();
    (row, alt_text.flatten())
}

#[tokio::test]
async fn a_file_taken_over_does_not_become_public() {
    let (row, _) = change_taken_over(
        "media-visibility-final",
        "/media-visibility",
        serde_json::json!({"is_private": false}),
    )
    .await;
    assert!(row.is_private);
}

#[tokio::test]
async fn a_file_taken_over_keeps_its_details() {
    let (_, alt_text) = change_taken_over(
        "media-metadata-final",
        "/media-metadata",
        serde_json::json!({"alt_text": "Boats at the quay"}),
    )
    .await;
    assert_eq!(alt_text, None);
}
