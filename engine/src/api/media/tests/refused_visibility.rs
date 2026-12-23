//! A refused change of who may see a video leaves its encodes in place.

use crate::api::rbac_http_test::{create_test_user, make_state, put_request};
use axum::http::StatusCode;
use sakka_db::test_support::{HANG_LIMIT, baitai_jobs::finish_video};
use tower::ServiceExt;

/// Ask to make a private video public, with a storage history that is not
/// clear or with a session that ends before the change is stored.
async fn assert_refused(unclear_history: bool, expected: StatusCode) {
    const USER: &str = "film-maker";
    let tmp = tempfile::tempdir().unwrap();
    let state = make_state(tmp.path()).await;
    let pool = &state.pool;
    let (user, session) = create_test_user(pool, USER, sakka_db::users::Role::User).await;
    let row = sakka_db::media::MediaRow {
        filename: "clip.mov".into(),
        content_type: "video/quicktime".into(),
        size: 1,
        sha256: "sha-clip".into(),
        uploaded_at: 1,
        uploaded_by: Some(user),
        backend: "local".into(),
        is_private: true,
        probe_json: None,
    };
    sakka_db::media::upsert(pool, &row).await.unwrap();
    finish_video(pool, "clip.mov", "local").await.unwrap();
    if unclear_history {
        sqlx::query(sakka_db::sq(
            "INSERT INTO media_uploads
                 (filename, token, uploaded_by, pending, verified, retain_authority)
             VALUES ('clip.mov', 'earlier', $1, FALSE, TRUE, TRUE)",
        ))
        .bind(user)
        .execute(pool)
        .await
        .unwrap();
    }
    let (mut started, resume) =
        crate::api::auth::credential_race_tests::install("media-visibility-final", USER);
    let request = put_request(
        "/media-visibility/clip.mov",
        Some(&session),
        serde_json::json!({"is_private": false}),
    );
    let mut answer = tokio::spawn(crate::api::router(state.clone()).oneshot(request));
    let status = tokio::time::timeout(HANG_LIMIT, async {
        tokio::select! {
            answer = &mut answer => return answer.unwrap().unwrap().status(),
            started = &mut started => started.unwrap(),
        }
        sakka_db::users::update_password_by_id(pool, user, "new-hash")
            .await
            .unwrap();
        resume.send(()).unwrap();
        answer.await.unwrap().unwrap().status()
    })
    .await
    .expect("the request is answered");
    assert_eq!(status, expected);

    let stored = sakka_db::media::find(pool, "clip.mov")
        .await
        .unwrap()
        .unwrap();
    assert!(stored.is_private);
    let encode = sakka_db::baitai_jobs::video_variant(pool, "clip.mov")
        .await
        .unwrap();
    assert_eq!(encode, Some(true));
}

#[tokio::test]
async fn a_refused_publication_keeps_the_encodes() {
    assert_refused(true, StatusCode::CONFLICT).await;
    assert_refused(false, StatusCode::UNAUTHORIZED).await;
}
