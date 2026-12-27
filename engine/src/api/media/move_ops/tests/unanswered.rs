//! A batch sends nothing more to a storage that did not answer a request.

use super::unchanged::{BYTES, Setup};
use axum::http::StatusCode;
use sakka_db::media::{self, uploads};
use sakka_media::{MediaBackend, MediaEntry, UploadNewError, local::LocalBackend};
use std::sync::{Arc, Mutex};

const NOT_TRIED: &str = "Not tried. The storage stopped answering.";
const STOPPED: &str = "The storage stopped answering.";

const NAMES: [&str; 3] = ["a.mov", "b.mov", "c.mov"];

/// A storage that copies on a rename, notes each request and cuts off `silent`.
pub(super) struct Silent {
    storage: LocalBackend,
    silent: String,
    /// Answer `silent` with an error at once instead of cutting it off.
    answers: bool,
    requests: Mutex<Vec<String>>,
}

impl Silent {
    async fn request(&self, method: &str, name: &str) -> anyhow::Result<()> {
        let request = format!("{method} {name}");
        let is_silent = request == self.silent;
        self.requests.lock().unwrap().push(request);
        if is_silent && self.answers {
            anyhow::bail!("503 Service Unavailable");
        }
        if is_silent {
            let never = std::future::pending::<()>();
            tokio::time::timeout(std::time::Duration::ZERO, never).await?;
        }
        Ok(())
    }

    fn asked_for(&self, name: &str) -> bool {
        let requests = self.requests.lock().unwrap();
        requests.iter().any(|request| request.contains(name))
    }

    fn deletions(&self) -> Vec<String> {
        let mut requests = self.requests.lock().unwrap().clone();
        requests.retain(|request| request.starts_with("delete"));
        requests
    }
}

#[async_trait::async_trait]
impl MediaBackend for Silent {
    async fn upload(&self, name: &str, data: &[u8], mime: &str) -> anyhow::Result<MediaEntry> {
        self.storage.upload(name, data, mime).await
    }
    async fn upload_new(
        &self,
        name: &str,
        data: &[u8],
        mime: &str,
    ) -> Result<MediaEntry, UploadNewError> {
        self.request("put", name)
            .await
            .map_err(UploadNewError::Unknown)?;
        self.storage.upload_new(name, data, mime).await
    }
    async fn get(&self, name: &str) -> anyhow::Result<Vec<u8>> {
        self.request("get", name).await?;
        self.storage.get(name).await
    }
    async fn delete(&self, name: &str) -> anyhow::Result<()> {
        self.request("delete", name).await?;
        self.storage.delete(name).await
    }
    async fn list(&self) -> anyhow::Result<Vec<MediaEntry>> {
        self.storage.list().await
    }
    async fn rename(&self, from: &str, to: &str) -> anyhow::Result<MediaEntry> {
        let data = self.get(from).await?;
        Ok(self.upload_new(to, &data, "video/quicktime").await?)
    }
    fn rename_copies(&self) -> bool {
        true
    }
}

/// A project with the videos of [`NAMES`] on `local`, where the storage
/// `storage` does not answer the request `silent`.
pub(super) async fn project(storage: &str, silent: &str) -> (Setup, Arc<Silent>) {
    project_where(storage, silent, false).await
}

/// [`project`], where the storage answers `silent` with an error if `answers`.
async fn project_where(storage: &str, silent: &str, answers: bool) -> (Setup, Arc<Silent>) {
    let mut setup = Setup::new().await;
    for name in NAMES {
        setup.add(name).await;
    }
    let folder = match storage {
        "local" => setup.tmp.path().to_owned(),
        other => setup.tmp.path().join(other),
    };
    let backend = Arc::new(Silent {
        storage: LocalBackend::new(&folder),
        silent: silent.to_owned(),
        answers,
        requests: Mutex::default(),
    });
    Arc::get_mut(&mut setup.state)
        .expect("state not shared yet")
        .media_backends
        .insert(storage.into(), backend.clone());
    (setup, backend)
}

/// Check that `answer` lists the second file and, as not tried, the third,
/// which the storage was never asked for and which can still be used.
async fn assert_stopped(setup: &Setup, storage: &Silent, answer: &serde_json::Value, step: &str) {
    let silent = &storage.silent;
    let failed = answer["failed"].as_array().unwrap();
    let names: Vec<_> = failed.iter().map(|file| &file["filename"]).collect();
    assert_eq!(names, ["b.mov", "c.mov"], "{silent}: {answer}");
    let error = failed[0]["error"].as_str().unwrap();
    assert!(error.starts_with(step), "{silent}: {answer}");
    assert_eq!(failed[1]["error"], NOT_TRIED, "{silent}: {answer}");
    assert_eq!(failed[1]["status"], failed[0]["status"], "{silent}");
    assert!(!storage.asked_for("c.mov"), "{silent}");
    let pool = &setup.state.pool;
    let row = media::find(pool, "c.mov").await.unwrap().unwrap();
    assert_eq!(row.backend, "local", "{silent}");
    assert!(!uploads::read_blocked(pool, "c.mov").await.unwrap());
}

#[tokio::test]
async fn a_storage_move_stops_at_the_first_request_without_an_answer() {
    let thumbnail = sakka_media::variants::thumbnail_path("b.mov");
    for (storage, silent, step) in [
        ("local", "get b.mov".to_owned(), STOPPED),
        ("other", "put b.mov".to_owned(), STOPPED),
        // The other storage has this file, and does not say whether it is the same.
        ("other", "get b.mov".to_owned(), STOPPED),
        ("local", format!("get {thumbnail}"), STOPPED),
        // The other storage has another thumbnail, and keeps the copy of the file.
        (
            "other",
            "delete b.mov".to_owned(),
            "The encoded versions could not be stored. The reason is in the server log.",
        ),
        (
            "local",
            "delete b.mov".to_owned(),
            "The file was moved. The old copy could not be deleted. \
             The storage stopped answering.",
        ),
    ] {
        let (setup, backend) = project(storage, &silent).await;
        let other = LocalBackend::new(&setup.tmp.path().join("other"));
        if (storage, silent.as_str()) == ("other", "get b.mov") {
            other
                .upload("b.mov", BYTES, "video/quicktime")
                .await
                .unwrap();
        }
        if (storage, silent.as_str()) == ("other", "delete b.mov") {
            let local = LocalBackend::new(setup.tmp.path());
            for (storage, picture) in [(&local, b"picture"), (&other, b"another")] {
                storage
                    .upload(&thumbnail, picture, "image/jpeg")
                    .await
                    .unwrap();
            }
        }
        let body = serde_json::json!({
            "source": "local", "destination": "other", "filenames": NAMES, "delete_source": true,
        });
        let answer = setup.migrate(body).await;
        assert_stopped(&setup, &backend, &answer, step).await;
        let row = media::find(&setup.state.pool, "a.mov").await.unwrap();
        assert_eq!(row.unwrap().backend, "other", "{silent}");
    }
}

#[tokio::test]
async fn a_storage_move_names_what_failed_when_the_storage_answers_with_an_error() {
    const ERROR: &str = "503 Service Unavailable";
    const IN_LOG: &str = "The reason is in the server log.";
    let thumbnail = sakka_media::variants::thumbnail_path("b.mov");
    for (storage, refused, sentence, failing) in [
        (
            "local",
            "get b.mov".to_owned(),
            "The file could not be read.",
            "local",
        ),
        (
            "other",
            "put b.mov".to_owned(),
            "The file could not be stored.",
            "other",
        ),
        (
            "local",
            format!("get {thumbnail}"),
            "The encoded versions could not be read.",
            "local",
        ),
        (
            "other",
            format!("put {thumbnail}"),
            "The encoded versions could not be stored.",
            "other",
        ),
        (
            "local",
            "delete b.mov".to_owned(),
            "The file was moved. The old copy could not be deleted.",
            "local",
        ),
    ] {
        let (setup, _backend) = project_where(storage, &refused, true).await;
        LocalBackend::new(setup.tmp.path())
            .upload(&thumbnail, b"picture", "image/jpeg")
            .await
            .unwrap();
        let logs = crate::log_capture::LogCapture::start();
        let body = serde_json::json!({
            "source": "local", "destination": "other", "filenames": NAMES, "delete_source": true,
        });
        let answer = setup.migrate(body).await;
        let failed = answer["failed"].as_array().unwrap();
        assert_eq!(failed.len(), 1, "{refused}: {answer}");
        assert_eq!(failed[0]["filename"], "b.mov", "{refused}");
        assert_eq!(
            failed[0]["error"],
            format!("{sentence} {IN_LOG}"),
            "{refused}"
        );
        let logs = logs.text();
        let line = logs
            .lines()
            .find(|line| line.contains("filename=b.mov") && line.contains(ERROR))
            .unwrap_or_else(|| panic!("{refused}: {logs}"));
        let backend = format!("backend={failing}");
        assert!(line.contains(&backend), "{refused}: {line}");
    }
}

#[tokio::test]
async fn a_move_of_many_files_stops_at_the_first_request_without_an_answer() {
    for silent in ["get b.mov", "put news/b.mov"] {
        let (setup, backend) = project("local", silent).await;
        let body = serde_json::json!({"filenames": NAMES, "target_space": "news"});
        let (status, answer) = setup.answer("/admin/media/bulk-move", body).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert_stopped(&setup, &backend, &answer, "").await;
        let moved = serde_json::json!([{"from": "a.mov", "to": "news/a.mov"}]);
        assert_eq!(answer["moved"], moved, "{silent}");
    }
}

#[tokio::test]
async fn a_deletion_of_many_files_stops_at_the_first_request_without_an_answer() {
    let thumbnail = sakka_media::variants::thumbnail_path("b.mov");
    for (silent, step) in [
        ("delete b.mov".to_owned(), ""),
        (format!("delete {thumbnail}"), "variant cleanup failed: "),
    ] {
        let (setup, backend) = project("local", &silent).await;
        let body = serde_json::json!({"filenames": NAMES});
        let (_, answer) = setup.answer("/admin/media/bulk-delete", body).await;
        assert_stopped(&setup, &backend, &answer, step).await;
        assert_eq!(answer["deleted"], serde_json::json!(["a.mov"]), "{silent}");
    }
}

#[tokio::test]
async fn old_names_stay_blocked_once_the_storage_does_not_answer() {
    let (setup, backend) = project("local", "delete a.mov").await;
    let body = serde_json::json!({"filenames": NAMES, "target_space": "news"});
    let (_, answer) = setup.answer("/admin/media/bulk-move", body).await;
    assert_eq!(answer["moved"].as_array().unwrap().len(), 3, "{answer}");
    assert_eq!(backend.deletions(), ["delete a.mov"]);
    let pool = &setup.state.pool;
    for name in NAMES {
        assert!(uploads::read_blocked(pool, name).await.unwrap(), "{name}");
        let new_name = format!("news/{name}");
        assert!(!uploads::read_blocked(pool, &new_name).await.unwrap());
    }
}

/// [`project`] with the first and the third file on `other`, which does not
/// answer the request `silent`, and the second on `local`, which answers.
async fn two_storages(silent: &str) -> (Setup, Arc<Silent>) {
    let (setup, other) = project("other", silent).await;
    for name in ["a.mov", "c.mov"] {
        other.upload(name, BYTES, "video/quicktime").await.unwrap();
        sqlx::query("UPDATE media SET backend = 'other' WHERE filename = $1")
            .bind(name)
            .execute(&setup.state.pool)
            .await
            .unwrap();
    }
    (setup, other)
}

#[tokio::test]
async fn files_on_another_storage_are_still_moved_and_deleted() {
    for (silent, path, changed) in [
        (
            "get a.mov",
            "/admin/media/bulk-move",
            serde_json::json!({"moved": [{"from": "b.mov", "to": "news/b.mov"}]}),
        ),
        (
            "delete a.mov",
            "/admin/media/bulk-delete",
            serde_json::json!({"deleted": ["b.mov"]}),
        ),
    ] {
        let (setup, other) = two_storages(silent).await;
        let body = serde_json::json!({"filenames": NAMES, "target_space": "news"});
        let (status, answer) = setup.answer(path, body).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        for (list, files) in changed.as_object().unwrap() {
            assert_eq!(&answer[list], files, "{answer}");
        }
        let failed = answer["failed"].as_array().unwrap();
        let names: Vec<_> = failed.iter().map(|file| &file["filename"]).collect();
        assert_eq!(names, ["a.mov", "c.mov"], "{answer}");
        assert_ne!(failed[0]["error"], NOT_TRIED, "{answer}");
        assert_eq!(failed[1]["error"], NOT_TRIED, "{answer}");
        assert!(!other.asked_for("c.mov"), "{silent}");
        let pool = &setup.state.pool;
        assert!(!uploads::read_blocked(pool, "c.mov").await.unwrap());
        assert!(media::find(pool, "b.mov").await.unwrap().is_none());
    }
}

#[tokio::test]
async fn old_names_on_another_storage_are_still_cleaned_up() {
    let (setup, other) = two_storages("delete a.mov").await;
    let local = setup.state.backend("local").unwrap();
    let thumbnail = sakka_media::variants::thumbnail_path("b.mov");
    local
        .upload(&thumbnail, b"picture", "image/jpeg")
        .await
        .unwrap();
    let body = serde_json::json!({"filenames": NAMES, "target_space": "news"});
    let (_, answer) = setup.answer("/admin/media/bulk-move", body).await;
    assert_eq!(answer["moved"].as_array().unwrap().len(), 3, "{answer}");
    assert_eq!(other.deletions(), ["delete a.mov"]);
    assert!(local.get(&thumbnail).await.is_err());
    let pool = &setup.state.pool;
    for (name, blocked) in [("a.mov", true), ("b.mov", false), ("c.mov", true)] {
        let is_blocked = uploads::read_blocked(pool, name).await.unwrap();
        assert_eq!(is_blocked, blocked, "{name}");
    }
}

#[tokio::test]
async fn a_refused_move_asks_a_storage_without_an_answer_only_once() {
    let (setup, backend) = project("local", "delete news/a.mov").await;
    let logs = crate::log_capture::LogCapture::start();
    let body = serde_json::json!({"filenames": NAMES, "target_space": "news"});
    let status = setup
        .post_revoked_at("media-bulk-move-metadata", "/admin/media/bulk-move", body)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(backend.deletions(), ["delete news/a.mov"]);
    let pool = &setup.state.pool;
    for name in NAMES {
        let row = media::find(pool, name).await.unwrap();
        assert!(row.is_some(), "{name}");
        assert!(!uploads::read_blocked(pool, name).await.unwrap(), "{name}");
        let encode = sakka_db::baitai_jobs::video_variant(pool, name)
            .await
            .unwrap();
        assert_eq!(encode, Some(true), "{name}");
        // The copy is still there.
        let copy = format!("news/{name}");
        assert!(uploads::read_blocked(pool, &copy).await.unwrap(), "{copy}");
        let line = format!("from={name} to={copy} storage=local");
        assert!(logs.text().contains(&line), "{line}");
    }
}
