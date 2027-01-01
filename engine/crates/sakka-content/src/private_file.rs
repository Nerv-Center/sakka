//! Files that only the account Sakka runs as may open: `.secrets.toml` and
//! the databases.
//!
//! On Unix they have mode 0600. A command that runs as root gives the files it
//! makes to the account that owns the site, so that the server can still open
//! them. On Windows a file keeps the permissions of its folder.

use anyhow::Result;
use std::io;
use std::path::Path;

/// The folder in a site that belongs to the account the server runs as. Sakka
/// makes it at the first start or command.
pub const STORE: &str = ".sakka-mutations";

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
    use super::STORE;
    use anyhow::{Context, Result};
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
