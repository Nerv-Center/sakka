//! Interrupted physical actions, undo checkpoints, and garbage cleanup.

use super::*;

fn fixture() -> (tempfile::TempDir, String, Journal) {
    let tmp = tempfile::tempdir().unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let journal = Journal::create(tmp.path(), &id).unwrap();
    (tmp, id, journal)
}

#[test]
fn move_intent_before_application_undoes_as_a_noop() {
    let (tmp, id, mut journal) = fixture();
    let source = tmp.path().join("before.typ");
    fs::write(&source, b"original").unwrap();
    journal
        .record(Record::Action {
            action: Action::Move {
                from: "before.typ".into(),
                to: "after.typ".into(),
                before: state(&source).unwrap().unwrap(),
            },
        })
        .unwrap();
    drop(journal);
    Journal::open(tmp.path(), &id)
        .unwrap()
        .resolve(Outcome::Aborted)
        .unwrap();
    assert_eq!(fs::read(source).unwrap(), b"original");
    assert!(!tmp.path().join("after.typ").exists());
}

#[test]
fn interrupted_tree_install_between_renames_restores_original() {
    let (tmp, id, mut journal) = fixture();
    fs::create_dir(tmp.path().join("theme")).unwrap();
    fs::write(tmp.path().join("theme/old.typ"), b"old").unwrap();
    let stage = journal.stage_directory().unwrap();
    fs::write(stage.join("new.typ"), b"new").unwrap();
    journal
        .install_tree(Path::new("theme"), &stage, true)
        .unwrap();
    // Recreate the state after the old tree was backed up but before the
    // staged tree was installed. The second rename did not run.
    let Action::Replace { staged, .. } = journal.manifest.actions.last().unwrap() else {
        panic!("missing replacement")
    };
    fs::rename(tmp.path().join("theme"), journal.directory.join(staged)).unwrap();
    drop(journal);
    Journal::open(tmp.path(), &id)
        .unwrap()
        .resolve(Outcome::Aborted)
        .unwrap();
    assert_eq!(fs::read(tmp.path().join("theme/old.typ")).unwrap(), b"old");
    assert!(!tmp.path().join("theme/new.typ").exists());
}

#[test]
fn interrupted_file_install_between_renames_restores_original() {
    let (tmp, id, mut journal) = fixture();
    fs::write(tmp.path().join("source.typ"), b"before").unwrap();
    journal.write(Path::new("source.typ"), b"after").unwrap();
    let Action::Replace { staged, .. } = journal.manifest.actions.last().unwrap() else {
        panic!("missing replacement")
    };
    fs::rename(
        tmp.path().join("source.typ"),
        journal.directory.join(staged),
    )
    .unwrap();
    drop(journal);
    Journal::open(tmp.path(), &id)
        .unwrap()
        .resolve(Outcome::Aborted)
        .unwrap();
    assert_eq!(fs::read(tmp.path().join("source.typ")).unwrap(), b"before");
}

#[test]
fn interrupted_undo_before_progress_record_is_idempotent() {
    let (tmp, id, mut journal) = fixture();
    fs::write(tmp.path().join("before.typ"), b"original").unwrap();
    journal
        .move_path(Path::new("before.typ"), Path::new("after.typ"))
        .unwrap();
    journal
        .record(Record::Resolution {
            outcome: Resolution::Aborted,
        })
        .unwrap();
    journal
        .manifest
        .actions
        .last()
        .unwrap()
        .undo(&journal.project, &journal.directory)
        .unwrap();
    drop(journal);
    Journal::open(tmp.path(), &id)
        .unwrap()
        .resolve(Outcome::Aborted)
        .unwrap();
    assert_eq!(
        fs::read(tmp.path().join("before.typ")).unwrap(),
        b"original"
    );
}

fn deletion_ready_for_cleanup() -> (tempfile::TempDir, String, Journal, PathBuf) {
    let (tmp, id, mut journal) = fixture();
    fs::create_dir(tmp.path().join("theme")).unwrap();
    fs::write(tmp.path().join("theme/a.typ"), b"a").unwrap();
    fs::write(tmp.path().join("theme/b.typ"), b"b").unwrap();
    journal.remove(Path::new("theme")).unwrap();
    journal
        .record(Record::Resolution {
            outcome: Resolution::Committed,
        })
        .unwrap();
    journal.verify_committed().unwrap();
    journal.prepare_cleanup().unwrap();
    let backup = journal.directory.join(&journal.manifest.artifacts[0]);
    (tmp, id, journal, backup)
}

#[test]
fn interrupted_tree_cleanup_resumes_without_requiring_deleted_bytes() {
    let (tmp, id, journal, backup) = deletion_ready_for_cleanup();
    fs::remove_file(backup.join("a.typ")).unwrap();
    drop(journal);
    Journal::open(tmp.path(), &id)
        .unwrap()
        .resolve(Outcome::Committed)
        .unwrap();
    assert!(!tmp.path().join("theme").exists());
    assert!(pending(tmp.path()).unwrap().is_empty());
}

#[test]
fn interrupted_cleanup_preserves_an_unexpected_changed_file() {
    let (tmp, id, journal, backup) = deletion_ready_for_cleanup();
    fs::remove_file(backup.join("a.typ")).unwrap();
    fs::write(backup.join("b.typ"), b"manual edit").unwrap();
    drop(journal);
    assert!(
        Journal::open(tmp.path(), &id)
            .unwrap()
            .resolve(Outcome::Committed)
            .is_err()
    );
    assert_eq!(fs::read(backup.join("b.typ")).unwrap(), b"manual edit");
}

#[cfg(windows)]
#[test]
fn abort_preserves_a_new_directory_with_a_manual_stream() {
    let (tmp, id, mut journal) = fixture();
    journal.mkdir(Path::new("new-category")).unwrap();
    let directory = tmp.path().join("new-category");
    let mut stream = directory.as_os_str().to_owned();
    stream.push(":evidence");
    let stream = PathBuf::from(stream);
    fs::write(&stream, b"manual directory evidence").unwrap();
    drop(journal);
    assert!(
        Journal::open(tmp.path(), &id)
            .unwrap()
            .resolve(Outcome::Aborted)
            .is_err()
    );
    assert_eq!(fs::read(stream).unwrap(), b"manual directory evidence");
}

#[cfg(unix)]
#[test]
fn abort_preserves_a_new_directory_with_manual_permissions() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let (tmp, id, mut journal) = fixture();
    journal.mkdir(Path::new("new-category")).unwrap();
    let directory = tmp.path().join("new-category");
    let mode = fs::metadata(&directory).unwrap().mode() ^ 0o020;
    fs::set_permissions(&directory, fs::Permissions::from_mode(mode)).unwrap();
    drop(journal);
    assert!(
        Journal::open(tmp.path(), &id)
            .unwrap()
            .resolve(Outcome::Aborted)
            .is_err()
    );
    assert_eq!(fs::metadata(directory).unwrap().mode(), mode);
}

#[cfg(windows)]
#[test]
fn interrupted_cleanup_preserves_a_new_directory_stream() {
    let (tmp, id, journal, backup) = deletion_ready_for_cleanup();
    fs::remove_file(backup.join("a.typ")).unwrap();
    fs::remove_file(backup.join("b.typ")).unwrap();
    let mut stream = backup.as_os_str().to_owned();
    stream.push(":evidence");
    let stream = PathBuf::from(stream);
    fs::write(&stream, b"unique manual stream").unwrap();
    drop(journal);
    assert!(
        Journal::open(tmp.path(), &id)
            .unwrap()
            .resolve(Outcome::Committed)
            .is_err()
    );
    assert_eq!(fs::read(stream).unwrap(), b"unique manual stream");
}

#[test]
fn complete_malformed_record_is_retained_and_refused() {
    let (tmp, id, journal) = fixture();
    fs::OpenOptions::new()
        .append(true)
        .open(journal.manifest_path())
        .unwrap()
        .write_all(b"{\"record\":\"artifact\",\"name\":\"../escape\"}\n")
        .unwrap();
    drop(journal);
    assert!(Journal::open(tmp.path(), &id).is_err());
    assert_eq!(pending(tmp.path()).unwrap(), vec![id]);
}

#[test]
fn unknown_file_in_garbage_is_preserved() {
    let (tmp, id, journal, backup) = deletion_ready_for_cleanup();
    fs::write(backup.join("unexpected.typ"), b"unique manual fixture").unwrap();
    drop(journal);
    assert!(
        Journal::open(tmp.path(), &id)
            .unwrap()
            .resolve(Outcome::Committed)
            .is_err()
    );
    assert_eq!(
        fs::read(backup.join("unexpected.typ")).unwrap(),
        b"unique manual fixture"
    );
    assert_eq!(fs::read(backup.join("a.typ")).unwrap(), b"a");
}

#[test]
fn interrupted_final_metadata_cleanup_recovers_an_empty_remnant() {
    let (tmp, id, journal, backup) = deletion_ready_for_cleanup();
    assert!(backup.starts_with(tmp.path().canonicalize().unwrap()));
    fs::remove_file(backup.join("a.typ")).unwrap();
    fs::remove_file(backup.join("b.typ")).unwrap();
    fs::remove_dir(backup).unwrap();
    fs::remove_file(journal.manifest_path()).unwrap();
    drop(journal);
    Journal::open(tmp.path(), &id)
        .unwrap()
        .resolve(Outcome::Committed)
        .unwrap();
    assert!(pending(tmp.path()).unwrap().is_empty());
}

#[test]
fn failed_preparation_without_an_action_is_discarded_safely() {
    let (tmp, id, mut journal) = fixture();
    let artifact = journal.reserve().unwrap();
    fs::write(journal.directory.join(artifact), b"partial staging bytes").unwrap();
    drop(journal);
    Journal::open(tmp.path(), &id)
        .unwrap()
        .resolve(Outcome::Aborted)
        .unwrap();
    assert!(pending(tmp.path()).unwrap().is_empty());
}

#[test]
fn corrupted_cleanup_metadata_does_not_authorize_deletion() {
    let (tmp, id, journal, backup) = deletion_ready_for_cleanup();
    fs::write(journal.directory.join(cleanup::NAME), b"tampered").unwrap();
    drop(journal);
    assert!(
        Journal::open(tmp.path(), &id)
            .unwrap()
            .resolve(Outcome::Committed)
            .is_err()
    );
    assert_eq!(fs::read(backup.join("a.typ")).unwrap(), b"a");
    assert_eq!(fs::read(backup.join("b.typ")).unwrap(), b"b");
}

#[test]
fn oversized_manifest_is_refused_before_parsing() {
    let (tmp, id, journal) = fixture();
    OpenOptions::new()
        .write(true)
        .open(journal.manifest_path())
        .unwrap()
        .set_len(4 * 1024 * 1024 + 1)
        .unwrap();
    drop(journal);
    assert!(Journal::open(tmp.path(), &id).is_err());
    assert_eq!(pending(tmp.path()).unwrap(), vec![id]);
}
