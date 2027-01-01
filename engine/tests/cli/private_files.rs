//! Who can read the secrets and the databases of a site that `sakka` runs.

use super::{sakka, stderr};
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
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
fn with_usual_mask(site: &Path, args: &str) -> Command {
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

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts a server and returns once it answers requests.
fn serve(site: &Path) -> Server {
    let path = site.join("log");
    let log = fs::File::create(&path).unwrap();
    let mut server = Server(
        with_usual_mask(site, "serve --port 0")
            .stderr(log.try_clone().unwrap())
            .stdout(log)
            .spawn()
            .unwrap(),
    );
    let end = Instant::now() + Duration::from_secs(300);
    loop {
        let printed = fs::read_to_string(&path).unwrap();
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
