//! Which account a command runs as, and the commands that are refused because
//! the server could not open what they make. Only root can run a program as
//! another account, so these tests check nothing when another account runs them.
//! They need `setpriv`, `unshare` and `id`.

use super::private_files::{OTHER, as_account, start, through, with_usual_mask};
use super::stderr;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::{self, Permissions};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::{MetadataExt, PermissionsExt, chown, lchown, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(super) const ROOT: u32 = 0;
/// An account that is neither root nor `OTHER`. Unlike `OTHER`, it is not in the
/// user database, as is usual in a container.
const THIRD: u32 = 65533;

const DATABASE_COMMANDS: [&str; 6] = [
    "setup",
    "setup totp nobody",
    "operator list",
    "baitai-key list",
    "password-audit",
    "reset-password nobody",
];
const FILE_COMMANDS: [&str; 5] = [
    "new space notes",
    "build",
    "theme migrate",
    "token generate",
    "setup-token generate",
];

/// A site without a database, or `None` unless root runs the test.
pub(super) fn site(owner: u32, mode: u32) -> Option<tempfile::TempDir> {
    let site = tempfile::tempdir().unwrap();
    if fs::metadata(site.path()).unwrap().uid() != ROOT {
        return None;
    }
    let settings = site.path().join("sakka.toml");
    fs::write(
        &settings,
        "title = \"Test\"\nbase_url = \"\"\n[server]\ndev_mode = true\n",
    )
    .unwrap();
    fs::set_permissions(&settings, Permissions::from_mode(0o666)).unwrap();
    chown(&settings, Some(owner), Some(owner)).unwrap();
    fs::set_permissions(site.path(), Permissions::from_mode(mode)).unwrap();
    chown(site.path(), Some(owner), Some(owner)).unwrap();
    Some(site)
}

fn run_as(account: u32, site: &Path, args: &str) -> Command {
    match account {
        ROOT => with_usual_mask(site, args),
        account => as_account(account, site, args),
    }
}

/// Runs `sakka` as root with the rights that `options` of `setpriv` leave.
fn as_limited_root(options: &str, site: &Path, args: &str) -> Command {
    let wrapper: Vec<_> = ["setpriv"].into_iter().chain(options.split(' ')).collect();
    through(&wrapper, &with_usual_mask(site, args))
}

/// As in a container that drops every right.
const NO_RIGHTS: &str = "--bounding-set=-all --inh-caps=-all";

/// Makes the builds of `site` run `command` once the pages are made.
pub(super) fn add_hook(site: &Path, command: &str) {
    let settings = site.join("sakka.toml");
    let text = fs::read_to_string(&settings).unwrap();
    let (text, _) = text.split_once("\n[hooks]").unwrap_or((&text, ""));
    fs::write(
        &settings,
        format!("{text}\n[hooks]\npost_build = ['''{command}''']\n"),
    )
    .unwrap();
}

/// How a message names `account`.
fn name(account: u32) -> String {
    let id = Command::new("id")
        .args(["-nu", &account.to_string()])
        .output()
        .unwrap();
    if id.status.success() {
        String::from_utf8(id.stdout).unwrap().trim().to_owned()
    } else {
        format!("user ID {account}")
    }
}

fn names(folder: &Path) -> BTreeSet<OsString> {
    let entries = fs::read_dir(folder).unwrap();
    entries.map(|entry| entry.unwrap().file_name()).collect()
}

/// What a command prints that must fail and make nothing.
fn refusal(account: u32, site: &Path, args: &str) -> String {
    refused(run_as(account, site, args), site, args)
}

fn refused(mut command: Command, site: &Path, args: &str) -> String {
    let before = names(site);
    let output = command.output().unwrap();
    let printed = stderr(&output);
    assert_eq!(names(site), before, "{args}: {printed}");
    assert!(!output.status.success(), "{args}: {printed}");
    assert!(
        printed.contains(site.to_str().unwrap()),
        "{args}: {printed}"
    );
    printed
}

pub(super) fn succeeds(account: u32, site: &Path, args: &str) {
    let output = run_as(account, site, args).output().unwrap();
    assert!(
        output.status.success(),
        "{args} as {account}: {}",
        stderr(&output)
    );
}

/// Starts and stops the server, and returns its log.
fn serves_as(account: u32, site: &Path) -> String {
    let logs = tempfile::tempdir().unwrap();
    let log = logs.path().join("log");
    start(run_as(account, site, "serve --port 0"), &log).stop();
    fs::read_to_string(log).unwrap()
}

#[test]
fn an_account_makes_no_database_for_the_server_of_another() {
    for command in DATABASE_COMMANDS {
        let Some(site) = site(OTHER, 0o777) else {
            return;
        };
        let printed = refusal(THIRD, site.path(), command);
        assert!(
            printed.contains("Cannot tell which account runs Sakka")
                && printed.contains("Start the server once as that account first.")
                && !printed.contains("Run this command"),
            "{command}: {printed}"
        );

        let store = site.path().join(".sakka-mutations");
        fs::create_dir(&store).unwrap();
        for owner in [OTHER, ROOT] {
            chown(&store, Some(owner), Some(owner)).unwrap();
            let name = name(owner);
            let printed = refusal(THIRD, site.path(), command);
            assert!(
                printed.contains(&format!(
                    "belongs to {name}. Run this command as that account."
                )),
                "{command}: {printed}"
            );
        }
    }
}

#[test]
fn root_makes_nothing_where_any_account_may_run_the_server() {
    let commands = DATABASE_COMMANDS.into_iter().chain(FILE_COMMANDS);
    for command in commands.chain(["init --name Test"]) {
        let Some(site) = site(ROOT, 0o777) else {
            return;
        };
        let printed = refusal(ROOT, site.path(), command);
        assert!(
            printed.contains("Cannot tell which account runs Sakka"),
            "{command}: {printed}"
        );
        // A folder without a site has no server to start, and neither has a build
        // job that only makes the pages.
        let start = "Start the server once as that account first.";
        assert_eq!(printed.contains(start), !command.starts_with("init"));
        let close = "If that is root, remove the write access of other accounts to the folder";
        assert!(printed.contains(close), "{command}: {printed}");
    }
    for mode in [0o775, 0o757] {
        let site = site(ROOT, mode).unwrap();
        refusal(ROOT, site.path(), "token generate");
    }
}

#[test]
fn a_refused_command_outside_a_project_folder_says_so() {
    let Some(site) = site(ROOT, 0o777) else {
        return;
    };
    fs::remove_file(site.path().join("sakka.toml")).unwrap();
    for account in [ROOT, THIRD] {
        let printed = refusal(account, site.path(), "operator list");
        assert!(printed.contains("sakka.toml not found"), "{printed}");
    }
}

/// What a refusal says to do.
#[test]
fn commands_work_once_the_server_ran() {
    for account in [OTHER, ROOT] {
        let Some(site) = site(ROOT, 0o777) else {
            return;
        };
        serves_as(account, site.path());
        for command in ["operator list", "baitai-key list", "token generate"] {
            succeeds(account, site.path(), command);
            succeeds(ROOT, site.path(), command);
        }
        serves_as(account, site.path());
    }
}

/// What a container does with a mounted folder.
#[test]
fn commands_work_once_the_account_of_the_server_ran_one() {
    for first in ["init --name Test", "token generate"] {
        for owner in [ROOT, THIRD] {
            let Some(site) = site(owner, 0o777) else {
                return;
            };
            if first.starts_with("init") {
                fs::remove_file(site.path().join("sakka.toml")).unwrap();
            }
            succeeds(OTHER, site.path(), first);
            // The settings that `init` writes do not let a server start without one.
            succeeds(OTHER, site.path(), "token generate");
            succeeds(OTHER, site.path(), "operator list");
            succeeds(ROOT, site.path(), "operator list");
            serves_as(OTHER, site.path());
        }
    }
}

/// An earlier version made the database before there was a `.sakka-mutations`
/// or a lock of the server.
#[test]
fn an_account_opens_the_database_it_has() {
    let Some(site) = site(ROOT, 0o777) else {
        return;
    };
    serves_as(OTHER, site.path());
    fs::remove_dir_all(site.path().join(".sakka-mutations")).unwrap();
    fs::remove_file(site.path().join(".sakka-maintenance.lock")).unwrap();

    let printed = refusal(ROOT, site.path(), "operator list");
    assert!(
        printed.contains("Start the server once as that account first."),
        "{printed}"
    );
    succeeds(OTHER, site.path(), "operator list");
}

/// The account of the site can point a link at any file. A site that root has
/// always served this way still has to start after an upgrade.
#[test]
fn the_server_of_root_opens_a_linked_database() {
    let Some(site) = site(OTHER, 0o755) else {
        return;
    };
    serves_as(OTHER, site.path());
    let disk = tempfile::tempdir().unwrap();
    chown(disk.path(), Some(OTHER), Some(OTHER)).unwrap();
    for name in names(site.path()) {
        if name.to_str().unwrap().contains(".sqlite") {
            fs::rename(site.path().join(&name), disk.path().join(&name)).unwrap();
        }
    }
    for name in ["sakka.sqlite", "firewall.sqlite"] {
        let link = site.path().join(name);
        symlink(disk.path().join(name), &link).unwrap();
        lchown(&link, Some(OTHER), Some(OTHER)).unwrap();
    }
    succeeds(ROOT, site.path(), "operator list");

    let log = serves_as(ROOT, site.path());
    assert!(log.contains("Make the link again as root"), "{log}");
    // Neither would end the warning.
    for advice in ["Give the file", "Run Sakka as"] {
        assert!(!log.contains(advice), "{log}");
    }

    // A link that root made is safe to follow.
    for name in ["sakka.sqlite", "firewall.sqlite"] {
        lchown(site.path().join(name), Some(ROOT), Some(ROOT)).unwrap();
        fs::set_permissions(disk.path().join(name), Permissions::from_mode(0o644)).unwrap();
    }
    succeeds(ROOT, site.path(), "operator list");
    let log = serves_as(ROOT, site.path());
    assert!(!log.contains("Other accounts may be able"), "{log}");
    for name in ["sakka.sqlite", "firewall.sqlite"] {
        let mode = fs::metadata(disk.path().join(name)).unwrap().mode();
        assert_eq!(mode & 0o777, 0o600, "{name}");
    }
}

#[test]
fn root_runs_commands_in_a_folder_only_root_can_write_to() {
    let Some(site) = site(ROOT, 0o755) else {
        return;
    };
    succeeds(ROOT, site.path(), "token generate");
    succeeds(ROOT, site.path(), "operator list");
    serves_as(ROOT, site.path());
}

/// The owner and group of each file and folder in `folder`.
fn owners(folder: &Path) -> Vec<(PathBuf, u32, u32)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let metadata = fs::symlink_metadata(&path).unwrap();
        if metadata.is_dir() {
            found.extend(owners(&path));
        }
        found.push((path, metadata.uid(), metadata.gid()));
    }
    found
}

#[test]
fn root_runs_commands_as_the_account_of_the_site() {
    for account in [OTHER, THIRD] {
        let Some(site) = site(account, 0o755) else {
            return;
        };
        fs::remove_file(site.path().join("sakka.toml")).unwrap();
        let running = format!("Running as {},", name(account));
        for command in [
            "init --name Test",
            "token generate",
            "new space notes",
            "new category notes/daily",
            "new post notes/daily First",
            "theme migrate",
            "build",
            "setup totp nobody",
            "operator list",
        ] {
            let output = run_as(ROOT, site.path(), command).output().unwrap();
            let printed = stderr(&output);
            assert!(printed.contains(&running), "{command}: {printed}");
            let result = String::from_utf8_lossy(&output.stdout);
            assert!(!result.contains("Running as"), "{command}: {result}");
            if command.starts_with("setup") {
                // The answer comes from the database, which this made.
                assert!(printed.contains("'nobody' not found"), "{printed}");
            } else {
                assert!(output.status.success(), "{command}: {printed}");
            }
        }

        let generations = site.path().join("public/.sakka-public/generations");
        let of_root = names(&generations);
        assert_eq!(of_root.len(), 1);
        for _ in 0..2 {
            let log = serves_as(account, site.path());
            assert!(!log.contains("Build failed"), "{log}");
        }
        // The server can remove what the command published.
        assert!(names(&generations).is_disjoint(&of_root));
        for (path, owner, group) in owners(site.path()) {
            assert!(
                owner == account && group != ROOT,
                "{}: {owner}:{group}",
                path.display()
            );
        }
    }
}

/// The account can put a link to any file in the place of its own.
#[test]
fn a_command_of_root_reads_nothing_that_only_root_or_its_groups_can_read() {
    let system = tempfile::tempdir().unwrap();
    fs::set_permissions(system.path(), Permissions::from_mode(0o755)).unwrap();
    let secret = system.path().join("secret");
    let content = "title = \"Root\"\nbase_url = \"\"\n";
    fs::write(&secret, content).unwrap();
    fs::set_permissions(&secret, Permissions::from_mode(0o640)).unwrap();
    for account in [OTHER, THIRD] {
        // `chown ACCOUNT FOLDER` leaves the group of root.
        for group in [account, ROOT] {
            let Some(site) = site(account, 0o755) else {
                return;
            };
            chown(&secret, Some(ROOT), Some(ROOT)).unwrap();
            chown(site.path(), None, Some(group)).unwrap();
            let settings = site.path().join("sakka.toml");
            fs::remove_file(&settings).unwrap();
            symlink(&secret, &settings).unwrap();
            lchown(&settings, Some(account), Some(account)).unwrap();

            let output = as_limited_root("--groups=0", site.path(), "token generate")
                .output()
                .unwrap();

            let printed = stderr(&output);
            assert!(!output.status.success(), "{account}:{group}: {printed}");
            assert!(printed.contains("Permission denied"), "{printed}");
            assert!(!site.path().join(".secrets.toml").exists());
            assert_eq!(fs::read_to_string(&secret).unwrap(), content);
        }
    }
}

#[test]
fn a_command_of_root_deletes_nothing_behind_a_link_to_a_folder_of_root() {
    for account in [OTHER, THIRD] {
        let Some(site) = site(account, 0o755) else {
            return;
        };
        let system = tempfile::tempdir().unwrap();
        fs::set_permissions(system.path(), Permissions::from_mode(0o755)).unwrap();
        fs::write(system.path().join("passwd"), "system").unwrap();
        let themes = site.path().join("themes");
        fs::create_dir(&themes).unwrap();
        chown(&themes, Some(account), Some(account)).unwrap();
        let theme = themes.join("vanilla-base");
        symlink(system.path(), &theme).unwrap();
        lchown(&theme, Some(account), Some(account)).unwrap();
        fs::remove_file(site.path().join("sakka.toml")).unwrap();

        run_as(ROOT, site.path(), "init --name Test")
            .output()
            .unwrap();

        assert_eq!(names(system.path()), BTreeSet::from(["passwd".into()]));
    }
}

/// As in a container without the right to change accounts.
#[test]
fn a_command_of_root_stops_if_it_cannot_run_as_the_account_of_the_site() {
    for account in [OTHER, THIRD] {
        for command in ["init --name Test", "token generate", "operator list"] {
            let Some(site) = site(account, 0o777) else {
                return;
            };
            let limited = as_limited_root(NO_RIGHTS, site.path(), command);
            let printed = refused(limited, site.path(), command);
            let expected = format!("Failed to run this command as {}", name(account));
            assert!(printed.contains(&expected), "{command}: {printed}");
            let action = "If root runs the server there, start it once first";
            assert!(printed.contains(action), "{command}: {printed}");
        }
    }
}

/// What the error says to do, in the empty folder of a new container. There is
/// no site to serve yet, but the start tells that the server is root's.
#[test]
fn root_that_cannot_change_accounts_runs_commands_after_it_started_the_server() {
    let Some(site) = site(OTHER, 0o777) else {
        return;
    };
    fs::remove_file(site.path().join("sakka.toml")).unwrap();
    let run = |args| as_limited_root(NO_RIGHTS, site.path(), args);
    assert!(!run("serve --port 0").output().unwrap().status.success());

    for command in ["init --name Test", "token generate", "operator list"] {
        let output = run(command).output().unwrap();
        let printed = stderr(&output);
        assert!(output.status.success(), "{command}: {printed}");
        assert!(!printed.contains("Running as"), "{command}: {printed}");
    }
    let logs = tempfile::tempdir().unwrap();
    start(run("serve --port 0"), &logs.path().join("log")).stop();
}

/// With this setting, a process of root keeps its rights when it changes its
/// account.
#[test]
fn a_command_of_root_stops_if_the_system_keeps_its_rights() {
    for account in [OTHER, THIRD] {
        let Some(site) = site(account, 0o755) else {
            return;
        };
        let options = "--securebits=+no_setuid_fixup";
        let command = as_limited_root(options, site.path(), "token generate");
        let printed = refused(command, site.path(), "token generate");
        assert!(
            printed.contains("still lets this process act as root"),
            "{printed}"
        );
    }
}

/// Root may have put the site below its home, for a container that mounts it.
#[test]
fn a_command_of_root_names_the_folder_that_the_account_cannot_enter() {
    for account in [OTHER, THIRD] {
        for command in ["init --name Test", "token generate", "operator list"] {
            let Some(site) = site(account, 0o755) else {
                return;
            };
            let closed = tempfile::tempdir().unwrap();
            fs::set_permissions(closed.path(), Permissions::from_mode(0o700)).unwrap();
            let inside = closed.path().join("site");
            fs::rename(site.path(), &inside).unwrap();

            let printed = refusal(ROOT, &inside, command);

            let expected = format!(
                "{}, the account of the site in {}, cannot enter {}.",
                name(account),
                inside.display(),
                closed.path().display()
            );
            assert!(printed.contains(&expected), "{command}: {printed}");
        }
    }
}

/// The command sees a user database that has only the account, with an additional
/// group. Most containers do not let root do that, so this checks nothing there.
#[test]
fn a_command_of_root_keeps_the_additional_groups_of_the_account() {
    const GROUP: u32 = 64242;
    let Some(site) = site(OTHER, 0o755) else {
        return;
    };
    let mut own_mounts = Command::new("unshare");
    own_mounts.args(["--mount", "true"]).stderr(Stdio::null());
    if !own_mounts.status().unwrap().success() {
        return;
    }
    let shared = tempfile::tempdir().unwrap();
    fs::set_permissions(shared.path(), Permissions::from_mode(0o750)).unwrap();
    chown(shared.path(), Some(ROOT), Some(GROUP)).unwrap();
    let inside = shared.path().join("site");
    fs::rename(site.path(), &inside).unwrap();

    let database = tempfile::tempdir().unwrap();
    let users = format!("sakka-test:x:{OTHER}:{OTHER}::/:/bin/sh\n");
    fs::write(database.path().join("passwd"), users).unwrap();
    let mount = "mount --bind \"$0/passwd\" /etc/passwd && mount --bind \"$0/group\" /etc/group \
                 && exec \"$@\"";
    let folder = database.path().to_str().unwrap();
    let wrapper = ["unshare", "--mount", "sh", "-c", mount, folder];
    for (members, enters) in [("", false), ("sakka-test", true)] {
        let groups = format!("sakka-test:x:{GROUP}:{members}\n");
        fs::write(database.path().join("group"), groups).unwrap();
        let sakka = with_usual_mask(&inside, "token generate");
        let output = through(&wrapper, &sakka).output().unwrap();

        let printed = stderr(&output);
        let expected = if enters {
            "Running as sakka-test,"
        } else {
            "cannot enter"
        };
        assert!(printed.contains(expected), "{printed}");
        assert_eq!(output.status.success(), enters, "{printed}");
        assert_eq!(inside.join(".secrets.toml").exists(), enters);
    }
}

/// The settings can belong to root so that the server cannot change them. A
/// token is shown only once, after both files are written.
#[test]
fn a_command_that_cannot_write_the_settings_changes_no_secret() {
    let Some(site) = site(OTHER, 0o755) else {
        return;
    };
    let settings = site.path().join("sakka.toml");
    let secrets = site.path().join(".secrets.toml");
    succeeds(OTHER, site.path(), "token generate");
    let old = fs::read_to_string(&secrets).unwrap();
    chown(&settings, Some(ROOT), Some(ROOT)).unwrap();
    fs::set_permissions(&settings, Permissions::from_mode(0o644)).unwrap();
    for account in [ROOT, OTHER] {
        for command in ["token generate", "token remove", "setup-token generate"] {
            let printed = refusal(account, site.path(), command);
            assert!(printed.contains("sakka.toml"), "{command}: {printed}");
            let now = fs::read_to_string(&secrets).unwrap();
            assert_eq!(now, old, "{command} as {account}");
        }
    }
}

/// Root can have a temporary folder of its own, such as `/tmp/user/0`.
#[test]
fn a_command_of_root_uses_a_temporary_folder_only_if_the_account_can_write_to_it() {
    let Some(site) = site(OTHER, 0o755) else {
        return;
    };
    fs::remove_file(site.path().join("sakka.toml")).unwrap();
    succeeds(ROOT, site.path(), "init --name Test");
    add_hook(
        site.path(),
        "printenv TMPDIR > tmpdir || echo none > tmpdir",
    );
    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path().to_str().unwrap();
    for (mode, expected) in [(0o700, "none"), (0o1777, path)] {
        fs::set_permissions(path, Permissions::from_mode(mode)).unwrap();
        let mut build = run_as(ROOT, site.path(), "build");
        let output = build.env("TMPDIR", path).output().unwrap();
        assert!(output.status.success(), "{mode:o}: {}", stderr(&output));
        let used = fs::read_to_string(site.path().join("tmpdir")).unwrap();
        assert_eq!(used.trim(), expected, "{mode:o}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn the_server_that_root_starts_runs_as_root() {
    for account in [OTHER, THIRD] {
        let Some(site) = site(account, 0o755) else {
            return;
        };
        let logs = tempfile::tempdir().unwrap();
        let log = logs.path().join("log");
        let server = start(run_as(ROOT, site.path(), "serve --port 0"), &log);
        let status = fs::read_to_string(format!("/proc/{}/status", server.id())).unwrap();
        server.stop();
        assert!(status.contains("\nUid:\t0\t0\t0\t0\n"), "{status}");
        let log = fs::read_to_string(log).unwrap();
        assert!(!log.contains("Running as"), "{log}");
    }
}

/// As in a container that runs everything as root in a mounted folder.
#[test]
fn commands_of_root_stay_root_where_the_server_is_root() {
    for account in [OTHER, THIRD] {
        for earlier_version in [false, true] {
            let Some(site) = site(account, 0o755) else {
                return;
            };
            let store = site.path().join(".sakka-mutations");
            let secrets = site.path().join(".secrets.toml");
            succeeds(account, site.path(), "token generate");
            fs::remove_dir_all(&store).unwrap();
            if earlier_version {
                fs::create_dir(&store).unwrap();
                fs::set_permissions(&store, Permissions::from_mode(0o700)).unwrap();
                fs::write(store.join("writer.lock"), "").unwrap();
            }
            let of_account = names(site.path());

            serves_as(ROOT, site.path());
            let old_secrets = fs::read_to_string(&secrets).unwrap();
            for command in [
                "new space notes",
                "new category notes/daily",
                "new post notes/daily First",
                "build",
                "token generate",
                "operator list",
            ] {
                let output = run_as(ROOT, site.path(), command).output().unwrap();
                let printed = stderr(&output);
                assert!(output.status.success(), "{command}: {printed}");
                assert!(!printed.contains("Running as"), "{command}: {printed}");
            }
            let log = serves_as(ROOT, site.path());
            assert!(!log.contains("Build failed"), "{log}");

            assert_ne!(fs::read_to_string(&secrets).unwrap(), old_secrets);
            assert_eq!(fs::metadata(&secrets).unwrap().uid(), account);
            for (path, owner, _) in owners(site.path()) {
                let top = path.strip_prefix(site.path()).unwrap().iter().next();
                if !of_account.contains(top.unwrap()) || path.starts_with(&store) {
                    assert_eq!(owner, ROOT, "{}", path.display());
                }
            }
        }
    }
}

/// Runs commands of root and says for each whether it ran as the account of the
/// site.
fn switches(site: &Path, commands: &[&str]) -> Vec<bool> {
    let run = |command: &&str| {
        let output = run_as(ROOT, site, command).output().unwrap();
        let printed = stderr(&output);
        assert!(output.status.success(), "{command}: {printed}");
        printed.contains("Running as")
    };
    commands.iter().map(run).collect()
}

/// As `chown -hR 0 SITE_FOLDER`.
fn give_to_root(folder: &Path) {
    for (path, ..) in owners(folder) {
        lchown(path, Some(ROOT), None).unwrap();
    }
    chown(folder, Some(ROOT), None).unwrap();
}

/// In a container that runs everything as root, the first commands come before
/// the first start. Nothing tells them yet that the server will be root.
#[test]
fn commands_of_root_stay_root_after_the_first_start_as_root() {
    for account in [OTHER, THIRD] {
        let Some(site) = site(account, 0o755) else {
            return;
        };
        fs::remove_file(site.path().join("sakka.toml")).unwrap();
        let first = ["init --name Test", "token generate"];
        assert_eq!(switches(site.path(), &first), [true, true]);
        serves_as(ROOT, site.path());

        let commands = [
            "new space notes",
            "build",
            "token generate",
            "operator list",
        ];
        assert_eq!(switches(site.path(), &commands), [false; 4]);
        give_to_root(site.path());
        let commands = ["new space more", "build", "token generate", "operator list"];
        assert_eq!(switches(site.path(), &commands), [false; 4]);
        let log = serves_as(ROOT, site.path());
        assert!(!log.contains("Build failed"), "{log}");
    }
}

/// These commands make the lock of the server too, so root's commands run as the
/// account of the folder until it belongs to root.
#[test]
fn the_folder_of_a_server_of_root_can_be_given_to_root() {
    let Some(site) = site(OTHER, 0o755) else {
        return;
    };
    assert_eq!(switches(site.path(), &["operator list"]), [true]);
    serves_as(ROOT, site.path());
    let output = run_as(ROOT, site.path(), "build").output().unwrap();
    let printed = stderr(&output);
    assert!(!output.status.success(), "{printed}");
    assert!(printed.contains("Permission denied"), "{printed}");

    give_to_root(site.path());

    let commands = ["build", "token generate", "operator list"];
    assert_eq!(switches(site.path(), &commands), [false; 3]);
    serves_as(ROOT, site.path());
}

#[test]
fn a_server_that_root_starts_by_mistake_changes_no_command() {
    for account in [OTHER, THIRD] {
        let Some(site) = site(account, 0o755) else {
            return;
        };
        serves_as(account, site.path());
        serves_as(ROOT, site.path());

        serves_as(account, site.path());
        assert_eq!(switches(site.path(), &["token generate"]), [true]);
        serves_as(account, site.path());
    }
}

/// An earlier version made the lock with the mode of other files.
#[test]
fn commands_of_root_stay_root_with_the_lock_of_an_earlier_version() {
    for account in [OTHER, THIRD] {
        let Some(site) = site(account, 0o755) else {
            return;
        };
        serves_as(ROOT, site.path());
        let lock = site.path().join(".sakka-maintenance.lock");
        fs::set_permissions(&lock, Permissions::from_mode(0o644)).unwrap();

        let commands = ["token generate", "build"];
        assert_eq!(switches(site.path(), &commands), [false; 2]);
        serves_as(ROOT, site.path());

        assert_eq!(fs::metadata(&lock).unwrap().mode() & 0o777, 0o600);
        assert_eq!(switches(site.path(), &commands), [false; 2]);
    }
}

/// Requests the home page. The server says that it serves before it listens.
fn request_page(address: SocketAddr) {
    let end = Instant::now() + Duration::from_secs(60);
    let mut connection = loop {
        match TcpStream::connect(address) {
            Ok(connection) => break connection,
            Err(error) => assert!(Instant::now() < end, "{error}"),
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    connection
        .set_read_timeout(Some(Duration::from_secs(60)))
        .unwrap();
    let request = format!("GET / HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n");
    connection.write_all(request.as_bytes()).unwrap();
    let mut answer = Vec::new();
    connection.read_to_end(&mut answer).unwrap();
    let answer = String::from_utf8_lossy(&answer);
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
}

/// A server that root started by mistake leaves an empty file for each version of
/// the site that it delivered, in a folder of the account.
#[test]
fn a_file_that_a_server_of_root_left_keeps_no_command_root() {
    let Some(site) = site(OTHER, 0o755) else {
        return;
    };
    serves_as(OTHER, site.path());
    // The servers of other tests use 127.0.0.1, so none of them takes this port.
    let free = TcpListener::bind("127.0.0.2:0").unwrap();
    let address = free.local_addr().unwrap();
    drop(free);
    let logs = tempfile::tempdir().unwrap();
    let args = format!("serve --bind {} --port {}", address.ip(), address.port());
    let server = start(run_as(ROOT, site.path(), &args), &logs.path().join("log"));
    request_page(address);
    server.stop();

    let leases = site.path().join("public/.sakka-public/leases");
    let left = owners(&leases);
    let (lease, ..) = left.iter().find(|(_, owner, _)| *owner == ROOT).unwrap();
    assert_eq!(fs::metadata(&leases).unwrap().uid(), OTHER);
    fs::rename(lease, site.path().join(".sakka-maintenance.lock")).unwrap();

    assert_eq!(switches(site.path(), &["token generate"]), [true]);
}

/// The account of the site can rename a folder that root made there.
#[test]
fn a_folder_of_root_with_the_name_of_the_store_keeps_no_command_root() {
    for mode in [0o755, 0o700] {
        let Some(site) = site(OTHER, 0o755) else {
            return;
        };
        let themes = site.path().join("themes");
        fs::create_dir(&themes).unwrap();
        fs::set_permissions(&themes, Permissions::from_mode(mode)).unwrap();
        fs::rename(&themes, site.path().join(".sakka-mutations")).unwrap();

        let output = run_as(ROOT, site.path(), "token generate")
            .output()
            .unwrap();

        let printed = stderr(&output);
        let running = format!("Running as {},", name(OTHER));
        assert!(printed.contains(&running), "{mode:o}: {printed}");
    }
}
