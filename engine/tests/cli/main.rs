//! Runs the built `sakka` binary the way a user does, and reads what it prints.

#![allow(clippy::unwrap_used, reason = "integration test helpers")]

mod init;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

#[cfg(all(unix, feature = "serve", feature = "sqlite"))]
mod build_hooks;
#[cfg(all(unix, feature = "serve", feature = "sqlite"))]
mod private_files;
#[cfg(all(unix, feature = "serve", feature = "sqlite"))]
mod server_account;

fn sakka(directory: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sakka"))
        .current_dir(directory)
        .args(args)
        .output()
        .unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// `tracing::warn!` prints nothing without a subscriber, so the build would look
/// clean while the theme's stylesheet is missing part of its rules.
#[test]
fn a_build_warns_about_a_missing_import_and_succeeds() {
    let site = tempfile::tempdir().unwrap();
    let init = sakka(site.path(), &["init", "--name", "Test"]);
    assert!(init.status.success(), "{}", stderr(&init));

    let theme = site.path().join("themes/mine");
    fs::create_dir_all(theme.join("static")).unwrap();
    fs::write(theme.join("theme.toml"), "inherits = \"vanilla-base\"\n").unwrap();
    fs::write(
        theme.join("static/style.css"),
        "@import \"missing.css\";\n.mine-rule { color: red; }\n",
    )
    .unwrap();
    let config = site.path().join("sakka.toml");
    let settings = fs::read_to_string(&config).unwrap();
    fs::write(&config, format!("default_theme = \"mine\"\n{settings}")).unwrap();

    let build = sakka(site.path(), &["build"]);

    let printed = stderr(&build);
    assert_eq!(build.status.code(), Some(0), "{printed}");
    assert!(
        printed.contains("theme 'mine': style.css published unbundled"),
        "{printed}"
    );
    assert!(!printed.contains("sakka::builder"), "{printed}");
}

/// Starts `sakka serve` with limits on open files. A program may raise its soft
/// limit up to the hard limit.
#[cfg(all(target_os = "linux", feature = "serve", feature = "sqlite"))]
mod open_files {
    use super::{sakka, stderr};
    use std::fs;
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    /// The soft limit that systemd gives a service.
    const SERVICE_LIMIT: u64 = 1024;
    /// Two files for each of 4096 connections, and 1024 for everything else.
    const NEEDED: u64 = 9216;

    struct Server {
        process: Child,
        site: tempfile::TempDir,
    }

    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.process.kill();
            let _ = self.process.wait();
        }
    }

    impl Server {
        fn start(soft: u64, hard: u64) -> Self {
            let site = tempfile::tempdir().unwrap();
            let init = sakka(site.path(), &["init", "--name", "Test"]);
            assert!(init.status.success(), "{}", stderr(&init));
            let config = site.path().join("sakka.toml");
            let settings = fs::read_to_string(&config).unwrap();
            assert!(settings.contains("dev_mode = false"));
            let settings = settings.replace("dev_mode = false", "dev_mode = true");
            fs::write(&config, settings).unwrap();
            let log = fs::File::create(site.path().join("log")).unwrap();
            // The soft limit first: a hard limit below it is refused.
            let limits = format!("ulimit -Sn {soft} && ulimit -Hn {hard}");
            let process = Command::new("sh")
                .args(["-c", &format!("{limits} && exec \"$0\" serve --port 0")])
                .arg(env!("CARGO_BIN_EXE_sakka"))
                .current_dir(site.path())
                .env_remove("DATABASE_URL")
                .env_remove("RUST_LOG")
                .stdin(Stdio::null())
                .stderr(log.try_clone().unwrap())
                .stdout(log)
                .spawn()
                .unwrap();
            Self { process, site }
        }

        fn log(&self) -> String {
            fs::read_to_string(self.site.path().join("log")).unwrap()
        }

        /// How many files the server may open once it says where it serves.
        fn limit(&mut self) -> u64 {
            let end = Instant::now() + Duration::from_secs(300);
            while !self.log().contains("Serving at") {
                let exited = self.process.try_wait().unwrap();
                assert!(exited.is_none(), "stopped with {exited:?}: {}", self.log());
                assert!(Instant::now() < end, "not serving: {}", self.log());
                std::thread::sleep(Duration::from_millis(20));
            }
            let limits = fs::read_to_string(format!("/proc/{}/limits", self.process.id())).unwrap();
            let line = limits
                .lines()
                .find_map(|line| line.strip_prefix("Max open files"));
            let soft = line.unwrap().split_whitespace().next().unwrap();
            soft.parse().unwrap()
        }
    }

    #[test]
    fn serve_makes_room_for_all_its_connections() {
        let mut server = Server::start(SERVICE_LIMIT, NEEDED + 1);
        assert_eq!(server.limit(), NEEDED);
        assert!(!server.log().contains("LimitNOFILE"), "{}", server.log());
    }

    #[test]
    fn serve_keeps_a_limit_that_is_already_higher() {
        let mut server = Server::start(NEEDED + 1, NEEDED + 2);
        assert_eq!(server.limit(), NEEDED + 1);
    }

    #[test]
    fn serve_uses_what_the_hard_limit_allows_and_says_how_to_raise_it() {
        let mut server = Server::start(SERVICE_LIMIT, 2048);
        assert_eq!(server.limit(), 2048);
        assert!(
            server.log().contains("LimitNOFILE=9216"),
            "{}",
            server.log()
        );
    }
}
