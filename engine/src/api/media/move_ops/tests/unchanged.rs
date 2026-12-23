//! A move that is refused or put back, or an upload with a taken name, leaves
//! the videos with their encodes and frees their names.

use super::base_row;
use crate::api::mutation::endpoint_tests::operator;
use crate::api::rbac_http_test::{grant_space_role, post_request, seed_space};
use crate::serve::AppState;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use sakka_db::baitai_jobs::video_variant;
use sakka_db::media::{self, uploads};
use sakka_db::settings;
use sakka_db::test_support::{HANG_LIMIT, baitai_jobs::finish_video};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tower::ServiceExt;

const BYTES: &[u8] = b"\0\0\0\x14ftypqt  video bytes";

struct Setup {
    tmp: tempfile::TempDir,
    state: Arc<AppState>,
    admin: i64,
    session: String,
}

impl Setup {
    /// A project with a second storage, `other`, and the space `news`.
    async fn new() -> Self {
        let (tmp, mut state, admin, session) = operator().await;
        let state_mut = Arc::get_mut(&mut state).expect("state not shared yet");
        crate::api::media::destination::record_test_local_backend(state_mut, "other");
        state_mut.media_backends.insert(
            "other".into(),
            Arc::new(sakka_media::local::LocalBackend::new(
                &tmp.path().join("other"),
            )),
        );
        seed_space(&state.pool, tmp.path(), "news", "public").await;
        grant_space_role(&state.pool, admin, "news", "author").await;
        Self {
            tmp,
            state,
            admin,
            session,
        }
    }

    /// Store a video and give it a finished encode.
    async fn add(&self, name: &str) {
        let local = self.state.backend("local").unwrap();
        local.upload(name, BYTES, "video/quicktime").await.unwrap();
        let row = media::MediaRow {
            size: BYTES.len() as i64,
            sha256: Sha256::digest(BYTES)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            ..base_row(name)
        };
        let pool = &self.state.pool;
        media::upsert(pool, &row).await.unwrap();
        finish_video(pool, name, "local").await.unwrap();
    }

    async fn post(&self, path: &str, body: serde_json::Value) -> StatusCode {
        crate::api::router(self.state.clone())
            .oneshot(post_request(path, Some(&self.session), body))
            .await
            .unwrap()
            .status()
    }

    /// Upload `bytes` as `a.mov` without a space.
    async fn upload(&self, bytes: &[u8]) -> (StatusCode, serde_json::Value) {
        let mut body = b"--part\r\nContent-Disposition: form-data; name=\"file\"; \
            filename=\"a.mov\"\r\nContent-Type: video/quicktime\r\n\r\n"
            .to_vec();
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n--part--\r\n");
        let request = Request::post("/media")
            .header("cookie", format!("sakka_session={}", self.session))
            .header("content-type", "multipart/form-data; boundary=part")
            .body(Body::from(body))
            .unwrap();
        let response = crate::api::router(self.state.clone())
            .oneshot(request)
            .await
            .unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    /// Send a request whose session ends when it reaches `pause`.
    async fn post_revoked_at(
        &self,
        pause: &'static str,
        path: &str,
        body: serde_json::Value,
    ) -> StatusCode {
        let (started, resume) =
            crate::api::auth::credential_race_tests::install(pause, "mutation-operator");
        let request = post_request(path, Some(&self.session), body);
        let answer = tokio::spawn(crate::api::router(self.state.clone()).oneshot(request));
        tokio::time::timeout(HANG_LIMIT, started)
            .await
            .expect("the request reaches the pause")
            .unwrap();
        sakka_db::users::update_password_by_id(&self.state.pool, self.admin, "new-hash")
            .await
            .unwrap();
        resume.send(()).unwrap();
        answer.await.unwrap().unwrap().status()
    }

    async fn assert_unchanged(&self, names: &[&str]) {
        let pool = &self.state.pool;
        for name in names {
            let local = self.state.backend("local").unwrap();
            assert_eq!(local.get(name).await.unwrap(), BYTES, "{name}");
            let row = media::find(pool, name).await.unwrap().unwrap();
            assert_eq!(row.backend, "local", "{name}");
            assert!(!uploads::read_blocked(pool, name).await.unwrap(), "{name}");
            let encode = video_variant(pool, name).await.unwrap();
            assert_eq!(encode, Some(true), "{name}");
        }
    }
}

#[tokio::test]
async fn a_move_to_a_taken_name_keeps_the_encodes_of_both_videos() {
    let setup = Setup::new().await;
    for name in ["a.mov", "news/a.mov"] {
        setup.add(name).await;
    }
    let body = serde_json::json!({"from": "a.mov", "to": "news/a.mov"});
    let status = setup.post("/admin/media/move", body).await;
    assert_eq!(status, StatusCode::CONFLICT);
    setup.assert_unchanged(&["a.mov", "news/a.mov"]).await;

    let body = serde_json::json!({"filenames": ["a.mov"], "target_space": "news"});
    let status = setup.post("/admin/media/bulk-move", body).await;
    assert_ne!(status, StatusCode::OK);
    setup.assert_unchanged(&["a.mov", "news/a.mov"]).await;
}

#[tokio::test]
async fn a_move_that_is_put_back_keeps_the_encodes() {
    for (pause, path, body) in [
        (
            "media-move-metadata",
            "/admin/media/move",
            serde_json::json!({"from": "a.mov", "to": "news/a.mov"}),
        ),
        (
            "media-bulk-move-metadata",
            "/admin/media/bulk-move",
            serde_json::json!({"filenames": ["a.mov", "b.mov"], "target_space": "news"}),
        ),
    ] {
        let setup = Setup::new().await;
        for name in ["a.mov", "b.mov"] {
            setup.add(name).await;
        }
        let status = setup.post_revoked_at(pause, path, body).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
        setup.assert_unchanged(&["a.mov", "b.mov"]).await;
    }
}

#[tokio::test]
async fn a_storage_move_that_is_refused_keeps_the_encodes() {
    let setup = Setup::new().await;
    setup.add("a.mov").await;
    let body = serde_json::json!({
        "source": "local", "destination": "other", "filenames": ["a.mov"], "delete_source": true,
    });
    let status = setup
        .post_revoked_at("media-migrate-metadata", "/admin/media/migrate", body)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    setup.assert_unchanged(&["a.mov"]).await;
}

#[tokio::test]
async fn a_storage_move_that_copies_nothing_keeps_the_encodes() {
    let setup = Setup::new().await;
    for name in ["taken.mov", "altered.mov"] {
        setup.add(name).await;
    }
    let other = setup.state.backend("other").unwrap();
    let existing = b"another file";
    other
        .upload("taken.mov", existing, "video/quicktime")
        .await
        .unwrap();
    // The row names other bytes than the storage holds.
    sqlx::query("UPDATE media SET sha256 = 'other' WHERE filename = 'altered.mov'")
        .execute(&setup.state.pool)
        .await
        .unwrap();
    let body = serde_json::json!({
        "source": "local", "destination": "other", "filenames": ["taken.mov", "altered.mov"],
        "delete_source": true,
    });
    let status = setup.post("/admin/media/migrate", body).await;
    assert_ne!(status, StatusCode::OK);
    setup.assert_unchanged(&["taken.mov", "altered.mov"]).await;
    assert_eq!(other.get("taken.mov").await.unwrap(), existing);
    assert!(other.get("altered.mov").await.is_err());
    assert!(setup.tmp.path().join("media/taken.mov").exists());
}

#[tokio::test]
async fn an_upload_leaves_a_file_with_its_name_as_it_was() {
    let another = b"\0\0\0\x14ftypqt  other bytes";
    for (site_cap, bytes, expected) in [
        ("0", another.as_slice(), StatusCode::OK),
        ("0", BYTES, StatusCode::OK),
        ("1", another.as_slice(), StatusCode::INSUFFICIENT_STORAGE),
    ] {
        let setup = Setup::new().await;
        let pool = &setup.state.pool;
        for (setting, value) in [
            (settings::MEDIA_CONVERT_VIDEO_NORMALIZE, "false"),
            (settings::MEDIA_CONVERT_VIDEO_OPTIMIZE, "false"),
            (settings::MEDIA_CONVERT_VIDEO_AV1, "false"),
            (settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES, "0"),
            (settings::MEDIA_UPLOAD_SITE_CAP_BYTES, site_cap),
        ] {
            settings::set(pool, setting, value).await.unwrap();
        }
        setup.add("a.mov").await;
        // The source copy stays, so the name keeps an earlier claim.
        let body = serde_json::json!({
            "source": "local", "destination": "other", "filenames": ["a.mov"],
        });
        let status = setup.post("/admin/media/migrate", body).await;
        assert_eq!(status, StatusCode::OK);
        finish_video(pool, "a.mov", "other").await.unwrap();
        let before = media::find(pool, "a.mov").await.unwrap().unwrap();

        let (status, answer) = setup.upload(bytes).await;
        assert_eq!(status, expected, "{answer}");
        if status == StatusCode::OK {
            assert_eq!(answer[0]["name"], "a-2.mov");
        }
        let after = media::find(pool, "a.mov").await.unwrap().unwrap();
        assert_eq!(after.sha256, before.sha256);
        assert_eq!(after.backend, "other");
        assert!(!after.is_private);
        let other = setup.state.backend("other").unwrap();
        assert_eq!(other.get("a.mov").await.unwrap(), BYTES);
        assert!(!uploads::read_blocked(pool, "a.mov").await.unwrap());
        let encode = video_variant(pool, "a.mov").await.unwrap();
        assert_eq!(encode, Some(true));
    }
}
