//! A refused change of who may see a video, or of its details, leaves its
//! encodes in place.

use crate::api::rbac_http_test::{create_test_user, make_state, put_request};
use axum::http::StatusCode;
use sakka_db::test_support::{HANG_LIMIT, baitai_jobs::finish_video};
use tower::ServiceExt;

/// Ask to change a private video at `path`, with a storage history that is
/// not clear or with a session that ends at `pause`, before the change is
/// stored.
async fn assert_refused(
    pause: &'static str,
    path: &str,
    change: serde_json::Value,
    unclear_history: bool,
    expected: StatusCode,
) {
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
    let (mut started, resume) = crate::api::auth::credential_race_tests::install(pause, USER);
    let request = put_request(path, Some(&session), change);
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
    let blocked = sakka_db::media::uploads::read_blocked(pool, "clip.mov")
        .await
        .unwrap();
    assert!(!blocked);
    let encode = sakka_db::baitai_jobs::video_variant(pool, "clip.mov")
        .await
        .unwrap();
    assert_eq!(encode, Some(true));
}

#[tokio::test]
async fn a_refused_publication_keeps_the_encodes() {
    for (unclear_history, expected) in [
        (true, StatusCode::CONFLICT),
        (false, StatusCode::UNAUTHORIZED),
    ] {
        let change = serde_json::json!({"is_private": false});
        assert_refused(
            "media-visibility-final",
            "/media-visibility/clip.mov",
            change,
            unclear_history,
            expected,
        )
        .await;
    }
}

#[tokio::test]
async fn a_refused_change_of_the_details_keeps_the_encodes() {
    assert_refused(
        "media-metadata-final",
        "/media-metadata/clip.mov",
        serde_json::json!({"alt_text": "A street at night"}),
        false,
        StatusCode::UNAUTHORIZED,
    )
    .await;
}
