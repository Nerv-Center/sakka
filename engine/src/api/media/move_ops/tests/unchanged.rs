//! A move that is refused or put back, or an upload with a taken name, leaves
//! the videos with their encodes and frees their names.

use super::{base_row, old_name::record_earlier_use};
use crate::api::mutation::endpoint_tests::operator;
use crate::api::rbac_http_test::{grant_space_role, post_request, seed_space};
use crate::serve::AppState;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use sakka_db::baitai_jobs::video_variant;
use sakka_db::media::{self, uploads};
use sakka_db::settings;
use sakka_db::test_support::{
    HANG_LIMIT, allow_write, baitai_jobs::finish_video, reject_commit, reject_write,
    reject_write_when,
};
use sakka_media::{MediaBackend, MediaEntry, UploadNewError, local::LocalBackend};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

pub(super) const BYTES: &[u8] = b"\0\0\0\x14ftypqt  video bytes";

pub(super) struct Setup {
    pub(super) tmp: tempfile::TempDir,
    pub(super) state: Arc<AppState>,
    admin: i64,
    pub(super) session: String,
}

impl Setup {
    /// A project with a second storage, `other`, and the space `news`.
    pub(super) async fn new() -> Self {
        let (tmp, mut state, admin, session) = operator().await;
        let state_mut = Arc::get_mut(&mut state).expect("state not shared yet");
        crate::api::media::destination::record_test_local_backend(state_mut, "other");
        state_mut.media_backends.insert(
            "other".into(),
            Arc::new(LocalBackend::new(&tmp.path().join("other"))),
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

    /// The same, with `other` being [`Interrupted`].
    async fn interrupted(failing: &str, stored: bool) -> Self {
        Self::with_other(Some(failing), stored, false).await
    }

    async fn with_other(failing: Option<&str>, stored: bool, undeletable: bool) -> Self {
        let mut setup = Self::new().await;
        let other = Interrupted {
            storage: LocalBackend::new(&setup.tmp.path().join("other")),
            failing: Mutex::new(failing.map(str::to_owned)),
            stored,
            undeletable,
        };
        Arc::get_mut(&mut setup.state)
            .expect("state not shared yet")
            .media_backends
            .insert("other".into(), Arc::new(other));
        setup
    }

    /// Store a video and give it a finished encode.
    pub(super) async fn add(&self, name: &str) {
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

    /// Make every file private or public, uploaded by the administrator.
    async fn set_private(&self, private: bool) {
        sqlx::query("UPDATE media SET uploaded_by = $1, is_private = $2")
            .bind(self.admin)
            .bind(private)
            .execute(&self.state.pool)
            .await
            .unwrap();
    }

    pub(super) async fn post(&self, path: &str, body: serde_json::Value) -> StatusCode {
        crate::api::router(self.state.clone())
            .oneshot(post_request(path, Some(&self.session), body))
            .await
            .unwrap()
            .status()
    }

    /// Move files to another storage and return the answer.
    pub(super) async fn migrate(&self, body: serde_json::Value) -> serde_json::Value {
        let (status, answer) = self.answer("/admin/media/migrate", body).await;
        assert_eq!(status, StatusCode::OK);
        answer
    }

    pub(super) async fn answer(
        &self,
        path: &str,
        body: serde_json::Value,
    ) -> (StatusCode, serde_json::Value) {
        let request = post_request(path, Some(&self.session), body);
        let response = crate::api::router(self.state.clone())
            .oneshot(request)
            .await
            .unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    pub(super) async fn delete(&self, name: &str) -> StatusCode {
        let request = Request::delete(format!("/media/{name}"))
            .header("cookie", format!("sakka_session={}", self.session))
            .body(Body::empty())
            .unwrap();
        crate::api::router(self.state.clone())
            .oneshot(request)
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
    pub(super) async fn post_revoked_at(
        &self,
        pause: &'static str,
        path: &str,
        body: serde_json::Value,
    ) -> StatusCode {
        self.post_revoked_after(pause, path, body, || {}).await
    }

    /// The same, with `meanwhile` run before the request goes on.
    async fn post_revoked_after(
        &self,
        pause: &'static str,
        path: &str,
        body: serde_json::Value,
        meanwhile: impl FnOnce(),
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
        meanwhile();
        resume.send(()).unwrap();
        answer.await.unwrap().unwrap().status()
    }

    /// Whether a later file under `name` has to be private, because older
    /// files of that name may remain.
    pub(super) async fn has_record(&self, name: &str) -> bool {
        let pool = &self.state.pool;
        let claim = uploads::acquire(pool, &[name.to_owned()], None, true, false, false)
            .await
            .unwrap()
            .expect("the name is free");
        let retained = claim.retained();
        claim.finish_unchanged().await.unwrap();
        retained
    }

    /// Wait until the dropped claim of `name` is ended, and check that the
    /// file can be read and has the `record` it had before.
    async fn assert_put_back(&self, name: &str, record: bool, case: &str) {
        let pool = &self.state.pool;
        let freed = async {
            while uploads::read_blocked(pool, name).await.unwrap() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(HANG_LIMIT, freed)
            .await
            .unwrap_or_else(|_| panic!("{name} stays blocked, {case}"));
        assert_eq!(self.has_record(name).await, record, "{name}, {case}");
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

/// Check that the answer to a storage move names the files in `names`, and no
/// other, as left on the source because the destination had them.
pub(super) fn assert_source_kept(answer: &serde_json::Value, names: &[&str]) {
    let failed = answer["failed"].as_array().unwrap();
    let mut kept = Vec::new();
    for failure in failed {
        let error = failure["error"].as_str().unwrap();
        assert!(
            error.starts_with("The file was moved. The old copy was kept, because ")
                && [" this file.", " one of its encoded versions."]
                    .iter()
                    .any(|had| error.ends_with(&format!(" already had{had}"))),
            "{answer}"
        );
        kept.push(failure["filename"].as_str().unwrap());
    }
    kept.sort_unstable();
    assert_eq!(kept, names, "{answer}");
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
async fn the_log_names_each_file_that_could_not_be_put_back() {
    for (pause, path, body, names) in [
        (
            "media-move-metadata",
            "/admin/media/move",
            serde_json::json!({"from": "a.mov", "to": "news/a.mov"}),
            vec!["a.mov"],
        ),
        (
            "media-bulk-move-metadata",
            "/admin/media/bulk-move",
            serde_json::json!({"filenames": ["a.mov", "b.mov"], "target_space": "news"}),
            vec!["a.mov", "b.mov"],
        ),
    ] {
        let setup = Setup::new().await;
        for name in &names {
            setup.add(name).await;
        }
        let logs = crate::log_capture::LogCapture::start();
        // Another file appears under each old name.
        let status = setup
            .post_revoked_after(pause, path, body, || {
                for name in &names {
                    std::fs::write(setup.tmp.path().join("media").join(name), "new").unwrap();
                }
            })
            .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{path}");
        let text = logs.text();
        for name in &names {
            let file = format!("from={name} to=news/{name} storage=local");
            let lines = text.lines().filter(|line| line.contains(&file)).count();
            assert_eq!(lines, 1, "{file} in {text}");
        }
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

/// A storage where the next write of `failing` ends without a known result,
/// after storing the file when `stored`. No deletion works when `undeletable`.
struct Interrupted {
    storage: LocalBackend,
    failing: Mutex<Option<String>>,
    stored: bool,
    undeletable: bool,
}

#[async_trait::async_trait]
impl MediaBackend for Interrupted {
    async fn upload(&self, name: &str, data: &[u8], mime: &str) -> anyhow::Result<MediaEntry> {
        self.storage.upload(name, data, mime).await
    }
    async fn upload_new(
        &self,
        name: &str,
        data: &[u8],
        mime: &str,
    ) -> Result<MediaEntry, UploadNewError> {
        let fails = {
            let mut failing = self.failing.lock().unwrap();
            failing.take_if(|failing| failing == name).is_some()
        };
        if !fails {
            return self.storage.upload_new(name, data, mime).await;
        }
        if self.stored {
            self.storage.upload_new(name, data, mime).await?;
        }
        Err(UploadNewError::Unknown(anyhow::anyhow!(
            "connection closed"
        )))
    }
    async fn get(&self, name: &str) -> anyhow::Result<Vec<u8>> {
        self.storage.get(name).await
    }
    async fn delete(&self, name: &str) -> anyhow::Result<()> {
        anyhow::ensure!(!self.undeletable, "the storage does not answer");
        self.storage.delete(name).await
    }
    async fn list(&self) -> anyhow::Result<Vec<MediaEntry>> {
        self.storage.list().await
    }
    async fn rename(&self, from: &str, to: &str) -> anyhow::Result<MediaEntry> {
        self.storage.rename(from, to).await
    }
}

#[tokio::test]
async fn a_storage_move_with_an_unknown_result_can_be_tried_again() {
    let thumbnail = sakka_media::variants::thumbnail_path("a.mov");
    for failing in ["a.mov", thumbnail.as_str()] {
        for stored in [false, true] {
            let case = format!("{failing}, stored: {stored}");
            let setup = Setup::interrupted(failing, stored).await;
            setup.add("a.mov").await;
            let local = setup.state.backend("local").unwrap();
            local
                .upload(&thumbnail, b"picture", "image/jpeg")
                .await
                .unwrap();
            let body = serde_json::json!({
                "source": "local", "destination": "other", "filenames": ["a.mov"],
                "delete_source": true,
            });
            let status = setup.post("/admin/media/migrate", body.clone()).await;
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{case}");
            setup.assert_unchanged(&["a.mov"]).await;
            // Only a copy with a known result is deleted.
            let copy_remains = failing == "a.mov" && stored;
            assert!(setup.has_record("a.mov").await, "{case}");
            let other = setup.state.backend("other").unwrap();
            assert_eq!(other.get("a.mov").await.is_ok(), copy_remains, "{case}");

            let answer = setup.migrate(body).await;
            let pool = &setup.state.pool;
            let row = media::find(pool, "a.mov").await.unwrap().unwrap();
            assert_eq!(row.backend, "other", "{case}");
            assert_eq!(other.get("a.mov").await.unwrap(), BYTES, "{case}");
            assert!(!uploads::read_blocked(pool, "a.mov").await.unwrap());
            // The source is deleted only when this try wrote every copy.
            assert_eq!(local.get("a.mov").await.is_ok(), stored, "{case}");
            assert_eq!(local.get(&thumbnail).await.is_ok(), stored, "{case}");
            let kept = if stored { vec!["a.mov"] } else { vec![] };
            assert_source_kept(&answer, &kept);
        }
    }
}

#[tokio::test]
async fn a_refused_thumbnail_copy_leaves_a_record_only_when_a_copy_remains() {
    let thumbnail = sakka_media::variants::thumbnail_path("a.mov");
    for deletable in [true, false] {
        let setup = Setup::with_other(None, false, !deletable).await;
        setup.add("a.mov").await;
        // The other storage has another thumbnail, so it refuses the copy.
        for (storage, picture) in [("local", b"picture"), ("other", b"another")] {
            let storage = setup.state.backend(storage).unwrap();
            storage
                .upload(&thumbnail, picture, "image/jpeg")
                .await
                .unwrap();
        }
        let body = serde_json::json!({
            "source": "local", "destination": "other", "filenames": ["a.mov"],
            "delete_source": true,
        });
        let status = setup.post("/admin/media/migrate", body).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        setup.assert_unchanged(&["a.mov"]).await;
        let other = setup.state.backend("other").unwrap();
        assert_eq!(other.get("a.mov").await.is_err(), deletable);
        assert_eq!(other.get(&thumbnail).await.unwrap(), b"another");
        assert_eq!(setup.has_record("a.mov").await, !deletable);
    }
}

#[tokio::test]
async fn a_repeated_storage_move_keeps_a_public_file_public_and_a_private_one_private() {
    for private in [false, true] {
        let setup = Setup::interrupted("a.mov", false).await;
        let pool = &setup.state.pool;
        setup.add("a.mov").await;
        setup.set_private(private).await;
        record_earlier_use(pool, "a.mov").await;
        let body = serde_json::json!({
            "source": "local", "destination": "other", "filenames": ["a.mov"],
            "delete_source": true,
        });
        for (status, storage) in [
            (StatusCode::INTERNAL_SERVER_ERROR, "local"),
            (StatusCode::OK, "other"),
        ] {
            let answer = setup.post("/admin/media/migrate", body.clone()).await;
            assert_eq!(answer, status);
            let row = media::find(pool, "a.mov").await.unwrap().unwrap();
            assert_eq!(row.backend, storage);
            assert_eq!(row.is_private, private, "on {storage}");
        }
    }
}

#[tokio::test]
async fn a_move_after_a_storage_move_is_only_made_private_by_the_new_name() {
    for (path, body) in [
        (
            "/admin/media/move",
            serde_json::json!({"from": "a.mov", "to": "news/a.mov"}),
        ),
        (
            "/admin/media/bulk-move",
            serde_json::json!({"filenames": ["a.mov"], "target_space": "news"}),
        ),
    ] {
        for private in [false, true] {
            for new_name_used in [false, true] {
                let case = format!("{path}, private: {private}, used: {new_name_used}");
                let setup = Setup::new().await;
                let pool = &setup.state.pool;
                setup.add("a.mov").await;
                setup.set_private(private).await;
                if new_name_used {
                    record_earlier_use(pool, "news/a.mov").await;
                }
                // The source copy stays, so the old name has a record too.
                let copy = serde_json::json!({
                    "source": "local", "destination": "other", "filenames": ["a.mov"],
                });
                let status = setup.post("/admin/media/migrate", copy).await;
                assert_eq!(status, StatusCode::OK, "{case}");
                let status = setup.post(path, body.clone()).await;
                assert_eq!(status, StatusCode::OK, "{case}");
                let row = media::find(pool, "news/a.mov").await.unwrap().unwrap();
                assert_eq!(row.is_private, private || new_name_used, "{case}");
            }
        }
    }
}

#[tokio::test]
async fn a_name_whose_source_copy_stays_behind_is_only_used_again_as_private() {
    let setup = Setup::new().await;
    setup.add("a.mov").await;
    setup.set_private(false).await;
    // A folder in place of the thumbnail, which no deletion removes.
    let thumbnail = sakka_media::variants::thumbnail_path("a.mov");
    let folder = setup.tmp.path().join("media").join(thumbnail);
    std::fs::create_dir_all(folder.join("inside")).unwrap();
    let body = serde_json::json!({
        "source": "local", "destination": "other", "filenames": ["a.mov"],
        "delete_source": true,
    });
    let status = setup.post("/admin/media/migrate", body).await;
    assert_eq!(status, StatusCode::OK);
    let pool = &setup.state.pool;
    let moved = media::find(pool, "a.mov").await.unwrap().unwrap();
    assert_eq!(moved.backend, "other");
    assert!(!moved.is_private);
    assert!(!uploads::read_blocked(pool, "a.mov").await.unwrap());
    let local = setup.state.backend("local").unwrap();
    assert_eq!(local.get("a.mov").await.unwrap(), BYTES);

    assert_eq!(setup.delete("a.mov").await, StatusCode::OK);
    let public = uploads::reserve(pool, &moved, moved.uploaded_by, true).await;
    assert!(public.unwrap().is_none());
    let later = media::MediaRow {
        is_private: true,
        ..moved
    };
    let (claim, _) = uploads::reserve(pool, &later, later.uploaded_by, true)
        .await
        .unwrap()
        .expect("the name is free");
    let published = uploads::publish(claim, &later, later.uploaded_by)
        .await
        .unwrap();
    assert!(published.is_private);
}

#[tokio::test]
async fn a_bulk_move_that_meets_a_database_error_puts_its_files_back() {
    let setup = Setup::new().await;
    for name in ["a.mov", "b.mov", "news/b.mov"] {
        setup.add(name).await;
    }
    // The second file has a taken name, and freeing it again fails.
    let pool = &setup.state.pool;
    reject_write_when(pool, "media_uploads", "DELETE", "OLD.filename = 'b.mov'").await;
    let body = serde_json::json!({"filenames": ["a.mov", "b.mov"], "target_space": "news"});
    let status = setup.post("/admin/media/bulk-move", body).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    setup.assert_unchanged(&["a.mov"]).await;
    let local = setup.state.backend("local").unwrap();
    assert!(local.get("news/a.mov").await.is_err());
}

#[tokio::test]
async fn a_local_move_to_a_name_taken_on_disk_leaves_the_file_as_it_was() {
    for (path, body) in [
        (
            "/admin/media/move",
            serde_json::json!({"from": "blog/a.mov", "to": "a.mov"}),
        ),
        (
            "/admin/media/bulk-move",
            serde_json::json!({"filenames": ["blog/a.mov"], "target_space": ""}),
        ),
    ] {
        let setup = Setup::new().await;
        let pool = &setup.state.pool;
        seed_space(pool, setup.tmp.path(), "blog", "public").await;
        grant_space_role(pool, setup.admin, "blog", "author").await;
        for name in ["a.mov", "blog/a.mov"] {
            setup.add(name).await;
        }
        // The first file leaves its name, but its source copy stays there.
        let copy = serde_json::json!({
            "source": "local", "destination": "other", "filenames": ["a.mov"],
        });
        let status = setup.post("/admin/media/migrate", copy).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        let away = serde_json::json!({"from": "a.mov", "to": "news/a.mov"});
        let status = setup.post("/admin/media/move", away).await;
        assert_eq!(status, StatusCode::OK, "{path}");

        let status = setup.post(path, body.clone()).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{path}");
        setup.assert_unchanged(&["blog/a.mov"]).await;

        std::fs::remove_file(setup.tmp.path().join("media/a.mov")).unwrap();
        let status = setup.post(path, body).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert!(media::find(pool, "a.mov").await.unwrap().is_some());
        assert!(!uploads::read_blocked(pool, "a.mov").await.unwrap());
    }
}

#[tokio::test]
async fn a_database_error_before_the_first_write_leaves_the_file_as_it_was() {
    let single = serde_json::json!({"from": "a.mov", "to": "news/a.mov"});
    let batch = serde_json::json!({"filenames": ["a.mov"], "target_space": "news"});
    let storage = serde_json::json!({
        "source": "local", "destination": "other", "filenames": ["a.mov"],
        "delete_source": true,
    });
    // A move to another storage ends before it copies anything when the row
    // does not match the stored file.
    for (path, body, row_change) in [
        ("/admin/media/move", &single, None),
        ("/admin/media/bulk-move", &batch, None),
        ("/admin/media/migrate", &storage, Some("sha256 = 'other'")),
        ("/admin/media/migrate", &storage, Some("size = -1")),
    ] {
        for record in [false, true] {
            let case = format!("{path}, {row_change:?}, record: {record}");
            let setup = Setup::new().await;
            let pool = &setup.state.pool;
            for name in ["a.mov", "news/a.mov"] {
                setup.add(name).await;
                if record {
                    record_earlier_use(pool, name).await;
                }
            }
            if let Some(change) = row_change {
                let change = format!("UPDATE media SET {change} WHERE filename = 'a.mov'");
                sqlx::query(sqlx::AssertSqlSafe(change))
                    .execute(pool)
                    .await
                    .unwrap();
            }
            // The request is refused, by the taken name or the changed row,
            // and the database fails while its claim is ended.
            reject_write(pool, "automatic_video_variants", "UPDATE").await;
            let status = setup.post(path, body.clone()).await;
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{case}");
            allow_write(pool, "automatic_video_variants", "UPDATE").await;
            for name in ["a.mov", "news/a.mov"] {
                setup.assert_put_back(name, record, &case).await;
                let local = setup.state.backend("local").unwrap();
                assert_eq!(local.get(name).await.unwrap(), BYTES, "{case}");
            }
        }
    }
}

#[tokio::test]
async fn a_copy_whose_record_fails_leaves_the_file_readable() {
    let thumbnail = sakka_media::variants::thumbnail_path("a.mov");
    // The write whose result is unknown, or none: then the source stays
    // behind after the move.
    for failing in [Some("a.mov"), Some(thumbnail.as_str()), None] {
        let case = format!("{failing:?}");
        let setup = Setup::with_other(failing, false, false).await;
        let pool = &setup.state.pool;
        setup.add("a.mov").await;
        let local = setup.state.backend("local").unwrap();
        if failing.is_some() {
            local
                .upload(&thumbnail, b"picture", "image/jpeg")
                .await
                .unwrap();
        } else {
            // A folder in place of the thumbnail, which no deletion removes.
            let folder = setup.tmp.path().join("media").join(&thumbnail);
            std::fs::create_dir_all(folder.join("inside")).unwrap();
        }
        // Only the record of a file that is still claimed fails.
        let condition = "NEW.retain_authority AND NOT NEW.verified";
        reject_write_when(pool, "media_uploads", "UPDATE", condition).await;
        let body = serde_json::json!({
            "source": "local", "destination": "other", "filenames": ["a.mov"],
            "delete_source": true,
        });
        let status = setup.post("/admin/media/migrate", body).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{case}");
        let freed = async {
            while uploads::read_blocked(pool, "a.mov").await.unwrap() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(HANG_LIMIT, freed)
            .await
            .unwrap_or_else(|_| panic!("the file stays blocked, {case}"));
        allow_write(pool, "media_uploads", "UPDATE").await;
        assert!(setup.has_record("a.mov").await, "{case}");
        let row = media::find(pool, "a.mov").await.unwrap().unwrap();
        let expected = if failing.is_some() { "local" } else { "other" };
        assert_eq!(row.backend, expected, "{case}");
    }
}

#[tokio::test]
async fn a_storage_move_the_database_did_not_record_keeps_the_original_in_use() {
    for (table, event) in [("media", "UPDATE"), ("audit_log", "INSERT")] {
        let setup = Setup::new().await;
        let pool = &setup.state.pool;
        setup.add("a.mov").await;
        let thumbnail = sakka_media::variants::thumbnail_path("a.mov");
        let local = setup.state.backend("local").unwrap();
        local
            .upload(&thumbnail, b"picture", "image/jpeg")
            .await
            .unwrap();
        reject_write(pool, table, event).await;
        let body = serde_json::json!({
            "source": "local", "destination": "other", "filenames": ["a.mov"],
            "delete_source": true,
        });
        let status = setup.post("/admin/media/migrate", body.clone()).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{table}");
        allow_write(pool, table, event).await;
        setup.assert_unchanged(&["a.mov"]).await;
        let other = setup.state.backend("other").unwrap();
        assert_eq!(other.get("a.mov").await.unwrap(), BYTES, "{table}");
        assert!(setup.has_record("a.mov").await, "{table}");

        // The next try finds its own copy, the thumbnail included.
        assert_source_kept(&setup.migrate(body).await, &["a.mov"]);
        assert_eq!(local.get("a.mov").await.unwrap(), BYTES, "{table}");
        let row = media::find(pool, "a.mov").await.unwrap().unwrap();
        assert_eq!(row.backend, "other", "{table}");
        assert!(!uploads::read_blocked(pool, "a.mov").await.unwrap());
    }
}

#[tokio::test]
async fn a_storage_move_that_ends_early_keeps_a_copy_it_did_not_write() {
    let thumbnail = sakka_media::variants::thumbnail_path("a.mov");
    for refused in [false, true] {
        let setup = Setup::new().await;
        setup.add("a.mov").await;
        let other = setup.state.backend("other").unwrap();
        other
            .upload("a.mov", BYTES, "video/quicktime")
            .await
            .unwrap();
        let local = setup.state.backend("local").unwrap();
        local
            .upload(&thumbnail, b"picture", "image/jpeg")
            .await
            .unwrap();
        let body = serde_json::json!({
            "source": "local", "destination": "other", "filenames": ["a.mov"],
            "delete_source": true,
        });
        if refused {
            let status = setup
                .post_revoked_at("media-migrate-metadata", "/admin/media/migrate", body)
                .await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
            // The thumbnail is from this move.
            assert!(other.get(&thumbnail).await.is_err());
        } else {
            other
                .upload(&thumbnail, b"another", "image/jpeg")
                .await
                .unwrap();
            let status = setup.post("/admin/media/migrate", body).await;
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
            assert_eq!(other.get(&thumbnail).await.unwrap(), b"another");
        }
        assert_eq!(other.get("a.mov").await.unwrap(), BYTES);
        setup.assert_unchanged(&["a.mov"]).await;
        assert!(setup.has_record("a.mov").await);
    }
}

#[tokio::test]
async fn a_database_error_that_leaves_the_files_place_unknown_blocks_it() {
    let single = serde_json::json!({"from": "a.mov", "to": "news/a.mov"});
    let batch = serde_json::json!({"filenames": ["a.mov"], "target_space": "news"});
    let storage = serde_json::json!({
        "source": "local", "destination": "other", "filenames": ["a.mov"],
        "delete_source": true,
    });
    for (path, body, blocked) in [
        ("/admin/media/move", single, vec!["a.mov", "news/a.mov"]),
        ("/admin/media/bulk-move", batch, vec!["a.mov", "news/a.mov"]),
        ("/admin/media/migrate", storage, vec!["a.mov"]),
    ] {
        let setup = Setup::new().await;
        let pool = &setup.state.pool;
        setup.add("a.mov").await;
        if path.ends_with("migrate") {
            reject_commit(pool, "audit_log").await;
        } else {
            reject_write(pool, "audit_log", "INSERT").await;
        }
        let status = setup.post(path, body).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{path}");
        let ended = async {
            let pending = "SELECT COUNT(*) FROM media_uploads WHERE pending = TRUE";
            while sqlx::query_scalar::<_, i64>(pending)
                .fetch_one(pool)
                .await
                .unwrap()
                > 0
            {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(HANG_LIMIT, ended)
            .await
            .expect("the dropped claim is ended");
        for name in blocked {
            let is_blocked = uploads::read_blocked(pool, name).await.unwrap();
            assert!(is_blocked, "{path}, {name}");
        }
    }
}

#[tokio::test]
async fn a_name_closed_by_a_move_can_be_used_again_after_a_delete() {
    let setup = Setup::new().await;
    let pool = &setup.state.pool;
    settings::set(pool, settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES, "0")
        .await
        .unwrap();
    setup.add("a.mov").await;
    // The name can be used again only by the account it belongs to.
    setup.set_private(false).await;
    // A folder in place of the thumbnail, which no deletion removes.
    let thumbnail = sakka_media::variants::thumbnail_path("a.mov");
    let folder = setup.tmp.path().join("media").join(thumbnail);
    std::fs::create_dir_all(folder.join("inside")).unwrap();
    let body = serde_json::json!({"from": "a.mov", "to": "news/a.mov"});
    assert_eq!(setup.post("/admin/media/move", body).await, StatusCode::OK);

    let while_closed = b"\0\0\0\x14ftypqt  while closed";
    let (status, answer) = setup.upload(while_closed).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer[0]["name"], "a-2.mov");
    assert_ne!(setup.delete("a.mov").await, StatusCode::OK);

    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(setup.delete("a.mov").await, StatusCode::OK);
    let after = b"\0\0\0\x14ftypqt  after the delete";
    let (status, answer) = setup.upload(after).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer[0]["name"], "a-3.mov");
    let local = setup.state.backend("local").unwrap();
    assert_eq!(local.get("a-3.mov").await.unwrap(), after);
    assert_eq!(local.get("news/a.mov").await.unwrap(), BYTES);
    // Only a private file gets the old name.
    let private = media::MediaRow {
        uploaded_by: Some(setup.admin),
        is_private: true,
        ..base_row("a.mov")
    };
    let reserved = uploads::reserve(pool, &private, private.uploaded_by, true).await;
    let (claim, _) = reserved.unwrap().expect("the name is free");
    uploads::reject(claim, None, "a.mov").await.unwrap();
}
