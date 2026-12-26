//! A move on S3 copies the original first and deletes it last. A deletion that
//! fails blocks only the name of the file that stays behind.

use super::*;
use crate::api::rbac_http_test::{grant_space_role, post_request, seed_space};
use sakka_db::baitai_jobs::video_variant;
use sakka_db::media::uploads;
use sakka_db::test_support::baitai_jobs::finish_video;
use std::collections::BTreeSet;

#[derive(Default)]
struct Bucket {
    objects: BTreeSet<String>,
    /// The object whose deletion fails.
    stuck: Option<String>,
    /// The object whose write fails.
    unwritable: Option<String>,
    /// The object whose writing is not permitted.
    forbidden: Option<String>,
    /// The object whose reading fails.
    unreadable: Option<String>,
    /// The object whose reading is not permitted, whether it exists or not.
    denied: Option<String>,
}

async fn serve_bucket(listener: TcpListener, bucket: Arc<Mutex<Bucket>>) {
    loop {
        let (mut stream, _) = listener.accept().await.unwrap();
        let head = read_request(&mut stream).await;
        let mut words = head.split_whitespace();
        let method = words.next().unwrap();
        let path = words.next().unwrap().to_owned();
        let (status, body) = {
            let mut bucket = bucket.lock().unwrap();
            match method {
                "get" if bucket.unreadable.as_ref() == Some(&path) => (500, ""),
                "get" if bucket.denied.as_ref() == Some(&path) => (403, ""),
                "get" if bucket.objects.contains(&path) => (200, "a"),
                "get" => (404, ""),
                "put" if bucket.unwritable.as_ref() == Some(&path) => (500, ""),
                "put" if bucket.forbidden.as_ref() == Some(&path) => (403, ""),
                "put" if bucket.objects.insert(path.clone()) => (200, ""),
                "put" => (412, ""),
                "delete" if bucket.stuck.as_ref() == Some(&path) => (500, ""),
                "delete" => {
                    bucket.objects.remove(&path);
                    (204, "")
                }
                other => panic!("unexpected request: {other} {path}"),
            }
        };
        let length = body.len();
        let answer = format!(
            "HTTP/1.1 {status} Fixture\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
        );
        stream.write_all(answer.as_bytes()).await.unwrap();
    }
}

struct Moves {
    _project: tempfile::TempDir,
    state: Arc<AppState>,
    session: String,
    bucket: Arc<Mutex<Bucket>>,
    server: JoinHandle<()>,
}

impl Drop for Moves {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Moves {
    /// The video `from.mov` with a finished encode on S3, where deleting
    /// `stuck` fails, and the space `news`.
    async fn new(stuck: Option<&str>) -> Self {
        let (project, state, session, listener) = s3_fixture().await;
        let pool = &state.pool;
        let admin = sakka_db::users::find_by_username(pool, "storage-admin")
            .await
            .unwrap()
            .unwrap();
        seed_space(pool, project.path(), "news", "public").await;
        grant_space_role(pool, admin.id, "news", "author").await;
        let bucket = Arc::new(Mutex::new(Bucket {
            stuck: stuck.map(|name| format!("/fixture/{name}")),
            ..Bucket::default()
        }));
        let server = tokio::spawn(serve_bucket(listener, bucket.clone()));
        let moves = Self {
            _project: project,
            state,
            session,
            bucket,
            server,
        };
        moves.add("from.mov").await;
        moves
    }

    /// Store a video with a finished encode.
    async fn add(&self, name: &str) {
        let row = sakka_db::media::MediaRow {
            filename: name.into(),
            content_type: "video/quicktime".into(),
            size: 1,
            sha256: name.into(),
            uploaded_at: 1,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        };
        let pool = &self.state.pool;
        sakka_db::media::upsert(pool, &row).await.unwrap();
        finish_video(pool, name, "local").await.unwrap();
        let mut bucket = self.bucket.lock().unwrap();
        bucket.objects.insert(format!("/fixture/{name}"));
    }

    /// Move `from.mov` to `news/from.mov`, by itself or in a batch.
    fn request(&self, bulk: bool) -> Request<Body> {
        let (path, body) = if bulk {
            (
                "/admin/media/bulk-move",
                serde_json::json!({"filenames": ["from.mov"], "target_space": "news"}),
            )
        } else {
            (
                "/admin/media/move",
                serde_json::json!({"from": "from.mov", "to": "news/from.mov"}),
            )
        };
        post_request(path, Some(&self.session), body)
    }

    /// Move the file, with the session ended before the move is stored.
    async fn refused(&self, bulk: bool) -> StatusCode {
        let pause = if bulk {
            "media-bulk-move-metadata"
        } else {
            "media-move-metadata"
        };
        let (started, resume) =
            crate::api::auth::credential_race_tests::install(pause, "storage-admin");
        let app = crate::api::router(self.state.clone());
        let answer = tokio::spawn(app.oneshot(self.request(bulk)));
        tokio::time::timeout(HANG_LIMIT, started)
            .await
            .expect("the file is copied")
            .unwrap();
        assert_eq!(
            self.objects(),
            ["/fixture/from.mov", "/fixture/news/from.mov"]
        );
        let pool = &self.state.pool;
        let admin = sakka_db::users::find_by_username(pool, "storage-admin")
            .await
            .unwrap()
            .unwrap();
        sakka_db::users::update_password_by_id(pool, admin.id, "new-hash")
            .await
            .unwrap();
        resume.send(()).unwrap();
        answer.await.unwrap().unwrap().status()
    }

    /// Move every file from S3 to the storage of [`with_archive`].
    async fn archive(&self) -> (StatusCode, serde_json::Value) {
        let body = serde_json::json!({
            "source": "local", "destination": "archive", "delete_source": true,
        });
        let request = post_request("/admin/media/migrate", Some(&self.session), body);
        let app = crate::api::router(self.state.clone());
        let answer = app.oneshot(request).await.unwrap();
        let status = answer.status();
        let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    fn objects(&self) -> Vec<String> {
        let bucket = self.bucket.lock().unwrap();
        bucket.objects.iter().cloned().collect()
    }

    async fn is_blocked(&self, name: &str) -> bool {
        uploads::read_blocked(&self.state.pool, name).await.unwrap()
    }
}

/// [`Moves`] whose file can go to the other storage, `archive`, a folder.
async fn with_archive() -> Moves {
    let moves = Moves::new(None).await;
    record_checksum(&moves.state).await;
    moves
}

#[tokio::test]
async fn a_moved_file_leaves_nothing_under_its_old_name() {
    for bulk in [false, true] {
        let moves = Moves::new(None).await;
        let app = crate::api::router(moves.state.clone());
        let answer = app.oneshot(moves.request(bulk)).await.unwrap();
        assert_eq!(answer.status(), StatusCode::OK);
        assert_eq!(moves.objects(), ["/fixture/news/from.mov"]);
        assert!(!moves.is_blocked("from.mov").await);
        assert!(!moves.is_blocked("news/from.mov").await);
    }
}

#[tokio::test]
async fn an_original_that_cannot_be_deleted_blocks_only_the_old_name() {
    for bulk in [false, true] {
        let moves = Moves::new(Some("from.mov")).await;
        let app = crate::api::router(moves.state.clone());
        let answer = app.oneshot(moves.request(bulk)).await.unwrap();
        assert_eq!(answer.status(), StatusCode::OK);
        assert_eq!(
            moves.objects(),
            ["/fixture/from.mov", "/fixture/news/from.mov"]
        );
        assert!(is_stored(&moves.state, "news/from.mov").await);
        assert!(!is_stored(&moves.state, "from.mov").await);
        assert!(!moves.is_blocked("news/from.mov").await);
        assert!(moves.is_blocked("from.mov").await);
    }
}

#[tokio::test]
async fn a_refused_move_deletes_only_the_copy() {
    for bulk in [false, true] {
        for stuck in [None, Some("news/from.mov")] {
            let moves = Moves::new(stuck).await;
            let logs = crate::log_capture::LogCapture::start();
            assert_eq!(moves.refused(bulk).await, StatusCode::UNAUTHORIZED);
            let copy = "from=from.mov to=news/from.mov storage=local";
            assert_eq!(logs.text().contains(copy), stuck.is_some());
            let objects = moves.objects();
            assert!(objects.contains(&"/fixture/from.mov".to_owned()));
            assert_eq!(objects.len(), if stuck.is_some() { 2 } else { 1 });
            assert!(is_stored(&moves.state, "from.mov").await);
            assert!(!moves.is_blocked("from.mov").await);
            assert_eq!(moves.is_blocked("news/from.mov").await, stuck.is_some());
            let encode = video_variant(&moves.state.pool, "from.mov").await.unwrap();
            assert_eq!(encode, Some(true));
        }
    }
}

#[tokio::test]
async fn a_copy_that_fails_blocks_only_the_new_name() {
    for bulk in [false, true] {
        let moves = Moves::new(None).await;
        moves.bucket.lock().unwrap().unwritable = Some("/fixture/news/from.mov".into());
        let app = crate::api::router(moves.state.clone());
        let answer = app.oneshot(moves.request(bulk)).await.unwrap();
        assert_eq!(answer.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(moves.objects(), ["/fixture/from.mov"]);
        assert!(is_stored(&moves.state, "from.mov").await);
        assert!(!moves.is_blocked("from.mov").await);
        assert!(moves.is_blocked("news/from.mov").await);
        let encode = video_variant(&moves.state.pool, "from.mov").await.unwrap();
        assert_eq!(encode, Some(true));
    }
}

#[tokio::test]
async fn a_move_the_database_did_not_record_frees_the_original() {
    use sakka_db::test_support::{reject_commit, reject_write};
    for bulk in [false, true] {
        // Whether the database fails on the commit itself, which may have
        // been stored, or before it.
        for at_commit in [false, true] {
            let case = format!("bulk: {bulk}, at commit: {at_commit}");
            let moves = Moves::new(None).await;
            let pool = &moves.state.pool;
            if at_commit {
                reject_commit(pool, "audit_log").await;
            } else {
                reject_write(pool, "audit_log", "INSERT").await;
            }
            let app = crate::api::router(moves.state.clone());
            let answer = app.oneshot(moves.request(bulk)).await.unwrap();
            assert_eq!(answer.status(), StatusCode::INTERNAL_SERVER_ERROR, "{case}");
            assert_eq!(
                moves.objects(),
                ["/fixture/from.mov", "/fixture/news/from.mov"],
                "{case}"
            );
            assert!(is_stored(&moves.state, "from.mov").await, "{case}");
            assert_eq!(moves.is_blocked("from.mov").await, at_commit, "{case}");
            assert!(moves.is_blocked("news/from.mov").await, "{case}");
            if at_commit {
                continue;
            }
            let encode = video_variant(pool, "from.mov").await.unwrap();
            assert_eq!(encode, Some(true), "{case}");
            if bulk {
                let body = axum::body::to_bytes(answer.into_body(), usize::MAX)
                    .await
                    .unwrap();
                let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(body["moved"], serde_json::json!([]), "{body}");
                assert_eq!(body["failed"][0]["filename"], "from.mov", "{body}");
                assert!(body.get("db_sync_error").is_none(), "{body}");
            }
        }
    }
}

#[tokio::test]
async fn a_move_that_wrote_nothing_can_be_tried_again() {
    const NEW: &str = "/fixture/news/from.mov";
    for bulk in [false, true] {
        for taken in [false, true] {
            let case = format!("bulk: {bulk}, new name taken: {taken}");
            let moves = Moves::new(None).await;
            {
                let mut bucket = moves.bucket.lock().unwrap();
                if taken {
                    // A file the library does not know.
                    bucket.objects.insert(NEW.into());
                } else {
                    bucket.unreadable = Some("/fixture/from.mov".into());
                }
            }
            let before = moves.objects();
            for _ in 0..2 {
                let app = crate::api::router(moves.state.clone());
                let answer = app.oneshot(moves.request(bulk)).await.unwrap();
                assert_eq!(answer.status(), StatusCode::INTERNAL_SERVER_ERROR, "{case}");
                assert_eq!(moves.objects(), before, "{case}");
                for name in ["from.mov", "news/from.mov"] {
                    assert!(!moves.is_blocked(name).await, "{case}, {name}");
                }
                let encode = video_variant(&moves.state.pool, "from.mov").await.unwrap();
                assert_eq!(encode, Some(true), "{case}");
            }
            {
                let mut bucket = moves.bucket.lock().unwrap();
                bucket.objects.remove(NEW);
                bucket.unreadable = None;
            }
            let app = crate::api::router(moves.state.clone());
            let answer = app.oneshot(moves.request(bulk)).await.unwrap();
            assert_eq!(answer.status(), StatusCode::OK, "{case}");
            assert_eq!(moves.objects(), [NEW], "{case}");
        }
    }
}

#[tokio::test]
async fn a_move_refuses_a_name_the_storage_cannot_read_back() {
    let moves = Moves::new(None).await;
    for to in [
        "news/sub/from.mov",
        "news/.variants/from.mov",
        "news/.from.mov",
        ".from.mov",
        "/from.mov",
        "news\\from.mov",
    ] {
        let body = serde_json::json!({"from": "from.mov", "to": to});
        let request = post_request("/admin/media/move", Some(&moves.session), body);
        let app = crate::api::router(moves.state.clone());
        let answer = app.oneshot(request).await.unwrap();
        assert_eq!(answer.status(), StatusCode::BAD_REQUEST, "{to}");
        assert_eq!(moves.objects(), ["/fixture/from.mov"], "{to}");
        assert!(is_stored(&moves.state, "from.mov").await, "{to}");
        let encode = video_variant(&moves.state.pool, "from.mov").await.unwrap();
        assert_eq!(encode, Some(true), "{to}");
    }
}

#[tokio::test]
async fn a_batch_with_a_file_that_fails_moves_the_other_or_neither() {
    for database_fails in [false, true] {
        let moves = Moves::new(None).await;
        moves.add("second.mov").await;
        moves.bucket.lock().unwrap().unreadable = Some("/fixture/second.mov".into());
        let pool = &moves.state.pool;
        if database_fails {
            // The names of the failed file cannot be freed.
            let condition = "OLD.filename = 'second.mov'";
            sakka_db::test_support::reject_write_when(pool, "media_uploads", "DELETE", condition)
                .await;
        }
        let body = serde_json::json!({
            "filenames": ["from.mov", "second.mov"], "target_space": "news",
        });
        let request = post_request("/admin/media/bulk-move", Some(&moves.session), body);
        let app = crate::api::router(moves.state.clone());
        let answer = app.oneshot(request).await.unwrap();
        if database_fails {
            assert_eq!(answer.status(), StatusCode::INTERNAL_SERVER_ERROR);
            assert_eq!(
                moves.objects(),
                ["/fixture/from.mov", "/fixture/second.mov"]
            );
            assert!(is_stored(&moves.state, "from.mov").await);
            assert!(!moves.is_blocked("from.mov").await);
            assert!(!moves.is_blocked("news/from.mov").await);
            let encode = video_variant(pool, "from.mov").await.unwrap();
            assert_eq!(encode, Some(true));
            continue;
        }
        assert_eq!(answer.status(), StatusCode::OK);
        let body = axum::body::to_bytes(answer.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            body["moved"],
            serde_json::json!([{"from": "from.mov", "to": "news/from.mov"}])
        );
        assert_eq!(body["failed"].as_array().unwrap().len(), 1, "{body}");
        assert_eq!(body["failed"][0]["filename"], "second.mov", "{body}");
        assert_eq!(
            moves.objects(),
            ["/fixture/news/from.mov", "/fixture/second.mov"]
        );
        assert!(is_stored(&moves.state, "news/from.mov").await);
        assert!(is_stored(&moves.state, "second.mov").await);
        for name in ["from.mov", "news/from.mov", "second.mov", "news/second.mov"] {
            assert!(!moves.is_blocked(name).await, "{name}");
        }
        let encode = video_variant(pool, "second.mov").await.unwrap();
        assert_eq!(encode, Some(true));
    }
}

#[tokio::test]
async fn a_move_between_two_storages_with_one_bucket_keeps_the_files() {
    const FILE: &str = "/fixture/from.mov";
    const THUMBNAIL: &str = "/fixture/.variants/from.mov.thumb.jpg";
    let mut moves = Moves::new(None).await;
    let state = Arc::get_mut(&mut moves.state).expect("state not shared yet");
    let bucket = state.backend("local").unwrap().clone();
    state.media_backends.insert("archive".into(), bucket);
    record_checksum(&moves.state).await;
    moves
        .bucket
        .lock()
        .unwrap()
        .objects
        .insert(THUMBNAIL.into());
    for (source, destination) in [("local", "archive"), ("archive", "local")] {
        let body = serde_json::json!({
            "source": source, "destination": destination, "delete_source": true,
        });
        let request = post_request("/admin/media/migrate", Some(&moves.session), body);
        let app = crate::api::router(moves.state.clone());
        let answer = app.oneshot(request).await.unwrap();
        assert_eq!(answer.status(), StatusCode::OK);
        let body = axum::body::to_bytes(answer.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["migrated"], 1, "{body}");
        assert_eq!(
            body["failed"][0]["error"],
            format!(
                "The file was moved. The old copy was kept, because {destination} already had \
                 this file."
            ),
            "{body}"
        );
        assert_eq!(moves.objects(), [THUMBNAIL, FILE], "{body}");
        let row = sakka_db::media::find(&moves.state.pool, "from.mov")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.backend, destination);
        assert!(!moves.is_blocked("from.mov").await);
    }
}

#[tokio::test]
async fn a_version_that_cannot_be_read_keeps_the_source() {
    const FILE: &str = "/fixture/from.mov";
    const THUMBNAIL: &str = "/fixture/.variants/from.mov.thumb.jpg";
    let moves = with_archive().await;
    {
        let mut bucket = moves.bucket.lock().unwrap();
        bucket.objects.insert(THUMBNAIL.into());
        bucket.unreadable = Some(THUMBNAIL.into());
    }
    let archive = moves.state.backend("archive").unwrap();

    let (status, body) = moves.archive().await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(body["migrated"], 0, "{body}");
    assert_eq!(body["failed"][0]["filename"], "from.mov", "{body}");
    assert_eq!(moves.objects(), [THUMBNAIL, FILE]);
    assert!(archive.get("from.mov").await.is_err());
    assert!(!moves.is_blocked("from.mov").await);

    moves.bucket.lock().unwrap().unreadable = None;
    let (status, body) = moves.archive().await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["failed"], serde_json::json!([]), "{body}");
    assert!(moves.objects().is_empty());
    let thumbnail = THUMBNAIL.strip_prefix("/fixture/").unwrap();
    for name in ["from.mov", thumbnail] {
        assert_eq!(archive.get(name).await.unwrap(), b"a", "{name}");
    }
}

#[tokio::test]
async fn a_version_that_does_not_exist_is_left_out_of_a_storage_move() {
    let moves = with_archive().await;
    let (status, body) = moves.archive().await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["migrated"], 1, "{body}");
    assert_eq!(body["failed"], serde_json::json!([]), "{body}");
    assert!(moves.objects().is_empty());
}

/// Whether a later file named `from.mov` has to be private, because older
/// files of that name may remain.
async fn has_record(moves: &Moves) -> bool {
    let names = ["from.mov".to_owned()];
    let claim = uploads::acquire(&moves.state.pool, &names, None, true, false, false)
        .await
        .unwrap()
        .expect("the name is free");
    let retained = claim.retained();
    // No record of a storage move without errors is about the file itself.
    assert!(!claim.fully_retained());
    claim.finish_unchanged().await.unwrap();
    retained
}

#[tokio::test]
async fn a_storage_move_goes_on_without_a_version_answered_with_403_or_404() {
    for denied in [false, true] {
        let moves = with_archive().await;
        moves.bucket.lock().unwrap().denied =
            denied.then(|| "/fixture/.variants/from.mov.thumb.jpg".to_owned());
        let (status, body) = moves.archive().await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["migrated"], 1, "{body}");
        assert_eq!(body["failed"], serde_json::json!([]), "{body}");
        assert!(moves.objects().is_empty(), "denied: {denied}");
        let archive = moves.state.backend("archive").unwrap();
        assert_eq!(archive.get("from.mov").await.unwrap(), b"a");
        assert!(!moves.is_blocked("from.mov").await);
        assert_eq!(has_record(&moves).await, denied);
    }
}

#[tokio::test]
async fn a_version_that_may_not_be_read_stays_at_the_source() {
    const THUMBNAIL: &str = "/fixture/.variants/from.mov.thumb.jpg";
    let moves = with_archive().await;
    {
        let mut bucket = moves.bucket.lock().unwrap();
        bucket.objects.insert(THUMBNAIL.into());
        bucket.denied = Some(THUMBNAIL.into());
    }
    let (status, body) = moves.archive().await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["failed"], serde_json::json!([]), "{body}");
    assert_eq!(moves.objects(), [THUMBNAIL]);
    assert!(!moves.is_blocked("from.mov").await);
    assert!(has_record(&moves).await);
}

#[tokio::test]
async fn a_file_that_may_not_be_read_is_not_moved_to_another_storage() {
    let moves = with_archive().await;
    moves.bucket.lock().unwrap().denied = Some("/fixture/from.mov".into());
    let (status, body) = moves.archive().await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(body["failed"][0]["filename"], "from.mov", "{body}");
    assert_eq!(moves.objects(), ["/fixture/from.mov"]);
}

#[tokio::test]
async fn a_storage_move_names_the_http_status_s3_answered_with() {
    const FILE: &str = "/fixture/from.mov";
    let moves = with_archive().await;
    for (fault, sentence) in [
        ("unreadable", "The file could not be read."),
        ("denied", "The file could not be read."),
        ("forbidden", "The file could not be stored."),
    ] {
        let status = if fault == "unreadable" { 500 } else { 403 };
        let (source, destination) = if fault == "forbidden" {
            // The refusal of the round before would stop this move too.
            moves.bucket.lock().unwrap().denied = None;
            assert_eq!(moves.archive().await.1["migrated"], 1);
            ("archive", "local")
        } else {
            ("local", "archive")
        };
        {
            let mut bucket = moves.bucket.lock().unwrap();
            bucket.unreadable = (fault == "unreadable").then(|| FILE.into());
            bucket.denied = (fault == "denied").then(|| FILE.into());
            bucket.forbidden = (fault == "forbidden").then(|| FILE.into());
        }
        let body = serde_json::json!({
            "source": source, "destination": destination, "delete_source": true,
        });
        let request = post_request("/admin/media/migrate", Some(&moves.session), body);
        let app = crate::api::router(moves.state.clone());
        let answer = app.oneshot(request).await.unwrap();
        let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            body["failed"][0]["error"],
            format!("{sentence} The storage answered with HTTP {status}."),
            "{fault}: {body}"
        );
    }
}
