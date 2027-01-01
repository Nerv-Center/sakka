//! Files that only the account Sakka runs as may open: `.secrets.toml` and
//! the databases.
//!
//! On Unix they have mode 0600. A command that runs as root gives the files it
//! makes to the account that owns the site, so that the server can still open
//! them. On Windows a file keeps the permissions of its folder.

use anyhow::Result;
use std::fs::File;
use std::io;
use std::path::Path;

/// The lock in a site that the server makes before anything else. Of the other
/// commands, only those that change accounts open it.
pub const SERVER_LOCK: &str = ".sakka-maintenance.lock";
/// The folder in a site that Sakka makes at the first start or command.
pub const STORE: &str = ".sakka-mutations";
/// The lock in [`STORE`]. Sakka makes it right after the folder.
pub const WRITER_LOCK: &str = "writer.lock";

/// The account that the server of a site runs as, as far as its files tell.
#[cfg(unix)]
#[derive(Debug)]
pub struct ServerAccount {
    /// The owner of [`SERVER_LOCK`]. Without one, the owner of [`STORE`] or of
    /// the site. A command that ran before the first start can have made
    /// [`STORE`] as another account.
    ///
    /// Those of root count only if Sakka made them. Whoever can write to the
    /// site can give their names to other files and folders of root in it.
    pub uid: u32,
    /// The group the account can have if the user database does not list it.
    pub gid: u32,
    /// False if there is neither of them and other accounts can write to the
    /// site: any of them may be the one that will run the server.
    pub known: bool,
}

/// Which account the server of the site in folder `site` runs as.
#[cfg(unix)]
pub fn server_account(site: &Path) -> io::Result<ServerAccount> {
    unix::server_account(site)
}

/// Replaces `path` with a file that holds `bytes`.
///
/// On Unix this is always a new file. An account that opened the old one while
/// it was readable cannot read `bytes` through it. A link stays a link, and the
/// file it names is replaced. Root writes through no link in the site of another
/// account, which could point it at any file of the system.
pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    #[cfg(unix)]
    {
        unix::write(path, bytes)
    }
    #[cfg(not(unix))]
    {
        Ok(std::fs::write(path, bytes)?)
    }
}

/// Makes an empty file at `path`, unless there is one, for a library that
/// cannot be told which mode to use. Does nothing on Windows.
pub fn create(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        unix::create(path)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

/// Closes the [`SERVER_LOCK`] of a server that runs as root, which an earlier
/// version left open to others. [`server_account`] believes it only then.
///
/// If the disk cannot store that, the server still starts, and the owner of
/// [`STORE`] or of the site counts for commands.
pub fn close_lock_of_root(lock: &File) {
    #[cfg(unix)]
    unix::close_lock_of_root(lock);
    #[cfg(not(unix))]
    let _ = lock;
}

/// Closes an existing file to every account but its owner. Does nothing on
/// Windows or when the file is missing.
///
/// Only the server may call this. Run as root by a command, it could close a
/// file to a server that opens it through the file's group.
pub fn restrict(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        unix::restrict(path)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

#[cfg(unix)]
mod unix {
    use super::{SERVER_LOCK, STORE, ServerAccount, WRITER_LOCK};
    use anyhow::{Context, Result};
    use rustix::fs::{AtFlags, CWD, FileType, Mode, OFlags, openat, statat};
    use rustix::io::Errno;
    use std::fs::{self, File, Metadata, OpenOptions, Permissions};
    use std::io::{self, ErrorKind, Write};
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, fchown};
    use std::path::Path;

    const ROOT: u32 = 0;

    fn folder(path: &Path) -> &Path {
        match path.parent() {
            Some(folder) if !folder.as_os_str().is_empty() => folder,
            _ => Path::new("."),
        }
    }

    fn is_link(path: &Path) -> io::Result<bool> {
        match fs::symlink_metadata(path) {
            Ok(found) => Ok(found.is_symlink()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub(super) fn write(path: &Path, bytes: &[u8]) -> Result<()> {
        let replace = || -> io::Result<()> {
            let target = if is_link(path)? {
                refuse_link_for_root(path)?;
                // The file it names may not exist yet.
                create(path)?;
                fs::canonicalize(path)?
            } else {
                path.to_owned()
            };
            let mut prefix = target.file_name().unwrap_or_default().to_owned();
            prefix.push(".");
            let mut file = tempfile::Builder::new()
                .prefix(&prefix)
                .permissions(Permissions::from_mode(0o600))
                .tempfile_in(folder(&target))?;
            file.write_all(bytes)?;
            give_to_site(file.as_file(), path, &target)?;
            file.as_file().sync_all()?;
            match file.persist(&target) {
                Ok(_) => Ok(()),
                Err(error) if error.error.kind() == ErrorKind::ResourceBusy => Err(io::Error::new(
                    ErrorKind::ResourceBusy,
                    "it is a mount of its own. Mount the folder it is in instead",
                )),
                Err(error) => Err(error.error),
            }
        };
        replace().with_context(|| format!("Failed to write {}", path.display()))
    }

    pub(super) fn create(path: &Path) -> io::Result<()> {
        let mut options = OpenOptions::new();
        options.write(true).mode(0o600);
        match options.create_new(true).open(path) {
            Ok(file) => give_to_site(&file, path, path).inspect_err(|_| {
                // The server could not open it, and the next call would keep it.
                let _ = fs::remove_file(path);
            }),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                if path.try_exists()? {
                    return Ok(());
                }
                // A link to a file that does not exist yet.
                refuse_link_for_root(path)?;
                options
                    .create_new(false)
                    .create(true)
                    .open(path)
                    .map(|_| ())
            }
            Err(error) => Err(error),
        }
    }

    fn is_root() -> bool {
        rustix::process::geteuid().is_root()
    }

    /// Opens a folder, and no link to one.
    fn open_folder(path: &Path) -> io::Result<File> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        Ok(openat(CWD, path, flags, Mode::empty())?.into())
    }

    /// What is at `path`, unless that is a link.
    fn no_link(path: &Path) -> io::Result<Option<Metadata>> {
        match fs::symlink_metadata(path) {
            Ok(found) => Ok((!found.is_symlink()).then_some(found)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// The file [`SERVER_LOCK`] of `site`, if it tells which account runs the
    /// server.
    fn server_lock(site: &Path) -> io::Result<Option<Metadata>> {
        let lock = no_link(&site.join(SERVER_LOCK))?;
        // A server that root started by mistake leaves other files in the folders
        // of the account, such as an empty lease with mode 0644, and the account
        // can give them this name. This keeps those from counting. It is no proof:
        // an account that is hostile while root serves can forge a lock, but that
        // server follows its links anyway.
        Ok(lock.filter(|lock| {
            lock.is_file()
                && can_be_lock(lock)
                && (lock.uid() != ROOT || lock.mode() & 0o777 == 0o600)
        }))
    }

    /// The lock stays empty. A second name can be a hard link that another account
    /// made to a file of root.
    fn can_be_lock(file: &Metadata) -> bool {
        file.len() == 0 && file.nlink() == 1
    }

    pub(super) fn close_lock_of_root(lock: &File) {
        let of_root = |found: Metadata| found.uid() == ROOT && can_be_lock(&found);
        if is_root() && lock.metadata().is_ok_and(of_root) {
            let _ = lock.set_permissions(Permissions::from_mode(0o600));
        }
    }

    /// The folder [`STORE`] of `site`, if it tells which account runs the server.
    fn store(site: &Path) -> io::Result<Option<Metadata>> {
        let path = site.join(STORE);
        let Some(store) = no_link(&path)? else {
            return Ok(None);
        };
        // Only root has to tell its own folders apart. Another account cannot look
        // into this one.
        if store.uid() != ROOT || !is_root() {
            return Ok(Some(store));
        }
        let folder = open_folder(&path)?;
        let store = folder.metadata()?;
        let lock = match statat(&folder, WRITER_LOCK, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(lock) => Some(lock),
            Err(Errno::NOENT) => None,
            Err(error) => return Err(error.into()),
        };
        let made_by_sakka = store.mode() & 0o777 == 0o700
            && lock.is_some_and(|lock| {
                lock.st_uid == ROOT
                    && FileType::from_raw_mode(lock.st_mode) == FileType::RegularFile
            });
        Ok((store.uid() != ROOT || made_by_sakka).then_some(store))
    }

    pub(super) fn server_account(site: &Path) -> io::Result<ServerAccount> {
        let folder = fs::metadata(site)?;
        let made_by_sakka = match server_lock(site)? {
            Some(lock) => Some(lock),
            None => store(site)?,
        };
        // An ACL that lets an account write shows in the bits of the group.
        let known = made_by_sakka.is_some() || folder.mode() & 0o022 == 0;
        let found = made_by_sakka.as_ref().unwrap_or(&folder);
        // `chown ACCOUNT FOLDER` leaves the group of root. The owner needs no
        // group to use the folder, so it gets the one with its own number.
        let group_of_root = found.uid() == folder.uid() && found.gid() == ROOT;
        Ok(ServerAccount {
            uid: found.uid(),
            gid: if group_of_root {
                found.uid()
            } else {
                found.gid()
            },
            known,
        })
    }

    /// The account a file made for `path` must belong to when root makes it:
    /// the one the server ran as, else the owner of the file at `target`, else
    /// the owner of the folder. `None` if all of them are root.
    fn site_account(path: &Path, target: &Path) -> io::Result<Option<Metadata>> {
        let site = folder(path);
        for found in [
            fs::symlink_metadata(site.join(STORE)),
            fs::symlink_metadata(target),
            fs::metadata(site),
        ] {
            match found {
                Ok(found) if found.uid() != ROOT && !found.is_symlink() => return Ok(Some(found)),
                Ok(_) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(None)
    }

    /// Gives a file that root made to the account of the site. Other accounts
    /// keep the files they make.
    fn give_to_site(file: &File, path: &Path, target: &Path) -> io::Result<()> {
        if file.metadata()?.uid() != ROOT {
            return Ok(());
        }
        match site_account(path, target)? {
            Some(account) => fchown(file, Some(account.uid()), Some(account.gid())),
            None => Ok(()),
        }
    }

    fn refuse_link_for_root(path: &Path) -> io::Result<()> {
        if site_account(path, path)?.is_none() {
            return Ok(());
        }
        // The owner of a new file is the account this process runs as.
        if tempfile::tempfile_in(folder(path))?.metadata()?.uid() != ROOT {
            return Ok(());
        }
        Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "it is a link. Run this command as the account that runs Sakka",
        ))
    }

    pub(super) fn restrict(path: &Path) -> io::Result<()> {
        let mode = match fs::metadata(path) {
            Ok(metadata) => metadata.permissions().mode(),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        if mode & 0o077 == 0 {
            return Ok(());
        }
        // The path and not an open file: closing any descriptor of a database
        // drops the locks SQLite holds on it in this process.
        fs::set_permissions(path, Permissions::from_mode(mode & 0o7700))
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests;
