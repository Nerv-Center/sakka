//! What a move to another storage lists for a file it did not take, or whose
//! old copy it kept. No reason shows a path or a raw error; the log does.

use super::unanswered::project;
use super::unchanged::Setup;
use anyhow::Context;
use sakka_db::media;
use sakka_db::test_support::{reject_commit, reject_write};
use sakka_media::{MediaBackend, MediaEntry, UploadNewError, local::LocalBackend};
use std::sync::Arc;

/// Move `name` and return its reason and what was logged.
async fn reason(setup: &Setup, source: &str, destination: &str, name: &str) -> (String, String) {
    let logs = crate::log_capture::LogCapture::start();
    let body = serde_json::json!({
        "source": source, "destination": destination, "filenames": [name], "delete_source": true,
    });
    let moved = setup.answer("/admin/media/migrate", body);
    let moved = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, moved).await;
    let (_, answer) = moved.expect("the move must end");
    let error = answer["failed"][0]["error"].as_str();
    let error = error.unwrap_or_else(|| panic!("{answer}")).to_owned();
    (error, logs.text())
}

/// Check that one logged line about `name` holds every one of `parts`.
fn assert_logged(logs: &str, name: &str, parts: &[&str]) {
    let name = format!("filename={name}");
    let found = logs
        .lines()
        .any(|line| line.contains(&name) && parts.iter().all(|part| line.contains(part)));
    assert!(found, "{parts:?}: {logs}");
}

/// A local storage whose files cannot be read, by no account. A file's mode
/// does not stop the superuser, so the read itself is made to fail, with the
/// error a local storage gives.
struct Unreadable(LocalBackend);

#[async_trait::async_trait]
impl MediaBackend for Unreadable {
    async fn get(&self, name: &str) -> anyhow::Result<Vec<u8>> {
        let path = self.0.local_directory().unwrap().join(name);
        Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
            .with_context(|| format!("Failed to read {}", path.display()))
    }
    async fn upload(&self, name: &str, data: &[u8], mime: &str) -> anyhow::Result<MediaEntry> {
        self.0.upload(name, data, mime).await
    }
    async fn upload_new(
        &self,
        name: &str,
        data: &[u8],
        mime: &str,
    ) -> Result<MediaEntry, UploadNewError> {
        self.0.upload_new(name, data, mime).await
    }
    async fn delete(&self, name: &str) -> anyhow::Result<()> {
        self.0.delete(name).await
    }
    async fn list(&self) -> anyhow::Result<Vec<MediaEntry>> {
        self.0.list().await
    }
    async fn rename(&self, from: &str, to: &str) -> anyhow::Result<MediaEntry> {
        self.0.rename(from, to).await
    }
}

#[tokio::test]
async fn a_local_file_that_cannot_be_read_is_named_only_in_the_log() {
    let mut setup = Setup::new().await;
    setup.add("a.mov").await;
    let local = setup.state.backend("local").unwrap();
    let folder = local.local_directory().unwrap().to_owned();
    let path = folder.join("a.mov");
    let project = folder.parent().unwrap().to_owned();
    Arc::get_mut(&mut setup.state)
        .expect("state not shared yet")
        .media_backends
        .insert(
            "local".into(),
            Arc::new(Unreadable(LocalBackend::new(&project))),
        );
    let (error, logs) = reason(&setup, "local", "other", "a.mov").await;
    assert_eq!(error, "Access to the file was denied on this server.");
    let shown = path.display().to_string();
    assert_logged(&logs, "a.mov", &["backend=local", &shown]);
}

#[tokio::test]
async fn a_changed_file_is_said_to_have_changed_and_both_checksums_are_logged() {
    let setup = Setup::new().await;
    setup.add("a.mov").await;
    let recorded = "0".repeat(64);
    sqlx::query("UPDATE media SET sha256 = $1")
        .bind(&recorded)
        .execute(&setup.state.pool)
        .await
        .unwrap();
    let (error, logs) = reason(&setup, "local", "other", "a.mov").await;
    assert_eq!(error, "The file has changed since it was uploaded.");
    let row = media::find(&setup.state.pool, "a.mov")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.backend, "local");
    let read = {
        use sha2::{Digest, Sha256};
        Sha256::digest(super::unchanged::BYTES)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    assert_logged(&logs, "a.mov", &["backend=local", &recorded, &read]);
}

#[tokio::test]
async fn a_name_a_local_storage_cannot_hold_is_refused_in_plain_words() {
    let (setup, _other) = project("other", "").await;
    let pool = &setup.state.pool;
    let row = media::find(pool, "a.mov").await.unwrap().unwrap();
    let row = media::MediaRow {
        filename: "a:b.mov".into(),
        backend: "other".into(),
        ..row
    };
    media::upsert(pool, &row).await.unwrap();
    let (error, logs) = reason(&setup, "other", "local", "a:b.mov").await;
    assert_eq!(error, "This file name cannot be used on a local storage.");
    assert_logged(
        &logs,
        "a:b.mov",
        &["backend=local", "invalid local media filename"],
    );
}

#[tokio::test]
async fn an_old_copy_kept_for_a_version_names_the_version() {
    let setup = Setup::new().await;
    setup.add("a.mov").await;
    let thumbnail = sakka_media::variants::thumbnail_path("a.mov");
    let other = LocalBackend::new(&setup.tmp.path().join("other"));
    for storage in [setup.state.backend("local").unwrap().as_ref(), &other as _] {
        storage
            .upload(&thumbnail, b"picture", "image/jpeg")
            .await
            .unwrap();
    }
    let (error, _logs) = reason(&setup, "local", "other", "a.mov").await;
    assert_eq!(
        error,
        "The file was moved. The old copy was kept, because other already had one of its \
         encoded versions."
    );
}

#[tokio::test]
async fn a_database_that_fails_is_named_only_in_the_log() {
    for (commit, sentence, logged) in [
        (
            false,
            "The database could not be changed. The reason is in the server log.",
            "injected write failure",
        ),
        (
            true,
            "The database did not confirm the move. The reason is in the server log.",
            "constraint",
        ),
    ] {
        let setup = Setup::new().await;
        setup.add("a.mov").await;
        let pool = &setup.state.pool;
        if commit {
            reject_commit(pool, "audit_log").await;
        } else {
            reject_write(pool, "media", "INSERT").await;
        }
        let (error, logs) = reason(&setup, "local", "other", "a.mov").await;
        assert_eq!(error, sentence);
        assert_logged(&logs, "a.mov", &[logged]);
    }
}

const TAKEN: &str = "A file with this name already exists in that storage.";

/// Move `a.mov`, which has a thumbnail, to a storage that holds another file
/// at `taken`.
async fn moved_onto(taken: &str) -> (String, String) {
    let thumbnail = sakka_media::variants::thumbnail_path("a.mov");
    let setup = Setup::new().await;
    setup.add("a.mov").await;
    let local = setup.state.backend("local").unwrap();
    local
        .upload(&thumbnail, b"picture", "image/jpeg")
        .await
        .unwrap();
    let other = LocalBackend::new(&setup.tmp.path().join("other"));
    other.upload(taken, b"another", "image/jpeg").await.unwrap();
    reason(&setup, "local", "other", "a.mov").await
}

#[tokio::test]
async fn a_name_taken_in_the_destination_is_said_to_be_taken() {
    let (error, _logs) = moved_onto("a.mov").await;
    assert_eq!(error, TAKEN);
}

#[tokio::test]
async fn a_version_name_taken_in_the_destination_is_not_called_the_file_name() {
    let thumbnail = sakka_media::variants::thumbnail_path("a.mov");
    let (error, logs) = moved_onto(&thumbnail).await;
    assert_eq!(
        error,
        "The encoded versions could not be stored. The reason is in the server log."
    );
    assert_logged(&logs, "a.mov", &["backend=other", &thumbnail]);
}

#[tokio::test]
async fn a_file_that_is_gone_from_this_server_is_said_to_be_missing() {
    let setup = Setup::new().await;
    setup.add("a.mov").await;
    std::fs::remove_file(setup.tmp.path().join("media").join("a.mov")).unwrap();
    let (error, logs) = reason(&setup, "local", "other", "a.mov").await;
    assert_eq!(error, "The file is missing on this server.");
    assert_logged(&logs, "a.mov", &["backend=local", "File not found"]);
}

/// A storage that refuses every new file with the error it was given.
struct Refuses(LocalBackend, fn() -> anyhow::Error);

#[async_trait::async_trait]
impl MediaBackend for Refuses {
    async fn get(&self, name: &str) -> anyhow::Result<Vec<u8>> {
        self.0.get(name).await
    }
    async fn upload(&self, name: &str, data: &[u8], mime: &str) -> anyhow::Result<MediaEntry> {
        self.0.upload(name, data, mime).await
    }
    async fn upload_new(
        &self,
        _name: &str,
        _data: &[u8],
        _mime: &str,
    ) -> Result<MediaEntry, UploadNewError> {
        Err(UploadNewError::Unknown((self.1)()))
    }
    async fn delete(&self, name: &str) -> anyhow::Result<()> {
        self.0.delete(name).await
    }
    async fn list(&self) -> anyhow::Result<Vec<MediaEntry>> {
        self.0.list().await
    }
    async fn rename(&self, from: &str, to: &str) -> anyhow::Result<MediaEntry> {
        self.0.rename(from, to).await
    }
}

/// A move of one file into a storage that refuses it with `error`.
async fn refused_by_the_destination(error: fn() -> anyhow::Error) -> (String, String) {
    let mut setup = Setup::new().await;
    setup.add("a.mov").await;
    let other = Refuses(LocalBackend::new(&setup.tmp.path().join("other")), error);
    Arc::get_mut(&mut setup.state)
        .expect("state not shared yet")
        .media_backends
        .insert("other".into(), Arc::new(other));
    reason(&setup, "local", "other", "a.mov").await
}

#[tokio::test]
async fn a_disk_that_fills_during_the_write_is_said_to_be_full() {
    let full = || std::io::Error::from(std::io::ErrorKind::StorageFull).into();
    let (error, _logs) = refused_by_the_destination(full).await;
    assert_eq!(error, "The server's disk does not have enough free space.");
}

#[tokio::test]
async fn a_write_that_fails_is_logged_with_its_cause() {
    let reset = || anyhow::anyhow!("connection reset by peer").context("Failed to upload a.mov");
    let (error, logs) = refused_by_the_destination(reset).await;
    assert_eq!(
        error,
        "The file could not be stored. The reason is in the server log."
    );
    assert_logged(
        &logs,
        "a.mov",
        &[
            "backend=other",
            "Failed to upload a.mov",
            "connection reset by peer",
        ],
    );
}

#[tokio::test]
async fn a_file_in_use_by_another_operation_is_said_to_be_in_use() {
    let setup = Setup::new().await;
    setup.add("a.mov").await;
    let names = ["a.mov".to_owned()];
    let pool = &setup.state.pool;
    let held = sakka_db::media::uploads::acquire(pool, &names, None, true, false, false)
        .await
        .unwrap()
        .expect("the name is free");
    let (error, logs) = reason(&setup, "local", "other", "a.mov").await;
    assert_eq!(
        error,
        "This file is being used by another operation. Try again in a moment."
    );
    assert_logged(&logs, "a.mov", &["active operation or another owner"]);
    held.finish_unchanged().await.unwrap();
}

#[tokio::test]
async fn a_name_an_earlier_move_left_unresolved_is_not_called_busy() {
    let setup = Setup::new().await;
    setup.add("a.mov").await;
    let names = ["a.mov".to_owned()];
    let pool = &setup.state.pool;
    let held = sakka_db::media::uploads::acquire(pool, &names, None, true, false, false)
        .await
        .unwrap()
        .expect("the name is free");
    held.uncertain().await.unwrap();
    let (error, logs) = reason(&setup, "local", "other", "a.mov").await;
    assert_eq!(
        error,
        "The file could not be moved. The reason is in the server log."
    );
    assert_logged(
        &logs,
        "a.mov",
        &["an earlier move of this name is unresolved"],
    );
}

#[tokio::test]
async fn a_destination_that_cannot_be_written_is_not_called_the_source() {
    let denied = || std::io::Error::from(std::io::ErrorKind::PermissionDenied).into();
    let (error, logs) = refused_by_the_destination(denied).await;
    assert_eq!(
        error,
        "The file could not be stored. The reason is in the server log."
    );
    assert_logged(&logs, "a.mov", &["backend=other", "permission denied"]);
}

/// A local storage whose folder cannot be resolved.
struct NoFolder(LocalBackend);

#[async_trait::async_trait]
impl MediaBackend for NoFolder {
    fn local_directory(&self) -> Option<&std::path::Path> {
        Some(std::path::Path::new("\0"))
    }
    async fn get(&self, name: &str) -> anyhow::Result<Vec<u8>> {
        self.0.get(name).await
    }
    async fn upload(&self, name: &str, data: &[u8], mime: &str) -> anyhow::Result<MediaEntry> {
        self.0.upload(name, data, mime).await
    }
    async fn upload_new(
        &self,
        name: &str,
        data: &[u8],
        mime: &str,
    ) -> Result<MediaEntry, UploadNewError> {
        self.0.upload_new(name, data, mime).await
    }
    async fn delete(&self, name: &str) -> anyhow::Result<()> {
        self.0.delete(name).await
    }
    async fn list(&self) -> anyhow::Result<Vec<MediaEntry>> {
        self.0.list().await
    }
    async fn rename(&self, from: &str, to: &str) -> anyhow::Result<MediaEntry> {
        self.0.rename(from, to).await
    }
}

#[tokio::test]
async fn a_source_folder_that_cannot_be_read_is_not_called_a_bad_name() {
    let mut setup = Setup::new().await;
    setup.add("a.mov").await;
    let local = NoFolder(LocalBackend::new(setup.tmp.path()));
    Arc::get_mut(&mut setup.state)
        .expect("state not shared yet")
        .media_backends
        .insert("local".into(), Arc::new(local));
    let (error, logs) = reason(&setup, "local", "other", "a.mov").await;
    assert_eq!(
        error,
        "The file could not be stored. The reason is in the server log."
    );
    assert_logged(
        &logs,
        "a.mov",
        &["could not be checked", "cannot resolve media root"],
    );
}
