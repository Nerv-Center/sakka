//! What a build hook can reach when root builds the site of another account. Only
//! root can run a program as another account, so these tests check nothing when
//! another account runs them. They need `setsid` and `timeout`.

use super::private_files::{OTHER, through, with_usual_mask};
use super::server_account::{ROOT, add_hook, site, succeeds};
use rustix::fs::OFlags;
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// Ends a build that hangs. It keeps the terminal of the build.
const LIMIT: [&str; 4] = ["timeout", "--foreground", "--kill-after=10", "600"];

fn new_site(owner: u32) -> Option<tempfile::TempDir> {
    let site = site(owner, 0o755)?;
    fs::remove_file(site.path().join("sakka.toml")).unwrap();
    succeeds(ROOT, site.path(), "init --name Test");
    Some(site)
}

/// Runs `sakka build` as root from a terminal, which is also open as file 3.
/// Returns what the terminal shows.
fn build_in_terminal(site: &Path) -> (ExitStatus, String) {
    let mut screen = File::from(openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap());
    grantpt(&screen).unwrap();
    unlockpt(&screen).unwrap();
    let terminal = File::options()
        .read(true)
        .write(true)
        .custom_flags(OFlags::NOCTTY.bits().cast_signed())
        .open(ptsname(&screen, Vec::new()).unwrap().to_str().unwrap())
        .unwrap();
    let sakka = through(&LIMIT, &with_usual_mask(site, "build"));
    let shell = [
        "setsid",
        "--ctty",
        "--wait",
        "sh",
        "-c",
        "exec \"$@\" 3<&0",
        "sh",
    ];
    let mut build = through(&shell, &sakka)
        .stdin(terminal.try_clone().unwrap())
        .stdout(terminal.try_clone().unwrap())
        .stderr(terminal)
        .spawn()
        .unwrap();
    let mut shown = Vec::new();
    // Linux ends this with an error once nothing has the terminal open.
    let _ = screen.read_to_end(&mut shown);
    let shown = String::from_utf8_lossy(&shown).into_owned();
    (build.wait().unwrap(), shown)
}

/// The hook is a program of the account. With the terminal of root it could type
/// into the shell of root, or read what root types there later.
#[test]
fn a_hook_of_another_account_gets_no_terminal_of_root() {
    const HOOK: &str = ": > terminals; \
        for n in 0 1 2 3; do if [ -t $n ]; then echo $n >> terminals; fi; done; \
        if (: < /dev/tty) 2> /dev/null; then echo tty >> terminals; fi; \
        echo printed by the hook; echo error of the hook >&2";
    for (account, terminals) in [(OTHER, ""), (ROOT, "0\n1\n2\n3\ntty\n")] {
        let Some(site) = new_site(account) else {
            return;
        };
        add_hook(site.path(), HOOK);
        let (status, shown) = build_in_terminal(site.path());
        assert!(status.success(), "{account}: {shown}");
        let found = fs::read_to_string(site.path().join("terminals")).unwrap();
        assert_eq!(found, terminals, "{account}");
        for line in ["printed by the hook", "error of the hook"] {
            // Sakka also prints the command, which has the text of both.
            assert_eq!(shown.matches(line).count(), 2, "{account}: {shown}");
        }

        add_hook(site.path(), "exit 7");
        let (status, shown) = build_in_terminal(site.path());
        assert!(!status.success(), "{account}: {shown}");
        assert!(shown.contains("exit status: 7"), "{account}: {shown}");
    }
}

/// Nothing reads what Sakka prints until the hook has ended, so the last part of
/// it is still on its way then.
#[test]
fn a_build_prints_all_that_a_hook_printed() {
    let Some(site) = new_site(OTHER) else {
        return;
    };
    // More than one pipe holds, and less than two.
    add_hook(
        site.path(),
        "echo $$ > id; i=0; while [ $i -lt 10000 ]; do echo line $i; i=$((i + 1)); done; \
         echo last line",
    );
    let mut build = through(&LIMIT, &with_usual_mask(site.path(), "build"))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let id = loop {
        // The shell makes the file before it writes to it.
        let id = fs::read_to_string(site.path().join("id")).unwrap_or_default();
        if id.ends_with('\n') {
            break id;
        }
        let ended = build.try_wait().unwrap();
        assert!(ended.is_none(), "{ended:?} before the hook ran");
        std::thread::sleep(Duration::from_millis(20));
    };
    let end = Instant::now() + Duration::from_secs(120);
    while signal("-0", &id) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    let ended = !signal("-0", &id);
    std::thread::sleep(Duration::from_millis(200));

    let mut printed = String::new();
    let mut output = build.stdout.take().unwrap();
    output.read_to_string(&mut printed).unwrap();
    assert!(build.wait().unwrap().success());
    assert!(ended, "the hook waited for a reader");
    let lines: String = (0..10000).map(|i| format!("line {i}\n")).collect();
    assert!(printed.contains(&format!("\n{lines}last line\n")));
}

/// Sends `signal` to a process and says whether there is one.
fn signal(signal: &str, id: &str) -> bool {
    let mut kill = Command::new("kill");
    kill.args([signal, id.trim()]).stderr(Stdio::null());
    kill.status().unwrap().success()
}

#[test]
fn a_build_does_not_wait_for_what_a_hook_leaves() {
    /// Far more than is written by the time the build is over.
    const LEFT: u64 = 1 << 30;
    let Some(site) = new_site(OTHER) else {
        return;
    };
    // Both keep the output of the hook open. A build that waits for them ends
    // after `sleep` does.
    add_hook(
        site.path(),
        &format!("sleep 150 & echo $! > id; yes | head -c {LEFT} &"),
    );
    let printed = tempfile::NamedTempFile::new().unwrap();
    let status = through(&LIMIT, &with_usual_mask(site.path(), "build"))
        .stdout(printed.reopen().unwrap())
        .status()
        .unwrap();

    let left = fs::read_to_string(site.path().join("id")).unwrap();
    let runs = signal("-TERM", &left);
    assert!(status.success(), "{status}");
    assert!(runs, "the build waited for what the hook left");
    assert!(printed.as_file().metadata().unwrap().len() < LEFT);
}
