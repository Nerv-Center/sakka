//! Filesystem recovery uses real files and preserves unexpected user changes.

use super::journal::{Journal, pending};
#[cfg(unix)]
use super::{move_metadata_bound, remove_metadata_bound};
use sakka_db::filesystem_mutations::Outcome;
use std::path::Path;

fn fixture() -> (tempfile::TempDir, String, Journal) {
    let tmp = tempfile::tempdir().unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let journal = Journal::create(tmp.path(), &id).unwrap();
    (tmp, id, journal)
}

#[cfg(any(windows, unix))]
#[test]
fn aborted_empty_directory_removal_restores_the_original_object() {
    fn identity(path: &Path) -> (u64, u64) {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let file = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(0x02000000)
                .open(path)
                .unwrap();
            let info = winapi_util::file::information(&file).unwrap();
            (info.volume_serial_number(), info.file_index())
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let metadata = std::fs::metadata(path).unwrap();
            (metadata.dev(), metadata.ino())
        }
    }
    let (project, _, mut journal) = fixture();
    let directory = project.path().join("empty");
    std::fs::create_dir(&directory).unwrap();
    let before = identity(&directory);
    journal.remove_empty_dir(Path::new("empty")).unwrap();
    journal.resolve(Outcome::Aborted).unwrap();
    assert_eq!(identity(&directory), before);
}

#[test]
fn replacement_restores_original_bytes_after_abort() {
    let (tmp, id, mut journal) = fixture();
    std::fs::write(tmp.path().join("source.typ"), b"before").unwrap();
    journal.write(Path::new("source.typ"), b"after").unwrap();
    assert_eq!(
        std::fs::read(tmp.path().join("source.typ")).unwrap(),
        b"after"
    );
    drop(journal);
    Journal::open(tmp.path(), &id)
        .unwrap()
        .resolve(Outcome::Aborted)
        .unwrap();
    assert_eq!(
        std::fs::read(tmp.path().join("source.typ")).unwrap(),
        b"before"
    );
    assert!(pending(tmp.path()).unwrap().is_empty());
}

#[test]
fn replacement_keeps_new_bytes_after_committed_sql() {
    let (tmp, _, mut journal) = fixture();
    std::fs::write(tmp.path().join("source.typ"), b"before").unwrap();
    journal.write(Path::new("source.typ"), b"after").unwrap();
    journal.resolve(Outcome::Committed).unwrap();
    assert_eq!(
        std::fs::read(tmp.path().join("source.typ")).unwrap(),
        b"after"
    );
    assert!(pending(tmp.path()).unwrap().is_empty());
}

#[cfg(any(windows, unix))]
#[test]
fn aborted_replacement_restores_the_original_file_identity_and_mtime() {
    fn identity(path: &Path) -> (u64, u64) {
        #[cfg(windows)]
        {
            let file = std::fs::File::open(path).unwrap();
            let info = winapi_util::file::information(&file).unwrap();
            (info.volume_serial_number(), info.file_index())
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let meta = std::fs::metadata(path).unwrap();
            (meta.dev(), meta.ino())
        }
    }
    let (tmp, _, mut journal) = fixture();
    let path = tmp.path().join("source.typ");
    std::fs::write(&path, b"before").unwrap();
    let before_identity = identity(&path);
    let before_mtime = std::fs::metadata(&path).unwrap().modified().unwrap();
    journal.write(Path::new("source.typ"), b"after").unwrap();
    journal.resolve(Outcome::Aborted).unwrap();
    assert_eq!(
        identity(&path),
        before_identity,
        "rollback replaced the original source identity"
    );
    assert_eq!(
        std::fs::metadata(&path).unwrap().modified().unwrap(),
        before_mtime
    );
}

#[test]
fn new_file_and_only_its_new_parent_directories_are_removed_on_abort() {
    let (tmp, _, mut journal) = fixture();
    std::fs::create_dir(tmp.path().join("existing")).unwrap();
    journal.mkdir(Path::new("existing/new/nested")).unwrap();
    journal
        .create_file(Path::new("existing/new/nested/source.typ"), b"new")
        .unwrap();
    journal.resolve(Outcome::Aborted).unwrap();
    assert!(tmp.path().join("existing").is_dir());
    assert!(!tmp.path().join("existing/new").exists());
}

#[test]
fn create_only_never_overwrites_an_occupied_path() {
    let (tmp, _, mut journal) = fixture();
    std::fs::write(tmp.path().join("source.typ"), b"before").unwrap();
    assert!(
        journal
            .create_file(Path::new("source.typ"), b"after")
            .is_err()
    );
    journal.resolve(Outcome::Aborted).unwrap();
    assert_eq!(
        std::fs::read(tmp.path().join("source.typ")).unwrap(),
        b"before"
    );
}

#[test]
fn moves_and_category_directory_removal_restore_in_reverse_order() {
    let (tmp, id, mut journal) = fixture();
    std::fs::create_dir_all(tmp.path().join("old")).unwrap();
    std::fs::create_dir_all(tmp.path().join("general")).unwrap();
    std::fs::write(tmp.path().join("old/one.typ"), b"one").unwrap();
    std::fs::write(tmp.path().join("old/two.typ"), b"two").unwrap();
    journal
        .move_path(Path::new("old/one.typ"), Path::new("general/one.typ"))
        .unwrap();
    journal
        .move_path(Path::new("old/two.typ"), Path::new("general/two.typ"))
        .unwrap();
    journal.remove_empty_dir(Path::new("old")).unwrap();
    drop(journal);
    Journal::open(tmp.path(), &id)
        .unwrap()
        .resolve(Outcome::Aborted)
        .unwrap();
    assert_eq!(
        std::fs::read(tmp.path().join("old/one.typ")).unwrap(),
        b"one"
    );
    assert_eq!(
        std::fs::read(tmp.path().join("old/two.typ")).unwrap(),
        b"two"
    );
    assert!(
        tmp.path()
            .join("general")
            .read_dir()
            .unwrap()
            .next()
            .is_none()
    );
}

#[test]
fn deleted_tree_is_retained_until_resolution_and_restored_after_abort() {
    let (tmp, id, mut journal) = fixture();
    std::fs::create_dir_all(tmp.path().join("theme/static")).unwrap();
    std::fs::write(
        tmp.path().join("theme/static/private.txt"),
        b"private fixture",
    )
    .unwrap();
    journal.remove(Path::new("theme")).unwrap();
    assert!(!tmp.path().join("theme").exists());
    assert_eq!(pending(tmp.path()).unwrap(), vec![id.clone()]);
    drop(journal);
    Journal::open(tmp.path(), &id)
        .unwrap()
        .resolve(Outcome::Aborted)
        .unwrap();
    assert_eq!(
        std::fs::read(tmp.path().join("theme/static/private.txt")).unwrap(),
        b"private fixture"
    );
}

#[test]
fn deleted_tree_is_removed_after_committed_sql() {
    let (tmp, _, mut journal) = fixture();
    std::fs::create_dir(tmp.path().join("theme")).unwrap();
    std::fs::write(tmp.path().join("theme/private.txt"), b"private fixture").unwrap();
    journal.remove(Path::new("theme")).unwrap();
    journal.resolve(Outcome::Committed).unwrap();
    assert!(!tmp.path().join("theme").exists());
    assert!(pending(tmp.path()).unwrap().is_empty());
}

#[test]
fn staged_tree_replacement_keeps_or_restores_the_entire_tree() {
    for outcome in [Outcome::Committed, Outcome::Aborted] {
        let (tmp, id, mut journal) = fixture();
        std::fs::create_dir(tmp.path().join("theme")).unwrap();
        std::fs::write(tmp.path().join("theme/old.typ"), b"old").unwrap();
        let stage = journal.stage_directory().unwrap();
        std::fs::write(stage.join("new.typ"), b"new").unwrap();
        journal
            .install_tree(Path::new("theme"), &stage, true)
            .unwrap();
        drop(journal);
        Journal::open(tmp.path(), &id)
            .unwrap()
            .resolve(outcome)
            .unwrap();
        let expected = if outcome == Outcome::Committed {
            "new.typ"
        } else {
            "old.typ"
        };
        let other = if outcome == Outcome::Committed {
            "old.typ"
        } else {
            "new.typ"
        };
        assert!(tmp.path().join("theme").join(expected).is_file());
        assert!(!tmp.path().join("theme").join(other).exists());
    }
}

#[test]
fn unexpected_manual_change_is_not_overwritten_and_journal_is_retained() {
    let (tmp, id, mut journal) = fixture();
    let path = tmp.path().join("source.typ");
    std::fs::write(&path, b"before").unwrap();
    journal.write(Path::new("source.typ"), b"after").unwrap();
    std::fs::write(&path, b"unexpected manual edit").unwrap();
    assert!(journal.resolve(Outcome::Aborted).is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"unexpected manual edit");
    assert_eq!(pending(tmp.path()).unwrap(), vec![id]);
}

#[test]
fn paths_cannot_escape_or_modify_the_recovery_store() {
    let (tmp, _, mut journal) = fixture();
    for path in [
        "../escape",
        "/absolute",
        ".sakka-mutations/format",
        "nested/../escape",
    ] {
        assert!(journal.write(Path::new(path), b"unsafe").is_err(), "{path}");
    }
    journal.resolve(Outcome::Aborted).unwrap();
    assert!(pending(tmp.path()).unwrap().is_empty());
}

#[test]
fn metadata_written_grows_linearly_with_actions() {
    let (_tmp, _, mut journal) = fixture();
    for index in 0..32 {
        journal
            .create_file(Path::new(&format!("{index}.typ")), b"body")
            .unwrap();
    }
    let halfway = journal.metadata_written();
    for index in 32..64 {
        journal
            .create_file(Path::new(&format!("{index}.typ")), b"body")
            .unwrap();
    }
    assert!(
        journal.metadata_written() < 3 * halfway,
        "metadata was repeatedly rewritten: {} then {} bytes",
        halfway,
        journal.metadata_written()
    );
    println!(
        "journal metadata bytes: 32 actions={halfway}, 64 actions={}",
        journal.metadata_written()
    );
    journal.resolve(Outcome::Aborted).unwrap();
}

#[cfg(unix)]
#[test]
fn move_bound_covers_the_recorded_move() {
    let (_tmp, _, mut journal) = fixture();
    let filename = format!("{}.typ", "\"".repeat(200));
    let from = format!("a/{filename}");
    let to = format!("b/{filename}");
    journal.create_file(Path::new(&from), b"body").unwrap();
    journal.mkdir(Path::new("b")).unwrap();
    let before = journal.metadata_written();
    journal.move_path(Path::new(&from), Path::new(&to)).unwrap();
    let growth = journal.metadata_written() - before;
    let bound = move_metadata_bound(&from, &to);
    assert!(
        growth <= bound,
        "move journal growth {growth} exceeds {bound}"
    );
    assert!(
        growth >= bound - 128,
        "move journal growth {growth} is more than 128 bytes under bound {bound}"
    );
    journal.resolve(Outcome::Aborted).unwrap();
}

#[cfg(unix)]
#[test]
fn remove_bound_covers_the_recorded_removal() {
    let (_tmp, _, mut journal) = fixture();
    let path = format!("a/{}.typ", "\"".repeat(200));
    journal.create_file(Path::new(&path), b"body").unwrap();
    let before = journal.metadata_written();
    journal.remove(Path::new(&path)).unwrap();
    let growth = journal.metadata_written() - before;
    let bound = remove_metadata_bound(&path);
    assert!(
        growth <= bound,
        "removal journal growth {growth} exceeds {bound}"
    );
    assert!(
        growth >= bound - 128,
        "removal journal growth {growth} is more than 128 bytes under bound {bound}"
    );
    journal.resolve(Outcome::Aborted).unwrap();
}

#[test]
fn a_removal_of_checked_bytes_keeps_a_file_that_changed() {
    let (tmp, _, mut journal) = fixture();
    std::fs::write(tmp.path().join("checked.typ"), b"checked").unwrap();
    std::fs::write(tmp.path().join("checked.typ"), b"saved since").unwrap();
    assert!(
        !journal
            .remove_if_holds(Path::new("checked.typ"), b"checked")
            .unwrap()
    );
    assert_eq!(
        std::fs::read(tmp.path().join("checked.typ")).unwrap(),
        b"saved since"
    );
    assert!(
        journal
            .remove_if_holds(Path::new("checked.typ"), b"saved since")
            .unwrap()
    );
    assert!(!tmp.path().join("checked.typ").exists());
    assert!(
        !journal
            .remove_if_holds(Path::new("checked.typ"), b"saved since")
            .unwrap()
    );
    journal.resolve(Outcome::Aborted).unwrap();
}

#[test]
fn a_removal_refuses_a_file_that_was_saved_after_its_state_was_recorded() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("checked.typ");
    std::fs::write(&file, b"checked").unwrap();
    let removal = super::actions::Action::Remove {
        path: "checked.typ".into(),
        before: super::paths::state(&file).unwrap().unwrap(),
        backup: "backup".into(),
    };
    std::fs::write(&file, b"saved since").unwrap();
    let artifacts = tempfile::tempdir().unwrap();
    assert!(removal.apply(tmp.path(), artifacts.path()).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"saved since");
}

#[test]
fn committed_cleanup_preserves_an_unexpected_backup_edit() {
    let (tmp, id, mut journal) = fixture();
    std::fs::write(tmp.path().join("source.typ"), b"before").unwrap();
    journal.write(Path::new("source.typ"), b"after").unwrap();
    let backup = journal
        .manifest_path()
        .parent()
        .unwrap()
        .read_dir()
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.is_file() && std::fs::read(path).unwrap() == b"before")
        .unwrap();
    std::fs::write(&backup, b"unexpected backup edit").unwrap();
    assert!(journal.resolve(Outcome::Committed).is_err());
    assert_eq!(std::fs::read(backup).unwrap(), b"unexpected backup edit");
    assert_eq!(pending(tmp.path()).unwrap(), vec![id]);
}

#[test]
fn interrupted_empty_journal_initialization_can_be_recovered() {
    let (tmp, id, journal) = fixture();
    std::fs::remove_file(journal.manifest_path()).unwrap();
    drop(journal);
    Journal::open(tmp.path(), &id)
        .unwrap()
        .resolve(Outcome::Aborted)
        .unwrap();
    assert!(pending(tmp.path()).unwrap().is_empty());
}

#[test]
fn interrupted_last_record_is_ignored_before_recovery_appends() {
    use std::io::Write;
    let (tmp, id, mut journal) = fixture();
    std::fs::write(tmp.path().join("source.typ"), b"before").unwrap();
    journal.write(Path::new("source.typ"), b"after").unwrap();
    std::fs::OpenOptions::new()
        .append(true)
        .open(journal.manifest_path())
        .unwrap()
        .write_all(br#"{"record":"artifact","name":"artifact-"#)
        .unwrap();
    drop(journal);
    Journal::open(tmp.path(), &id)
        .unwrap()
        .resolve(Outcome::Aborted)
        .unwrap();
    assert_eq!(
        std::fs::read(tmp.path().join("source.typ")).unwrap(),
        b"before"
    );
}

#[test]
fn interrupted_format_initialization_can_be_recovered_without_existing_actions() {
    let tmp = tempfile::tempdir().unwrap();
    let store = tmp.path().join(".sakka-mutations");
    super::paths::private_directory(&store).unwrap();
    std::fs::write(store.join("format"), b"sakka-mut").unwrap();
    let mut journal = Journal::create(tmp.path(), &uuid::Uuid::new_v4().to_string()).unwrap();
    journal.resolve(Outcome::Aborted).unwrap();
}

#[cfg(unix)]
#[test]
fn linked_ancestor_and_linked_source_are_refused() {
    let (tmp, _, mut journal) = fixture();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("private.typ"), b"outside").unwrap();
    std::os::unix::fs::symlink(outside.path(), tmp.path().join("linked")).unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("private.typ"),
        tmp.path().join("source.typ"),
    )
    .unwrap();
    assert!(
        journal
            .write(Path::new("linked/private.typ"), b"unsafe")
            .is_err()
    );
    assert!(journal.remove(Path::new("source.typ")).is_err());
    assert_eq!(
        std::fs::read(outside.path().join("private.typ")).unwrap(),
        b"outside"
    );
}

#[cfg(windows)]
#[test]
fn reparse_ancestor_is_refused_without_modifying_its_destination() {
    use std::os::windows::process::CommandExt;
    let (tmp, _, mut journal) = fixture();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("private.typ"), b"outside").unwrap();
    let link = tmp.path().join("linked");
    let status = std::process::Command::new("cmd.exe")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(outside.path())
        .creation_flags(0x08000000)
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
    assert!(
        journal
            .write(Path::new("linked/private.typ"), b"unsafe")
            .is_err()
    );
    assert_eq!(
        std::fs::read(outside.path().join("private.typ")).unwrap(),
        b"outside"
    );
    std::fs::remove_dir(link).unwrap();
    journal.resolve(Outcome::Aborted).unwrap();
}

#[cfg(unix)]
#[test]
fn replacement_preserves_private_file_mode() {
    use std::os::unix::fs::PermissionsExt;
    for outcome in [Outcome::Committed, Outcome::Aborted] {
        let (tmp, _, mut journal) = fixture();
        let path = tmp.path().join("private.typ");
        std::fs::write(&path, b"before").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        journal.write(Path::new("private.typ"), b"after").unwrap();
        journal.resolve(outcome).unwrap();
        assert_eq!(
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[cfg(unix)]
#[test]
fn existing_recovery_metadata_must_be_private() {
    use std::os::unix::fs::PermissionsExt;
    let project = tempfile::tempdir().unwrap();
    let store = project.path().join(".sakka-mutations");
    std::fs::create_dir(&store).unwrap();
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(Journal::create(project.path(), &uuid::Uuid::new_v4().to_string()).is_err());
    assert!(!store.join("operations").exists());
}
