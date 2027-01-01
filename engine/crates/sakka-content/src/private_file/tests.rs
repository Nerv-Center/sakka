use super::*;
use std::fs::{self, Permissions};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt, chown, lchown, symlink};

/// The account `nobody` on most systems. Only its number matters here.
const OTHER: u32 = 65534;

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, Permissions::from_mode(mode)).unwrap();
}

/// Only root can change owners, so the ownership tests check nothing for other
/// accounts.
fn is_root(folder: &Path) -> bool {
    fs::metadata(folder).unwrap().uid() == 0
}

#[test]
fn a_write_leaves_nothing_else_in_the_folder() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("secret");
    write(&path, b"first").unwrap();
    write(&path, b"second").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"second");
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
}

#[test]
fn a_failed_write_keeps_what_was_there_and_leaves_nothing_behind() {
    let folder = tempfile::tempdir().unwrap();
    // A folder cannot be replaced by a file.
    let path = folder.path().join("secret");
    fs::create_dir(&path).unwrap();
    let error = write(&path, b"new").unwrap_err();
    assert!(format!("{error:#}").contains("secret"), "{error:#}");
    assert!(path.is_dir());
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
}

#[test]
fn a_write_through_a_link_replaces_the_file_it_names() {
    let folder = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let target = elsewhere.path().join("target");
    fs::write(&target, b"old").unwrap();
    let link = folder.path().join("secret");
    symlink(&target, &link).unwrap();

    write(&link, b"new").unwrap();

    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read(&target).unwrap(), b"new");
    assert_eq!(mode(&target), 0o600);
}

#[test]
fn a_link_to_a_missing_file_stays_and_gets_a_private_file() {
    let folder = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let link = |name: &str| {
        let link = folder.path().join(name);
        symlink(elsewhere.path().join(name), &link).unwrap();
        link
    };
    let (secret, database) = (link("secret"), link("database"));

    write(&secret, b"new").unwrap();
    create(&database).unwrap();

    for link in [&secret, &database] {
        assert!(fs::symlink_metadata(link).unwrap().is_symlink());
        assert_eq!(mode(link), 0o600, "{}", link.display());
    }
    assert_eq!(fs::read(elsewhere.path().join("secret")).unwrap(), b"new");
}

#[test]
fn creating_a_file_that_exists_changes_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("database");
    fs::write(&path, b"rows").unwrap();
    set_mode(&path, 0o640);
    create(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"rows");
    assert_eq!(mode(&path), 0o640);
}

#[test]
fn restricting_removes_access_for_the_group_and_everyone_else() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("database");
    fs::write(&path, b"rows").unwrap();
    for (before, after) in [(0o644, 0o600), (0o660, 0o600), (0o444, 0o400)] {
        set_mode(&path, before);
        restrict(&path).unwrap();
        assert_eq!(mode(&path), after, "from {before:o}");
    }
    restrict(&folder.path().join("missing")).unwrap();
    // Any other failure is reported: here a path through a file.
    assert!(restrict(&path.join("database")).is_err());
}

/// The server of root does not need to share them, also in the folder of another
/// account where a server of that account ran before.
#[test]
fn root_keeps_what_it_makes() {
    let site = tempfile::tempdir().unwrap();
    if !is_root(site.path()) {
        return;
    }
    let store = site.path().join(STORE);
    fs::create_dir(&store).unwrap();
    for folder in [site.path(), &store] {
        chown(folder, Some(OTHER), Some(OTHER)).unwrap();
    }
    let paths = ["secret", "database", "lock"].map(|name| site.path().join(name));

    write(&paths[0], b"new").unwrap();
    create(&paths[1]).unwrap();
    open(&paths[2]).unwrap();

    for path in paths {
        let owner = fs::metadata(&path).unwrap().uid();
        assert_eq!(owner, 0, "{}", path.display());
    }
}

#[test]
fn root_keeps_the_owner_of_a_file_it_replaces() {
    let site = tempfile::tempdir().unwrap();
    if !is_root(site.path()) {
        return;
    }
    let path = site.path().join("secret");
    for folder in [0, OTHER] {
        chown(site.path(), Some(folder), Some(folder)).unwrap();
        for owner in [(0, 0), (OTHER, 1234)] {
            fs::write(&path, b"old").unwrap();
            chown(&path, Some(owner.0), Some(owner.1)).unwrap();
            write(&path, b"new").unwrap();
            let found = fs::metadata(&path).unwrap();
            assert_eq!((found.uid(), found.gid()), owner, "folder of {folder}");
            assert_eq!(fs::read(&path).unwrap(), b"new");
        }
    }
}

/// A container can take this right from root.
#[cfg(target_os = "linux")]
#[test]
fn root_that_cannot_change_owners_still_replaces_a_file() {
    use rustix::thread::{CapabilitySet, capabilities, set_capabilities};
    let site = tempfile::tempdir().unwrap();
    if !is_root(site.path()) {
        return;
    }
    let path = site.path().join("secret");
    fs::write(&path, b"old").unwrap();
    chown(&path, Some(OTHER), Some(OTHER)).unwrap();

    std::thread::scope(|scope| {
        // Linux keeps these rights for each thread, so the other tests keep theirs.
        let limited = scope.spawn(|| {
            let mut rights = capabilities(None).unwrap();
            rights.effective.remove(CapabilitySet::CHOWN);
            set_capabilities(None, rights).unwrap();
            write(&path, b"new").unwrap();
        });
        limited.join().unwrap();
    });

    assert_eq!(fs::read(&path).unwrap(), b"new");
    assert_eq!(
        (fs::metadata(&path).unwrap().uid(), mode(&path)),
        (0, 0o600)
    );
}

/// The system refuses every change of the owner through a file that was opened
/// with `O_PATH`, also one to the owner it has.
#[cfg(target_os = "linux")]
#[test]
fn the_owner_is_changed_only_if_it_differs() {
    use rustix::fs::OFlags;
    use std::os::unix::fs::OpenOptionsExt;
    let site = tempfile::tempdir().unwrap();
    if !is_root(site.path()) {
        return;
    }
    let (new, old) = (site.path().join("new"), site.path().join("old"));
    fs::write(&new, b"").unwrap();
    fs::write(&old, b"").unwrap();
    let new = File::options()
        .read(true)
        .custom_flags(OFlags::PATH.bits().cast_signed())
        .open(&new)
        .unwrap();

    unix::keep_owner(&new, &old).unwrap();

    chown(&old, Some(OTHER), Some(OTHER)).unwrap();
    assert!(unix::keep_owner(&new, &old).is_err());
}

#[test]
fn root_keeps_a_new_file_where_it_cannot_change_owners() {
    use rustix::io::Errno;
    let keeps = |error: Errno| unix::cannot_change_owners(&error.into());
    for error in [Errno::PERM, Errno::INVAL, Errno::NOSYS, Errno::OPNOTSUPP] {
        assert!(keeps(error), "{error}");
    }
    assert!(!keeps(Errno::IO));
}

#[test]
fn a_file_is_overwritten_only_after_it_was_opened() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("settings");
    fs::write(&path, b"a long text").unwrap();
    let mut file = open_to_overwrite(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"a long text");
    overwrite(&mut file, b"short").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"short");
}

#[test]
fn an_opened_file_is_new_and_closed_to_other_accounts_or_stays_as_it_is() {
    let site = tempfile::tempdir().unwrap();
    let lock = site.path().join("lock");
    open(&lock).unwrap().write_all(b"kept").unwrap();
    assert_eq!(mode(&lock), 0o600);

    set_mode(&lock, 0o640);
    let mut text = String::new();
    open(&lock).unwrap().read_to_string(&mut text).unwrap();
    assert_eq!((text.as_str(), mode(&lock)), ("kept", 0o640));
}

#[test]
fn a_file_is_opened_through_no_link() {
    let site = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    fs::write(elsewhere.path().join("existing"), b"").unwrap();
    for name in ["existing", "missing"] {
        symlink(elsewhere.path().join(name), site.path().join(name)).unwrap();
        assert!(open(&site.path().join(name)).is_err(), "{name}");
    }
    symlink(elsewhere.path(), site.path().join(STORE)).unwrap();
    assert!(open(&site.path().join(STORE).join("lock")).is_err());
    assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 1);
}

#[test]
fn the_account_of_the_server_is_known_once_it_ran_or_if_only_one_can_write() {
    let site = tempfile::tempdir().unwrap();
    let owner = fs::metadata(site.path()).unwrap().uid();
    let found = || {
        let account = server_account(site.path()).unwrap();
        (account.uid, account.known)
    };
    let modes = [
        (0o700, true),
        (0o755, true),
        (0o775, false),
        (0o757, false),
        (0o777, false),
    ];
    for (mode, known) in modes {
        set_mode(site.path(), mode);
        assert_eq!(found(), (owner, known), "{mode:o}");
    }

    let store = site.path().join(STORE);
    symlink(site.path(), &store).unwrap();
    assert_eq!(found(), (owner, false), "a link says nothing");
    fs::remove_file(&store).unwrap();

    fs::create_dir(&store).unwrap();
    set_mode(&store, 0o700);
    fs::write(store.join(WRITER_LOCK), b"").unwrap();
    assert_eq!(found(), (owner, true));
    if is_root(site.path()) {
        chown(&store, Some(OTHER), Some(OTHER)).unwrap();
        assert_eq!(found(), (OTHER, true));
    }
    fs::remove_dir_all(&store).unwrap();

    let lock = site.path().join(SERVER_LOCK);
    symlink(site.path().join("missing"), &lock).unwrap();
    assert_eq!(found(), (owner, false), "a link says nothing");
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    assert_eq!(found(), (owner, false), "a folder says nothing");
    fs::remove_dir(&lock).unwrap();
    fs::write(&lock, b"").unwrap();
    set_mode(&lock, 0o600);
    assert_eq!(found(), (owner, true));
}

/// A command that root ran before the first start made the folder as the account
/// of the site. The server of root then made the lock.
#[test]
fn the_lock_of_the_server_counts_before_the_folder() {
    let site = tempfile::tempdir().unwrap();
    if !is_root(site.path()) {
        return;
    }
    let store = site.path().join(STORE);
    fs::create_dir(&store).unwrap();
    set_mode(&store, 0o700);
    fs::write(store.join(WRITER_LOCK), b"").unwrap();
    let lock = site.path().join(SERVER_LOCK);
    fs::write(&lock, b"").unwrap();
    set_mode(&lock, 0o600);
    let account = || server_account(site.path()).unwrap().uid;
    for (of_lock, of_store) in [(0, OTHER), (OTHER, 0)] {
        chown(&lock, Some(of_lock), Some(of_lock)).unwrap();
        chown(&store, Some(of_store), Some(of_store)).unwrap();
        assert_eq!(account(), of_lock);
    }
}

/// Whoever can write to the site can give a file that a third account left there
/// the name of the lock.
#[test]
fn a_file_of_another_account_that_cannot_be_the_lock_does_not_count() {
    const THIRD: u32 = 65533;
    let site = tempfile::tempdir().unwrap();
    if !is_root(site.path()) {
        return;
    }
    chown(site.path(), Some(OTHER), Some(OTHER)).unwrap();
    let lock = site.path().join(SERVER_LOCK);
    let account = || server_account(site.path()).unwrap().uid;
    fs::write(&lock, b"text").unwrap();
    chown(&lock, Some(THIRD), Some(THIRD)).unwrap();
    assert_eq!(account(), OTHER, "a file with content");

    fs::write(&lock, b"").unwrap();
    let second = site.path().join("second");
    fs::hard_link(&lock, &second).unwrap();
    assert_eq!(account(), OTHER, "a hard link");

    fs::remove_file(&second).unwrap();
    assert_eq!(account(), THIRD);
}

/// Whoever can write to the site can give any file of root in it the name of the
/// lock, and can make a hard link to other files of root.
#[test]
fn a_file_of_root_that_is_not_the_lock_does_not_count() {
    let site = tempfile::tempdir().unwrap();
    if !is_root(site.path()) {
        return;
    }
    chown(site.path(), Some(OTHER), Some(OTHER)).unwrap();
    let lock = site.path().join(SERVER_LOCK);
    let account = || server_account(site.path()).unwrap().uid;
    fs::write(&lock, b"").unwrap();
    set_mode(&lock, 0o600);
    assert_eq!(account(), 0);

    let second = site.path().join("second");
    fs::hard_link(&lock, &second).unwrap();
    assert_eq!(account(), OTHER, "a hard link");
    fs::remove_file(&second).unwrap();
    assert_eq!(account(), 0);

    fs::write(&lock, b"text").unwrap();
    assert_eq!(account(), OTHER, "a file with content");
    fs::write(&lock, b"").unwrap();

    set_mode(&lock, 0o644);
    assert_eq!(account(), OTHER, "the mode of other files");
    close_lock_of_root(&File::open(&lock).unwrap());
    assert_eq!(account(), 0);
}

#[test]
fn root_closes_only_a_file_that_can_be_its_lock() {
    let folder = tempfile::tempdir().unwrap();
    if !is_root(folder.path()) {
        return;
    }
    let lock = folder.path().join(SERVER_LOCK);
    let second = folder.path().join("second");
    let mode_after = || {
        close_lock_of_root(&File::open(&lock).unwrap());
        mode(&lock)
    };
    fs::write(&lock, b"text").unwrap();
    set_mode(&lock, 0o644);
    assert_eq!(mode_after(), 0o644, "a file with content");
    fs::write(&lock, b"").unwrap();
    fs::hard_link(&lock, &second).unwrap();
    assert_eq!(mode_after(), 0o644, "a hard link");
    fs::remove_file(&second).unwrap();
    chown(&lock, Some(OTHER), Some(OTHER)).unwrap();
    assert_eq!(mode_after(), 0o644, "the lock of another account");
    chown(&lock, Some(0), Some(0)).unwrap();
    assert_eq!(mode_after(), 0o600);
}

/// Whoever can write to the site can give any folder of root in it the name that
/// the folder of a server of root has.
#[test]
fn a_folder_of_root_that_sakka_did_not_make_does_not_count() {
    let site = tempfile::tempdir().unwrap();
    if !is_root(site.path()) {
        return;
    }
    chown(site.path(), Some(OTHER), Some(OTHER)).unwrap();
    let store = site.path().join(STORE);
    let lock = store.join(WRITER_LOCK);
    let account = || server_account(site.path()).unwrap().uid;
    fs::create_dir(&store).unwrap();
    set_mode(&store, 0o700);
    assert_eq!(account(), OTHER, "no lock");

    let other = tempfile::NamedTempFile::new().unwrap();
    symlink(other.path(), &lock).unwrap();
    assert_eq!(account(), OTHER, "a link to a file of root");
    fs::remove_file(&lock).unwrap();

    // An earlier version made the lock with the usual mode.
    fs::write(&lock, b"").unwrap();
    // In a folder that passes its group on, a new folder has this bit too.
    for mode in [0o700, 0o2700] {
        set_mode(&store, mode);
        assert_eq!(account(), 0, "{mode:o}");
    }
    set_mode(&store, 0o755);
    assert_eq!(account(), OTHER, "open to others");
    set_mode(&store, 0o700);
    chown(&lock, Some(OTHER), Some(OTHER)).unwrap();
    assert_eq!(account(), OTHER, "the lock of another account");
}

#[test]
fn an_account_without_an_entry_gets_no_group_of_root_that_it_does_not_need() {
    let site = tempfile::tempdir().unwrap();
    if !is_root(site.path()) {
        return;
    }
    let group = || server_account(site.path()).unwrap().gid;
    chown(site.path(), Some(OTHER), Some(1234)).unwrap();
    assert_eq!(group(), 1234);
    chown(site.path(), Some(OTHER), Some(0)).unwrap();
    assert_eq!(group(), OTHER);

    // The account can use this folder only through the group.
    let store = site.path().join(STORE);
    fs::create_dir(&store).unwrap();
    chown(&store, Some(OTHER), Some(0)).unwrap();
    chown(site.path(), Some(0), Some(0)).unwrap();
    assert_eq!(group(), 0);
}

/// The account of the site can point a link at any file. In a folder that root
/// owns, another account can have made one through the group of the folder.
#[test]
fn root_follows_only_its_own_links() {
    for owner in [0, OTHER] {
        let (site, system) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        if !is_root(site.path()) {
            return;
        }
        chown(site.path(), Some(owner), Some(owner)).unwrap();
        let (existing, missing) = (system.path().join("passwd"), system.path().join("nologin"));
        fs::write(&existing, b"system").unwrap();
        set_mode(&existing, 0o644);
        let (first, second) = (site.path().join("first"), site.path().join("second"));
        symlink(&existing, &first).unwrap();
        symlink(&missing, &second).unwrap();

        for link in [&first, &second] {
            lchown(link, Some(OTHER), Some(OTHER)).unwrap();
            let error = write(link, b"new").unwrap_err();
            assert!(format!("{error:#}").contains("it is a link"), "{error:#}");
            let error = open_to_overwrite(link).unwrap_err();
            assert!(error.to_string().contains("it is a link"), "{error}");
        }
        let error = create(&second).unwrap_err();
        assert!(error.to_string().contains("it is a link"), "{error}");
        assert!(!missing.exists());
        // There is nothing to make. A server of root opens the database it always had.
        create(&first).unwrap();
        assert!(restrict(&first).is_err());
        assert_eq!(fs::read(&existing).unwrap(), b"system");
        assert_eq!(mode(&existing), 0o644);

        for link in [&first, &second] {
            lchown(link, Some(0), Some(0)).unwrap();
            create(link).unwrap();
        }
        restrict(&first).unwrap();
        assert_eq!((mode(&existing), mode(&missing)), (0o600, 0o600));
        write(&second, b"new").unwrap();
        assert_eq!(fs::read(&missing).unwrap(), b"new");
        overwrite(&mut open_to_overwrite(&first).unwrap(), b"new").unwrap();
        assert_eq!(fs::read(&existing).unwrap(), b"new");
    }
}

/// A link of root can lead to one that another account made.
#[test]
fn root_checks_every_link_on_the_way() {
    let (site, system) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    if !is_root(site.path()) {
        return;
    }
    let (link, next) = (site.path().join("link"), site.path().join("next"));
    symlink("next", &link).unwrap();
    symlink(system.path().join("nologin"), &next).unwrap();
    lchown(&next, Some(OTHER), Some(OTHER)).unwrap();

    assert!(write(&link, b"new").is_err());
    assert!(create(&link).is_err());
    assert_eq!(fs::read_dir(system.path()).unwrap().count(), 0);

    lchown(&next, Some(0), Some(0)).unwrap();
    write(&link, b"new").unwrap();
    assert_eq!(fs::read(system.path().join("nologin")).unwrap(), b"new");
}

#[test]
fn a_link_to_itself_is_an_error() {
    let site = tempfile::tempdir().unwrap();
    let link = site.path().join("link");
    symlink("link", &link).unwrap();
    assert!(write(&link, b"new").is_err());
    assert!(create(&link).is_err());
}
