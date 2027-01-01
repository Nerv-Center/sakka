//! Who can read the secrets and the databases of a site that `sakka` runs.

use super::{sakka, stderr};
use std::fs::{self, Permissions};
use std::os::unix::fs::{MetadataExt, PermissionsExt, chown};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const FILES: [&str; 3] = [".secrets.toml", "sakka.sqlite", "firewall.sqlite"];
/// Exist while a server has the databases open.
const OPEN_FILES: [&str; 4] = [
    "sakka.sqlite-wal",
    "sakka.sqlite-shm",
    "firewall.sqlite-wal",
    "firewall.sqlite-shm",
];

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// Runs `sakka` with the creation mask most systems use.
pub(super) fn with_usual_mask(site: &Path, args: &str) -> Command {
    let mut command = Command::new("sh");
    command
        .args(["-c", &format!("umask 022 && exec \"$0\" {args}")])
        .arg(env!("CARGO_BIN_EXE_sakka"))
        .current_dir(site)
        .env_remove("DATABASE_URL")
        .env_remove("RUST_LOG")
        .stdin(Stdio::null());
    command
}

/// Puts `wrapper`, a program and its options, in front of `command`.
pub(super) fn through(wrapper: &[&str], command: &Command) -> Command {
    let mut outer = Command::new(wrapper[0]);
    outer
        .args(&wrapper[1..])
        .arg(command.get_program())
        .args(command.get_args())
        .current_dir(command.get_current_dir().unwrap())
        .stdin(Stdio::null());
    for (name, value) in command.get_envs() {
        match value {
            Some(value) => outer.env(name, value),
            None => outer.env_remove(name),
        };
    }
    outer
}

pub(super) struct Server(Child);

impl Server {
    #[cfg(target_os = "linux")]
    pub(super) fn id(&self) -> u32 {
        self.0.id()
    }

    /// Ends the server the way a service manager does, so that it finishes what
    /// it is writing.
    pub(super) fn stop(mut self) {
        let id = self.0.id().to_string();
        assert!(Command::new("kill").arg(id).status().unwrap().success());
        let end = Instant::now() + Duration::from_secs(120);
        while self.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < end, "the server does not stop");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts a server and returns once it answers requests.
fn serve(site: &Path) -> Server {
    start(with_usual_mask(site, "serve --port 0"), &site.join("log"))
}

pub(super) fn start(mut command: Command, path: &Path) -> Server {
    let log = fs::File::create(path).unwrap();
    let mut server = Server(
        command
            .stderr(log.try_clone().unwrap())
            .stdout(log)
            .spawn()
            .unwrap(),
    );
    let end = Instant::now() + Duration::from_secs(300);
    loop {
        let printed = fs::read_to_string(path).unwrap();
        if printed.contains("Serving at") {
            return server;
        }
        let exited = server.0.try_wait().unwrap();
        assert!(exited.is_none(), "stopped with {exited:?}: {printed}");
        assert!(Instant::now() < end, "not serving: {printed}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn only_the_owner_can_read_what_the_server_stores() {
    let site = tempfile::tempdir().unwrap();
    let init = sakka(site.path(), &["init", "--name", "Test"]);
    assert!(init.status.success(), "{}", stderr(&init));

    let token = with_usual_mask(site.path(), "token generate")
        .output()
        .unwrap();
    assert!(token.status.success(), "{}", stderr(&token));
    assert_eq!(mode(&site.path().join(".secrets.toml")), 0o600);

    drop(serve(site.path()));
    for name in FILES {
        assert_eq!(mode(&site.path().join(name)), 0o600, "new {name}");
    }
    // As an earlier version left them. The server was killed, so the files it
    // had open are still there.
    for name in FILES.into_iter().chain(OPEN_FILES) {
        fs::set_permissions(site.path().join(name), Permissions::from_mode(0o644)).unwrap();
    }

    let _server = serve(site.path());
    for name in FILES.into_iter().chain(OPEN_FILES) {
        assert_eq!(mode(&site.path().join(name)), 0o600, "{name} after a start");
    }
}

/// The account `nobody` on most systems. Only its number matters here.
pub(super) const OTHER: u32 = 65534;

/// Runs `sakka` as another account than root.
pub(super) fn as_account(account: u32, site: &Path, args: &str) -> Command {
    let mut command = with_usual_mask(site, args);
    command.uid(account).gid(account).env("HOME", site);
    command
}

/// What is in `folder` and does not belong to `OTHER`.
fn not_owned_by_other(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let metadata = fs::symlink_metadata(&path).unwrap();
        if (metadata.uid(), metadata.gid()) != (OTHER, OTHER) {
            found.push(path.clone());
        }
        if metadata.is_dir() {
            found.extend(not_owned_by_other(&path));
        }
    }
    found
}

/// Only root can run a program as another account, so this checks nothing when
/// another account runs it.
#[test]
fn the_server_starts_after_root_ran_the_first_commands() {
    let (site, logs) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    if fs::metadata(site.path()).unwrap().uid() != 0 {
        return;
    }
    chown(site.path(), Some(OTHER), Some(OTHER)).unwrap();
    let run = |mut command: Command| {
        let output = command.output().unwrap();
        assert!(output.status.success(), "{}", stderr(&output));
    };
    run(as_account(OTHER, site.path(), "init --name Test"));
    // A copy of a site can lack this folder.
    fs::remove_dir_all(site.path().join(".sakka-mutations")).unwrap();

    run(with_usual_mask(site.path(), "token generate"));
    run(with_usual_mask(site.path(), "operator list"));

    assert_eq!(not_owned_by_other(site.path()), Vec::<PathBuf>::new());
    drop(start(
        as_account(OTHER, site.path(), "serve --port 0"),
        &logs.path().join("log"),
    ));
}
