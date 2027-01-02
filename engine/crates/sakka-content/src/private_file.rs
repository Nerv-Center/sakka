//! Files that only the account Sakka runs as may open: `.secrets.toml`, the
//! databases, and the locks `.sakka-maintenance.lock` and
//! `.sakka-mutations/writer.lock`. Others can read `sakka.toml`, which is written
//! here too.
//!
//! On Unix a new one has mode 0600 and belongs to the account that makes it. On
//! Windows a file keeps the permissions of its folder.
//!
//! Root makes, replaces and closes none of these files through a link that
//! another account made. That account could point it at any file of the system,
//! and at any time. Only a database that exists is still opened through one.

use anyhow::Result;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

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
/// it was readable cannot read `bytes` through it. Root gives it the owner of
/// the old one. A link stays a link, and the file it names is replaced.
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

/// The cause of the error when root does not follow a link.
#[derive(Debug)]
pub struct RefusedLink;

impl std::fmt::Display for RefusedLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "it is a link that another account made, so root does not follow it. \
             Make the link again as root",
        )
    }
}

impl std::error::Error for RefusedLink {}

/// Opens the file at `path` for [`overwrite`] and keeps what is in it. Makes an
/// empty one, which other accounts can read, if there is none. An error for root
/// if `path` is a link that another account made.
pub fn open_to_overwrite(path: &Path) -> io::Result<File> {
    #[cfg(unix)]
    {
        unix::open_to_overwrite(path)
    }
    #[cfg(not(unix))]
    {
        File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
    }
}

/// Replaces what is in `file`. It keeps its owner and its mode, and it can be a
/// mount of its own. A pipe or a device has no length, and Unix refuses to set one.
pub fn overwrite(file: &mut File, bytes: &[u8]) -> io::Result<()> {
    if file.metadata()?.is_file() {
        file.set_len(0)?;
    }
    file.write_all(bytes)
}

/// The file that `path` names, which may not exist yet. If `path` is a link,
/// that is the end of its links, and an error for root if another account made
/// one of them. A link in the place of a folder in the path is not checked.
pub fn follow_links(path: &Path) -> io::Result<PathBuf> {
    #[cfg(unix)]
    {
        unix::follow_links(path)
    }
    #[cfg(not(unix))]
    {
        path.canonicalize()
    }
}

/// Makes an empty file at `path`, unless there is one, for a library that
/// cannot be told which mode to use. Does nothing on Windows.
///
/// A link to a file that exists is left to the caller, whoever made it: a server
/// that runs as root has to start with the database it always had.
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

/// Opens the file at `path` for reading and writing, and makes an empty one if
/// there is none. On Unix neither the file nor the folder it is in may be a link.
pub fn open(path: &Path) -> io::Result<File> {
    #[cfg(unix)]
    {
        unix::open(path)
    }
    #[cfg(not(unix))]
    {
        File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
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
/// Windows or when the file is missing. An error for root if `path` is a link
/// that another account made.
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
    use super::{RefusedLink, SERVER_LOCK, STORE, ServerAccount, WRITER_LOCK};
    use anyhow::{Context, Result};
    use rustix::fs::{AtFlags, CWD, FileType, Mode, OFlags, openat, statat};
    use rustix::io::Errno;
    use std::fs::{self, File, Metadata, OpenOptions, Permissions};
    use std::io::{self, ErrorKind, Write};
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, fchown};
    use std::path::{Path, PathBuf};

    const ROOT: u32 = 0;
    /// As many as Linux follows before it gives up.
    const MAX_LINKS: usize = 40;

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
            let target = follow_links(path)?;
            let mut prefix = target.file_name().unwrap_or_default().to_owned();
            prefix.push(".");
            let mut file = tempfile::Builder::new()
                .prefix(&prefix)
                .permissions(Permissions::from_mode(0o600))
                .tempfile_in(folder(&target))?;
            file.write_all(bytes)?;
            keep_owner(file.as_file(), &target)?;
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
        if path.try_exists()? {
            return Ok(());
        }
        let mut options = OpenOptions::new();
        options.write(true).mode(0o600).create_new(true);
        match options.open(follow_links(path)?) {
            Ok(_) => Ok(()),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
            Err(error) => Err(error),
        }
    }

    pub(super) fn open_to_overwrite(path: &Path) -> io::Result<File> {
        // A link that takes the place of the file after this is not followed.
        let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        Ok(openat(CWD, &follow_links(path)?, flags, Mode::from_raw_mode(0o666))?.into())
    }

    fn is_root() -> bool {
        rustix::process::geteuid().is_root()
    }

    pub(super) fn follow_links(path: &Path) -> io::Result<PathBuf> {
        let mut target = path.to_owned();
        for _ in 0..MAX_LINKS {
            if !is_link(&target)? {
                return Ok(target);
            }
            target = folder(&target).join(read_link(&target)?);
        }
        Err(Errno::LOOP.into())
    }

    /// Where the link at `path` points. An error for root if another account
    /// made it.
    fn read_link(path: &Path) -> io::Result<PathBuf> {
        if !is_root() {
            return fs::read_link(path);
        }
        // Another link can take its place between two calls that name it. Linux
        // can open the link itself, for its owner and its target to be of one.
        #[cfg(target_os = "linux")]
        let (owner, target) = {
            use std::os::unix::ffi::OsStringExt;
            let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            let link = File::from(openat(CWD, path, flags, Mode::empty())?);
            let target = rustix::fs::readlinkat(&link, "", Vec::<u8>::new())?;
            let target = std::ffi::OsString::from_vec(target.into_bytes());
            (link.metadata()?.uid(), target)
        };
        #[cfg(not(target_os = "linux"))]
        let (owner, target) = (
            fs::symlink_metadata(path)?.uid(),
            fs::read_link(path)?.into_os_string(),
        );
        if owner != ROOT {
            return Err(refused_link());
        }
        Ok(target.into())
    }

    fn refused_link() -> io::Error {
        io::Error::new(ErrorKind::PermissionDenied, RefusedLink)
    }

    /// Opens a folder, and no link to one.
    fn open_folder(path: &Path) -> io::Result<File> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        Ok(openat(CWD, path, flags, Mode::empty())?.into())
    }

    pub(super) fn open(path: &Path) -> io::Result<File> {
        let name = path.file_name().ok_or(ErrorKind::InvalidInput)?;
        // Another account can replace the folder with a link at any time. What is
        // made through the open folder stays in it.
        let folder = open_folder(folder(path))?;
        let flags = OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        Ok(openat(&folder, name, flags, Mode::RUSR | Mode::WUSR)?.into())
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

    /// Gives `file` the owner of the one at `old`, which it will replace, if this
    /// process is root. Root keeps it where it cannot do that.
    pub(super) fn keep_owner(file: &File, old: &Path) -> io::Result<()> {
        if !is_root() {
            return Ok(());
        }
        let old = match fs::symlink_metadata(old) {
            Ok(old) => old,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        let new = file.metadata()?;
        if (new.uid(), new.gid()) == (old.uid(), old.gid()) {
            return Ok(());
        }
        match fchown(file, Some(old.uid()), Some(old.gid())) {
            Err(error) if cannot_change_owners(&error) => Ok(()),
            kept => kept,
        }
    }

    /// Whether root gets `error` where it cannot give a file away: in a container
    /// that takes the right from it or does not have the account, and on a file
    /// system that stores no owners.
    pub(super) fn cannot_change_owners(error: &io::Error) -> bool {
        matches!(
            error.kind(),
            ErrorKind::PermissionDenied | ErrorKind::InvalidInput | ErrorKind::Unsupported
        )
    }

    pub(super) fn restrict(path: &Path) -> io::Result<()> {
        let path = &follow_links(path)?;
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
