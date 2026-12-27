use super::*;
use crate::project_lock::{FORMAT, private_directory, source};

/// A folder as an ordinary copy creates it, open to other accounts.
fn open_folder(path: &Path) {
    fs::create_dir(path).unwrap();
    open_to_others(path);
}

#[cfg(unix)]
fn open_to_others(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// `create_dir` takes over the permissions of the folder around it.
#[cfg(windows)]
fn open_to_others(_: &Path) {}

fn private(folder: &Path) -> bool {
    !lost_permissions(folder).unwrap()
}

/// A copied project after a server used the original.
fn copied() -> (tempfile::TempDir, PathBuf) {
    let project = tempfile::tempdir().unwrap();
    let store = project.path().join(STORE);
    open_folder(&store);
    open_folder(&store.join("operations"));
    fs::write(store.join("format"), FORMAT).unwrap();
    fs::write(store.join("writer.lock"), b"").unwrap();
    (project, store)
}

#[test]
fn a_command_runs_on_a_copied_project() {
    let (project, store) = copied();
    assert!(private_directory(&store).is_err());

    drop(source(project.path()).unwrap());

    assert!(private(&store));
    assert!(private(&store.join("operations")));
    // A build without its database refuses to render drafts because of this file.
    assert_eq!(fs::read(store.join("format")).unwrap(), FORMAT);
    for name in ["writer.lock", "format"] {
        let file = store.join(name);
        assert!(is_private(&file, &fs::metadata(&file).unwrap()).unwrap());
    }
}

#[cfg(feature = "serve")]
#[test]
fn a_server_checks_the_permissions_first() {
    let (project, store) = copied();
    open_folder(&store.join("operations/change"));

    let output = project.path().join("public");
    let error = crate::serve::run(project.path().into(), output, 0, "127.0.0.1", false)
        .unwrap_err()
        .to_string();

    assert!(error.contains("unfinished change"), "{error}");
}

#[cfg(feature = "serve")]
#[test]
fn a_server_opens_the_journal_of_a_copied_project() {
    let (project, _) = copied();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let open = || runtime.block_on(crate::mutation_store::shared_lease(project.path()));
    assert!(open().is_err());

    restore(project.path()).unwrap();

    drop(open().unwrap());
}

#[test]
fn only_the_inner_folder_lost_its_permissions() {
    let project = tempfile::tempdir().unwrap();
    let store = project.path().join(STORE);
    private_directory(&store).unwrap();
    open_folder(&store.join("operations"));

    restore(project.path()).unwrap();

    assert!(private(&store.join("operations")));
}

#[test]
fn copied_media_locks_keep_their_files() {
    let project = tempfile::tempdir().unwrap();
    let locks = project.path().join(MEDIA_LOCKS);
    open_folder(&locks);
    fs::write(locks.join("notes.txt"), b"mine").unwrap();
    assert!(private_directory(&locks).is_err());

    restore(project.path()).unwrap();

    private_directory(&locks).unwrap();
    assert_eq!(fs::read(locks.join("notes.txt")).unwrap(), b"mine");
}

#[test]
fn an_unfinished_change_is_left_alone() {
    let (project, store) = copied();
    let change = store.join("operations/change");
    open_folder(&change);
    fs::write(change.join("manifest.jsonl"), b"change").unwrap();

    let error = source(project.path()).err().expect("refused").to_string();

    assert!(error.contains("unfinished change"), "{error}");
    assert!(error.contains(&store.display().to_string()), "{error}");
    assert!(!private(&store));
    assert_eq!(fs::read(change.join("manifest.jsonl")).unwrap(), b"change");
}

#[test]
fn an_unfinished_change_that_lost_its_own_permissions_is_named() {
    let project = tempfile::tempdir().unwrap();
    let store = project.path().join(STORE);
    private_directory(&store).unwrap();
    private_directory(&store.join("operations")).unwrap();
    open_folder(&store.join("operations/change"));

    let error = restore(project.path()).unwrap_err().to_string();

    assert!(error.contains("unfinished change"), "{error}");
    assert!(!private(&store.join("operations/change")));
}

/// The message names this command for a site without an original.
#[cfg(unix)]
#[test]
fn the_named_command_opens_the_way_to_a_recovery() {
    let (project, store) = copied();
    let change = store.join("operations/change");
    open_folder(&change);
    fs::write(change.join("manifest.jsonl"), b"change").unwrap();
    let error = restore(project.path()).unwrap_err().to_string();
    let (_, command) = error.split_once("run: ").unwrap();

    let status = std::process::Command::new("sh")
        .args(["-c", command])
        .status()
        .unwrap();

    assert!(status.success());
    restore(project.path()).unwrap();
    assert!(private(&change));
    let mode = std::os::unix::fs::PermissionsExt::mode(
        &fs::metadata(change.join("manifest.jsonl"))
            .unwrap()
            .permissions(),
    );
    assert_ne!(mode & 0o077, 0, "a recovery compares the mode of the files");
}

#[test]
fn a_running_command_keeps_its_lock() {
    let project = tempfile::tempdir().unwrap();
    let running = source(project.path()).unwrap();
    let store = project.path().join(STORE);
    #[cfg(unix)]
    open_to_others(&store);
    let operations = store.join("operations");
    open_folder(&operations);

    let refused = source(project.path()).err().expect("refused").to_string();

    assert!(
        refused.contains("A project write or recovery is active"),
        "{refused}"
    );
    assert!(private(&store) && private(&operations));
    drop(running);
}

#[test]
fn a_link_in_place_of_a_folder_is_refused() {
    let project = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let target = elsewhere.path().join("target");
    open_folder(&target);
    let locks = project.path().join(MEDIA_LOCKS);
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &locks).unwrap();
    // A junction needs no extra rights.
    #[cfg(windows)]
    assert!(
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([&locks, &target])
            .output()
            .unwrap()
            .status
            .success()
    );

    assert!(restore(project.path()).is_err());
    assert!(make_private(&locks).is_err());

    assert!(!private(&target));
}
