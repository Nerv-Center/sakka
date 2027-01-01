//! Runs the build hooks of a site, which are commands from its settings.
//!
//! A hook shares the terminal and the files that Sakka inherited. It does not when
//! root builds the site of another account: Sakka then runs as that account, but
//! its terminal is still that of root. The hook is a program of the account, and
//! it could type into the shell of root there, or read what root types. It gets
//! the environment variables of Sakka in both cases.

use anyhow::{Context, Result};
use std::io;
use std::path::Path;
use std::process::{Command, ExitStatus};

pub(super) fn run_hooks(
    hooks: &[String],
    label: &str,
    project_dir: &Path,
    output_dir: &Path,
) -> Result<()> {
    if hooks.is_empty() {
        return Ok(());
    }
    let output_dir = crate::builder::pipeline::tool_path(output_dir)?;
    for cmd in hooks {
        println!("  [{}] {}", label, cmd);
        let mut command = shell(cmd);
        command
            .current_dir(project_dir)
            .env("SAKKA_OUTPUT_DIR", &output_dir);
        let status =
            run(command).with_context(|| format!("{} hook failed to start: {}", label, cmd))?;
        if !status.success() {
            anyhow::bail!("{} hook exited with {}: {}", label, status, cmd);
        }
    }
    Ok(())
}

#[cfg(windows)]
fn shell(cmd: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut command = Command::new("cmd");
    // cmd.exe parses a shell command, not a normal Windows argv item.
    // Ordinary argument escaping changes embedded quotes into literals.
    command.raw_arg(format!("/D /S /C \"{cmd}\""));
    command
}

#[cfg(not(windows))]
fn shell(cmd: &str) -> Command {
    let mut command = Command::new("sh");
    command.args(["-c", cmd]);
    command
}

fn run(mut command: Command) -> io::Result<ExitStatus> {
    #[cfg(unix)]
    if crate::server_account::left_root() {
        return apart::run(command);
    }
    command.status()
}

/// Runs a program without the terminal of root. It still gets the environment
/// variables of root, except those that the change of account replaced.
#[cfg(unix)]
mod apart {
    use rustix::event::{PollFd, PollFlags, poll};
    use rustix::io::{Errno, ioctl_fionread};
    use std::io::{self, PipeReader, Read, Write};
    use std::os::fd::AsFd;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, ExitStatus, Stdio};

    /// Starts `command` in a session without a terminal and copies what it
    /// prints. Ctrl+C does not reach it there.
    #[allow(
        unsafe_code,
        reason = "changes the new process before the program runs"
    )]
    pub(super) fn run(mut command: Command) -> io::Result<ExitStatus> {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // SAFETY: both functions only make system calls. They take no lock and
        // allocate nothing, also for their errors.
        unsafe {
            command.pre_exec(|| {
                rustix::process::setsid()?;
                close_other_files()
            });
        }
        // `ended` can be read from once `running` is closed.
        let (ended, running) = io::pipe()?;
        let mut child = command.spawn()?;
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        std::thread::scope(|threads| {
            let ended = &ended;
            threads.spawn(move || copy(stdout, io::stdout(), ended));
            threads.spawn(move || copy(stderr, io::stderr(), ended));
            let status = child.wait();
            drop(running);
            status
        })
    }

    /// The program inherits every file that root's shell passed to Sakka, and
    /// one of them can be the terminal.
    #[cfg(target_os = "linux")]
    #[allow(unsafe_code, reason = "std and rustix have no function for this call")]
    fn close_other_files() -> io::Result<()> {
        // At the start of the program, so that `Command` can still report an error.
        let flags = libc::CLOSE_RANGE_CLOEXEC;
        // SAFETY: the call takes no pointers.
        match unsafe { libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, flags) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn close_other_files() -> io::Result<()> {
        Ok(())
    }

    /// Copies from the pipe `from` until the program has `ended`. A process that
    /// it leaves behind can keep the pipe open, and is not waited for.
    fn copy(
        from: Option<impl Read + AsFd>,
        mut to: impl Write,
        ended: &PipeReader,
    ) -> io::Result<()> {
        let Some(mut from) = from else {
            return Ok(());
        };
        let mut part = [0; 8192];
        loop {
            let mut waiting = [
                PollFd::new(&from, PollFlags::IN),
                PollFd::new(ended, PollFlags::IN),
            ];
            match poll(&mut waiting, None) {
                Err(Errno::INTR) => continue,
                polled => polled?,
            };
            if !waiting[1].revents().is_empty() {
                // All that the program printed itself is in the pipe by now.
                let left = ioctl_fionread(&from)?;
                io::copy(&mut from.take(left), &mut to)?;
                return to.flush();
            }
            let length = from.read(&mut part)?;
            if length == 0 {
                return Ok(());
            }
            to.write_all(&part[..length])?;
            to.flush()?;
        }
    }
}
