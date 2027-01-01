//! Runs a command as the account the server runs as.
//!
//! Only their owner can open the databases, `.secrets.toml` and the lock files.
//! A command that root runs in the site of another account becomes that account
//! for good. The server can then open everything the command makes, and a link
//! or folder that the account put in the site gives it no rights of root.
//!
//! A command is refused where it would make files that the server cannot open:
//! one of root if nobody can tell which account runs the server, and one of
//! another account if it would make the database. Without a database at stake,
//! a command of another account is not refused. In a container it may be the
//! first one in a folder of someone else.
//!
//! `sakka serve` keeps the account that starts it. It decides which one the
//! server runs as.

use anyhow::{Context, Result, bail, ensure};
use nix::unistd::{self, Gid, Uid, User};
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::cli::Command;
use sakka_content::private_file::{ServerAccount, server_account};

/// Call this before anything in `project` is read, and while the process has
/// only one thread.
pub fn enter(project: &Path, command: &Command) -> Result<()> {
    #[cfg(feature = "serve")]
    if matches!(command, Command::Serve { .. }) {
        return Ok(());
    }
    let site = project.display();
    let server =
        server_account(project).with_context(|| format!("Failed to read the owner of {site}"))?;
    let owner = Uid::from_raw(server.uid);
    let caller = Uid::effective();
    if caller.is_root() && !owner.is_root() {
        let user = entry(owner)?;
        let name = name(owner, user.as_ref());
        run_as(&server, user.as_ref()).with_context(|| {
            format!(
                "Failed to run this command as {name}, the account of the site in {site}. \
                 If root runs the server there, start it once first. In an empty folder that \
                 start fails, but this command works after it. Otherwise run this command as \
                 {name}"
            )
        })?;
        if let Some(closed) = closed_folder(project) {
            bail!(
                "{name}, the account of the site in {site}, cannot enter {}. If the server runs \
                 in a container, run this command there. Otherwise let that account enter the \
                 folder.",
                closed.display()
            );
        }
        eprintln!("Running as {name}, the account of the site in {site}.");
        return Ok(());
    }
    let allowed = if caller.is_root() {
        server.known || makes_no_file(command)
    } else {
        owner == caller || !makes_database(project, command)
    };
    if allowed {
        return Ok(());
    }

    let first = matches!(command, Command::Init { .. });
    if !first {
        crate::commands::require_settings(project)?;
    }
    if server.known {
        let name = name(owner, entry(owner)?.as_ref());
        bail!("The site in {site} belongs to {name}. Run this command as that account.");
    }
    let action = if first {
        // There is no server to start yet.
        "Run this command as that account."
    } else {
        "Start the server once as that account first."
    };
    let action_of_root = if caller.is_root() {
        " If that is root, remove the write access of other accounts to the folder."
    } else {
        ""
    };
    bail!("Cannot tell which account runs Sakka in {site}. {action}{action_of_root}")
}

/// Whether this process was root and now runs as the account of the site. Its
/// terminal and the files it inherited are still those of root.
pub fn left_root() -> bool {
    LEFT_ROOT.load(Ordering::Relaxed)
}

static LEFT_ROOT: AtomicBool = AtomicBool::new(false);

/// The first folder on the way into `project` that this process cannot enter.
fn closed_folder(project: &Path) -> Option<&Path> {
    let folders: Vec<_> = project.ancestors().collect();
    folders.into_iter().rev().find(|folder| {
        // To look up a name in a folder, the process has to enter it.
        std::fs::metadata(folder.join("."))
            .is_err_and(|error| error.kind() == ErrorKind::PermissionDenied)
    })
}

/// On PostgreSQL these work in any folder.
fn makes_no_file(command: &Command) -> bool {
    #[cfg(feature = "serve")]
    if cfg!(feature = "postgres") {
        return matches!(
            command,
            Command::PasswordAudit | Command::Setup { action: None } | Command::BaitaiKey { .. }
        );
    }
    let _ = command;
    false
}

fn makes_database(project: &Path, command: &Command) -> bool {
    #[cfg(not(feature = "serve"))]
    let _ = project;
    match command {
        Command::Init { .. }
        | Command::New { .. }
        | Command::Build { .. }
        | Command::Theme { .. }
        | Command::Token { .. }
        | Command::SetupToken { .. } => false,
        #[cfg(feature = "serve")]
        Command::Serve { .. }
        | Command::ResetPassword { .. }
        | Command::PasswordAudit
        | Command::Operator { .. }
        | Command::Setup { .. }
        | Command::BaitaiKey { .. } => sakka_db::database_files::content_is_missing(project),
    }
}

/// The entry of `account` in the user database. Many containers have none.
fn entry(account: Uid) -> Result<Option<User>> {
    use nix::errno::Errno;
    match User::from_uid(account) {
        Ok(user) => Ok(user),
        // Without a user database, some systems answer with one of these.
        Err(Errno::ENOENT | Errno::ESRCH) => Ok(None),
        Err(error) => Err(error).context("Failed to read the user database"),
    }
}

fn name(account: Uid, user: Option<&User>) -> String {
    match user {
        Some(user) => user.name.clone(),
        None => format!("user ID {account}"),
    }
}

/// Makes this process run as `account` with nothing left of root. After an
/// error it can have lost some rights of root, so it must end.
fn run_as(account: &ServerAccount, user: Option<&User>) -> Result<()> {
    let uid = Uid::from_raw(account.uid);
    let (gid, groups) = match user {
        Some(user) => (user.gid, groups_of(user)?),
        None => {
            let gid = Gid::from_raw(account.gid);
            (gid, vec![gid])
        }
    };
    set_groups(&groups)?;
    unistd::setgid(gid).context("Cannot change the group")?;
    unistd::setuid(uid).context("Cannot change the account")?;

    let root = (Uid::from_raw(0), Gid::from_raw(0));
    ensure!(
        (Uid::current(), Uid::effective()) == (uid, uid)
            && (Gid::current(), Gid::effective()) == (gid, gid)
            && unistd::setuid(root.0).is_err()
            && (gid == root.1 || unistd::setgid(root.1).is_err()),
        "The system still lets this process act as root"
    );
    LEFT_ROOT.store(true, Ordering::Relaxed);
    set_environment(environment(user, std::env::vars_os()));
    Ok(())
}

#[cfg(not(target_vendor = "apple"))]
fn groups_of(user: &User) -> Result<Vec<Gid>> {
    let name = std::ffi::CString::new(user.name.as_str())?;
    unistd::getgrouplist(&name, user.gid).context("Failed to read the groups of the account")
}

#[cfg(not(target_vendor = "apple"))]
fn set_groups(groups: &[Gid]) -> Result<()> {
    unistd::setgroups(groups).context("Cannot change the groups")?;
    let left = unistd::getgroups().context("Cannot read the groups")?;
    ensure!(
        left.iter().all(|group| groups.contains(group)),
        "The system kept groups of root"
    );
    Ok(())
}

/// nix has no function for the groups of a process on these systems.
#[cfg(target_vendor = "apple")]
fn groups_of(_: &User) -> Result<Vec<Gid>> {
    bail!("Not supported on this system")
}

#[cfg(target_vendor = "apple")]
fn set_groups(_: &[Gid]) -> Result<()> {
    bail!("Not supported on this system")
}

/// The variables that name the folder for temporary files.
const TEMPORARY: [&str; 4] = ["TMPDIR", "TMP", "TEMP", "TEMPDIR"];

/// The variables to change or to remove so that libraries look for the files of
/// the account, and not for those of root, which they cannot open. A folder for
/// temporary files stays if the account can write to it: in a container it can be
/// the only one.
fn environment(
    user: Option<&User>,
    present: impl Iterator<Item = (OsString, OsString)>,
) -> Vec<(OsString, Option<OsString>)> {
    let home = user.map(|user| user.dir.clone().into_os_string());
    let name = user.map(|user| OsString::from(&user.name));
    [
        ("HOME".into(), home),
        ("USER".into(), name.clone()),
        ("LOGNAME".into(), name),
    ]
    .into_iter()
    .chain(
        present
            .filter(|(name, value)| {
                name.as_encoded_bytes().starts_with(b"XDG_")
                    || TEMPORARY.iter().any(|temporary| name == temporary)
                        && tempfile::tempfile_in(value).is_err()
            })
            .map(|(name, _)| (name, None)),
    )
    .collect()
}

#[allow(unsafe_code, reason = "changes the environment of the process")]
fn set_environment(changes: Vec<(OsString, Option<OsString>)>) {
    for (name, value) in changes {
        // SAFETY: `enter` runs before the process starts another thread, so
        // nothing reads the environment at the same time.
        unsafe {
            match value {
                Some(value) => std::env::set_var(name, value),
                None => std::env::remove_var(name),
            }
        }
    }
}

#[cfg(all(test, feature = "serve"))]
mod tests {
    use super::*;
    use clap::Parser;
    use std::os::unix::fs::PermissionsExt;

    /// On PostgreSQL some commands make no file, and they worked from any folder.
    /// Checks nothing unless root runs it, because only root is refused there.
    #[test]
    fn root_is_refused_only_for_commands_that_make_a_file() {
        if !Uid::effective().is_root() {
            return;
        }
        let folder = tempfile::tempdir().unwrap();
        let everyone = std::fs::Permissions::from_mode(0o777);
        std::fs::set_permissions(folder.path(), everyone).unwrap();
        let sqlite = cfg!(feature = "sqlite");
        for (command, makes_a_file) in [
            ("setup", sqlite),
            ("password-audit", sqlite),
            ("baitai-key list", sqlite),
            ("setup totp nobody", true),
            ("operator list", true),
            ("reset-password nobody", true),
        ] {
            let args = ["sakka"].into_iter().chain(command.split(' '));
            let parsed = crate::cli::Cli::try_parse_from(args).unwrap();
            let refused = enter(folder.path(), &parsed.command).is_err();
            assert_eq!(refused, makes_a_file, "{command}");
        }
    }

    #[test]
    fn nothing_of_root_stays_in_the_environment() {
        let folder = tempfile::tempdir().unwrap();
        let writable = folder.path().to_str().unwrap();
        let missing = folder.path().join("missing");
        let missing = missing.to_str().unwrap();
        let present = [
            ("PATH", missing),
            ("HOME", missing),
            ("XDG_CACHE_HOME", writable),
            ("XDG_RUNTIME_DIR", writable),
            ("TMPDIR", missing),
            ("TMP", writable),
            ("TEMP", missing),
            ("TEMPDIR", missing),
        ];
        let removed = [
            "XDG_CACHE_HOME",
            "XDG_RUNTIME_DIR",
            "TMPDIR",
            "TEMP",
            "TEMPDIR",
        ];
        let changes = |user| {
            let present = present.map(|(name, value)| (name.into(), value.into()));
            environment(user, present.into_iter())
                .into_iter()
                .map(|(name, value)| {
                    let text = |text: OsString| text.into_string().unwrap();
                    (text(name), value.map(text))
                })
                .collect::<Vec<_>>()
        };
        let expected = |home: Option<&str>, name: Option<&str>| {
            [("HOME", home), ("USER", name), ("LOGNAME", name)]
                .into_iter()
                .chain(removed.map(|name| (name, None)))
                .map(|(name, value)| (name.to_owned(), value.map(str::to_owned)))
                .collect::<Vec<_>>()
        };

        assert_eq!(changes(None), expected(None, None));

        // Every system has an entry for the account with this number.
        let user = User::from_uid(Uid::from_raw(0)).unwrap().unwrap();
        let home = user.dir.to_str().unwrap();
        assert_eq!(changes(Some(&user)), expected(Some(home), Some(&user.name)));
    }
}
