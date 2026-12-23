//! A moved video gets the encode that an upload of it would get.

use super::base_row;
use crate::api::media::load_video_params;
use crate::api::mutation::endpoint_tests::operator;
use crate::api::rbac_http_test::{create_test_user, grant_space_role, post_request, seed_space};
use axum::http::StatusCode;
use sakka_db::settings;
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tower::ServiceExt;

/// File, kind, status and parameters.
type Job = (String, String, String, Option<String>);

/// Move two videos and a picture that another user uploaded, one of them on
/// its own, and return the queued jobs and the parameters an upload would use.
async fn jobs_after_moves(normalize: &str) -> (Vec<Job>, baitai_types::VideoParams) {
    let (tmp, state, admin, session) = operator().await;
    let pool = &state.pool;
    seed_space(pool, tmp.path(), "news", "public").await;
    grant_space_role(pool, admin, "news", "author").await;
    let (uploader, _) = create_test_user(pool, "film-maker", sakka_db::users::Role::User).await;
    for (setting, value) in [
        (settings::MEDIA_CONVERT_VIDEO_NORMALIZE, normalize),
        (settings::MEDIA_CONVERT_VIDEO_OPTIMIZE, "false"),
        (settings::MEDIA_CONVERT_VIDEO_AV1, "false"),
        (settings::MEDIA_CONVERT_VIDEO_CRF, "31"),
    ] {
        settings::set(pool, setting, value).await.unwrap();
    }
    for file in ["a.mov", "c.mov", "d.png"] {
        state
            .backend("local")
            .unwrap()
            .upload(file, b"media bytes", "video/quicktime")
            .await
            .unwrap();
        let row = sakka_db::media::MediaRow {
            uploaded_by: Some(uploader),
            ..base_row(file)
        };
        sakka_db::media::upsert(pool, &row).await.unwrap();
    }
    for (path, body) in [
        (
            "/admin/media/move",
            serde_json::json!({"from":"a.mov","to":"b.mov"}),
        ),
        (
            "/admin/media/bulk-move",
            serde_json::json!({"filenames":["c.mov","d.png"],"target_space":"news"}),
        ),
    ] {
        let response = crate::api::router(state.clone())
            .oneshot(post_request(path, Some(&session), body.clone()))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path} {body}");
    }
    let jobs = sqlx::query_as(
        "SELECT media_filename, kind, status, params_json FROM baitai_jobs ORDER BY media_filename",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    (jobs, load_video_params(pool).await)
}

#[tokio::test]
async fn a_moved_video_is_encoded_like_an_uploaded_one() {
    let (jobs, params) = jobs_after_moves("true").await;
    assert_eq!(params.crf, 31);
    let params = serde_json::to_string(&params).unwrap();
    let expected = ["b.mov", "news/c.mov"].map(|file| {
        (
            file.to_owned(),
            "video".to_owned(),
            "pending".to_owned(),
            Some(params.clone()),
        )
    });
    assert_eq!(jobs, expected);
}

#[tokio::test]
async fn a_moved_video_is_not_encoded_when_encoding_is_off() {
    let (jobs, _) = jobs_after_moves("false").await;
    assert_eq!(jobs, []);
}

/// Move two videos and a picture to another storage, where the bytes of one
/// video do not match its checksum, and return the queued jobs and the
/// parameters an upload would use.
async fn jobs_after_migration(
    delete_source: bool,
    dry_run: bool,
) -> (Vec<(String, String, String, String)>, String) {
    let (tmp, mut state, _, session) = operator().await;
    let state_mut = Arc::get_mut(&mut state).expect("state not shared yet");
    crate::api::media::destination::record_test_local_backend(state_mut, "other");
    state_mut.media_backends.insert(
        "other".into(),
        Arc::new(sakka_media::local::LocalBackend::new(
            &tmp.path().join("other"),
        )),
    );
    let pool = &state.pool;
    settings::set(pool, settings::MEDIA_CONVERT_VIDEO_NORMALIZE, "true")
        .await
        .unwrap();
    let bytes = b"media bytes";
    let sha256: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    for (file, sha256) in [
        ("a.mov", sha256.as_str()),
        ("broken.mov", "deadbeef"),
        ("d.png", sha256.as_str()),
    ] {
        let local = state.backend("local").unwrap();
        local.upload(file, bytes, "video/quicktime").await.unwrap();
        let row = sakka_db::media::MediaRow {
            size: bytes.len() as i64,
            sha256: sha256.to_owned(),
            ..base_row(file)
        };
        sakka_db::media::upsert(pool, &row).await.unwrap();
    }
    sakka_db::test_support::baitai_jobs::finish_video(pool, "a.mov", "local")
        .await
        .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(post_request(
            "/admin/media/migrate",
            Some(&session),
            serde_json::json!({
                "source": "local",
                "destination": "other",
                "filenames": ["a.mov", "broken.mov", "d.png"],
                "delete_source": delete_source,
                "dry_run": dry_run,
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let jobs = sqlx::query_as(
        "SELECT media_filename, backend, kind, params_json FROM baitai_jobs
         WHERE status = 'pending' ORDER BY media_filename",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let params = serde_json::to_string(&load_video_params(pool).await).unwrap();
    (jobs, params)
}

#[tokio::test]
async fn a_video_moved_to_another_storage_is_encoded_again() {
    for delete_source in [true, false] {
        let (jobs, params) = jobs_after_migration(delete_source, false).await;
        let expected = ["a.mov", "other", "video", &params].map(str::to_owned);
        let jobs: Vec<_> = jobs
            .into_iter()
            .map(|(file, backend, kind, params)| [file, backend, kind, params])
            .collect();
        assert_eq!(jobs, [expected], "delete_source {delete_source}");
    }
}

#[tokio::test]
async fn a_preview_of_a_storage_move_queues_no_encode() {
    let (jobs, _) = jobs_after_migration(true, true).await;
    assert_eq!(jobs, []);
}
