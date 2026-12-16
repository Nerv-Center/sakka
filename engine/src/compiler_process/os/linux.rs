//! Strict Linux child confinement before exec and before any document input.
//! The parent prepares rules and buffers; the fork child performs syscalls only.
#![allow(
    unsafe_code,
    reason = "confines the child with prctl, setrlimit and other syscalls through libc between fork and exec"
)]

use crate::compiler_process::{
    CompileError,
    os::{LaunchSpec, elf::runtime_images, seccomp::Filter},
    process::ProcessObservation,
};
use landlock::{
    ABI, Access, AccessFs, AccessNet, CompatLevel, Compatible, PathBeneath, Ruleset, RulesetAttr,
    RulesetCreatedAttr, Scope,
};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::time::Duration;

fn unavailable(error: impl std::fmt::Display) -> CompileError {
    CompileError::IsolationUnavailable(format!("Cannot establish compiler isolation: {error}"))
}

pub(crate) struct OwnedProcess {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: Option<ChildStdout>,
    stderr: Option<ChildStderr>,
    cpu_clock: Option<libc::clockid_t>,
    last_cpu: Duration,
    cpu_limit: Duration,
    cpu_limit_exceeded: bool,
    // Retain inode references throughout execution, including runtime libraries.
    _pins: Vec<File>,
    #[cfg(feature = "serve")]
    workspace: std::path::PathBuf,
}

impl OwnedProcess {
    #[cfg_attr(
        not(any(feature = "serve", test)),
        allow(
            dead_code,
            reason = "without serve, only the compiler_probe example calls it"
        )
    )]
    pub fn id(&self) -> u32 {
        self.child.id()
    }
    #[cfg(feature = "serve")]
    pub fn workspace(&self) -> &Path {
        &self.workspace
    }
    pub fn take_stdin(&mut self) -> Result<Box<dyn Write + Send>, CompileError> {
        self.stdin
            .take()
            .map(|pipe| Box::new(pipe) as _)
            .ok_or_else(|| unavailable("stdin already taken"))
    }
    pub fn take_stdout(&mut self) -> Result<Box<dyn Read + Send>, CompileError> {
        self.stdout
            .take()
            .map(|pipe| Box::new(pipe) as _)
            .ok_or_else(|| unavailable("stdout already taken"))
    }
    pub fn take_stderr(&mut self) -> Result<Box<dyn Read + Send>, CompileError> {
        self.stderr
            .take()
            .map(|pipe| Box::new(pipe) as _)
            .ok_or_else(|| unavailable("stderr already taken"))
    }
    pub fn poll(&mut self) -> Result<ProcessObservation, CompileError> {
        let mut time = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // A process CPU clock avoids reading /proc/<child>, which a containing
        // server sandbox may deliberately hide. It counts all child threads.
        if self
            .cpu_clock
            // SAFETY: time is a live timespec; a clock id that went stale with
            // its process only makes clock_gettime fail with EINVAL.
            .is_some_and(|clock| unsafe { libc::clock_gettime(clock, &raw mut time) } == 0)
        {
            self.last_cpu = Duration::new(time.tv_sec as u64, time.tv_nsec as u32);
        }
        let mut status = self.child.try_wait().map_err(unavailable)?;
        if status.is_none() && self.last_cpu >= self.cpu_limit {
            self.cpu_limit_exceeded = true;
            self.terminate_and_reap()?;
            status = self.child.try_wait().map_err(unavailable)?;
        }
        Ok(ProcessObservation {
            exited: status.is_some(),
            exit_code: status.map(|status| {
                status
                    .code()
                    .unwrap_or_else(|| -status.signal().unwrap_or(1))
            }),
            #[cfg(any(feature = "serve", test))]
            cpu_time: self.last_cpu,
            cpu_limit_exceeded: self.cpu_limit_exceeded,
        })
    }
    pub fn terminate_and_reap(&mut self) -> Result<(), CompileError> {
        if self.child.try_wait().map_err(unavailable)?.is_none() {
            match self.child.kill() {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => {}
                Err(error) => return Err(unavailable(error)),
            }
        }
        self.child.wait().map_err(unavailable)?;
        Ok(())
    }
}

impl Drop for OwnedProcess {
    fn drop(&mut self) {
        if let Err(error) = self.terminate_and_reap() {
            eprintln!("Compiler cleanup failed: {error}");
            std::process::abort();
        }
    }
}

fn regular_file(path: &Path) -> Result<File, CompileError> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(unavailable)?;
    if !file.metadata().map_err(unavailable)?.is_file() {
        return Err(unavailable("Runtime grants require regular files"));
    }
    Ok(file)
}

pub(crate) fn spawn(spec: LaunchSpec) -> Result<OwnedProcess, CompileError> {
    let image = spec.executable.canonicalize().map_err(unavailable)?;
    let workspace = spec.workspace.canonicalize().map_err(unavailable)?;
    let mut ruleset = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(AccessFs::from_all(ABI::V5))
        .map_err(unavailable)?
        .handle_access(AccessNet::from_all(ABI::V4))
        .map_err(unavailable)?
        .scope(Scope::AbstractUnixSocket | Scope::Signal)
        .map_err(unavailable)?
        .create()
        .map_err(unavailable)?;
    let mut pins = vec![regular_file(&image)?];
    (&mut ruleset)
        .add_rule(PathBeneath::new(
            &pins[0],
            AccessFs::ReadFile | AccessFs::Execute,
        ))
        .map_err(unavailable)?;
    let (runtime, interpreter) = runtime_images(&image)?;
    for path in runtime.into_iter().chain(spec.runtime_reads) {
        let path = path.canonicalize().map_err(unavailable)?;
        let file = regular_file(&path)?;
        // The ELF interpreter is a kernel runtime image; other libraries are
        // merely read/mapped. No directory tree receives execute permission.
        let access = if Some(&path) == interpreter.as_ref() {
            AccessFs::ReadFile | AccessFs::Execute
        } else {
            AccessFs::ReadFile.into()
        };
        (&mut ruleset)
            .add_rule(PathBeneath::new(&file, access))
            .map_err(unavailable)?;
        pins.push(file);
    }
    if Path::new("/etc/ld.so.cache").exists() {
        let file = regular_file(Path::new("/etc/ld.so.cache"))?;
        (&mut ruleset)
            .add_rule(PathBeneath::new(&file, AccessFs::ReadFile))
            .map_err(unavailable)?;
        pins.push(file);
    }
    let directory = File::open(&workspace).map_err(unavailable)?;
    (&mut ruleset)
        .add_rule(PathBeneath::new(&directory, AccessFs::ReadDir))
        .map_err(unavailable)?;
    pins.push(directory);
    let ruleset: OwnedFd =
        Option::<OwnedFd>::from(ruleset).ok_or_else(|| unavailable("Landlock was not enforced"))?;
    let mut filter = Filter::new(spec.policy);
    // SAFETY: getpid has no preconditions.
    let parent = unsafe { libc::getpid() };
    let limits = spec.limits;
    let cpu_backstop = limits.cpu_seconds.saturating_add(1);
    let mut command = Command::new(&image);
    command
        .args(&spec.args)
        .current_dir(&workspace)
        .env_clear()
        .env("LANG", "C.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if spec.policy.is_language_server() {
        command.envs(crate::compiler_process::os::LSP_ENVIRONMENT);
    }
    // SAFETY: pre_exec runs this closure in the forked child. Every buffer and
    // the ruleset are ready before fork; the closure makes only raw syscalls on
    // captured data and the stack, with no allocation, formatting, locks or
    // logging, and its errors are OS error codes, which do not allocate.
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::getppid() != parent {
                return Err(std::io::Error::from_raw_os_error(libc::ESRCH));
            }
            if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::prctl(libc::PR_SET_DUMPABLE, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            for (resource, maximum) in [
                (libc::RLIMIT_AS, limits.memory_bytes),
                // poll() enforces the exact CPU limit and reports it. This one
                // second later remains a kernel-enforced backstop.
                (libc::RLIMIT_CPU, cpu_backstop),
                (libc::RLIMIT_FSIZE, 0),
                (libc::RLIMIT_CORE, 0),
            ] {
                let limit = libc::rlimit {
                    rlim_cur: maximum,
                    rlim_max: maximum,
                };
                if libc::setrlimit(resource, &raw const limit) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            if libc::syscall(libc::SYS_landlock_restrict_self, ruleset.as_raw_fd(), 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            // Keep std::process's private exec-status pipe usable on failure, but
            // close every non-stdio descriptor atomically at successful exec.
            if libc::syscall(
                libc::SYS_close_range,
                3u32,
                u32::MAX,
                libc::CLOSE_RANGE_CLOEXEC,
            ) != 0
            {
                return Err(std::io::Error::last_os_error());
            }
            filter.install()?;
            Ok(())
        });
    }
    let mut child = command.spawn().map_err(unavailable)?;
    let mut clock = 0;
    // SAFETY: the child is not yet reaped, so its pid names it, and clock is a
    // live out-parameter.
    let status = unsafe { libc::clock_getcpuclockid(child.id() as libc::pid_t, &raw mut clock) };
    if status != 0 && child.try_wait().map_err(unavailable)?.is_none() {
        let _ = child.kill();
        let _ = child.wait();
        return Err(unavailable(std::io::Error::from_raw_os_error(status)));
    }
    Ok(OwnedProcess {
        stdin: child.stdin.take(),
        stdout: child.stdout.take(),
        stderr: child.stderr.take(),
        child,
        cpu_clock: (status == 0).then_some(clock),
        last_cpu: Duration::ZERO,
        cpu_limit: Duration::from_secs(limits.cpu_seconds),
        cpu_limit_exceeded: false,
        _pins: pins,
        #[cfg(feature = "serve")]
        workspace,
    })
}
