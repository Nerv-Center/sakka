//! Strict platform dispatch. Unsupported confinement never starts a compiler.

use crate::compiler_process::process::OwnedProcess;
use crate::compiler_process::{CompileError, ProcessLimits, ProcessPolicy};
use std::ffi::OsString;
use std::path::PathBuf;

// Server-owned values, never copied from the request or inherited environment.
// Thread bounds avoid reserving one allocator arena/stack per host CPU.
pub(super) const LSP_ENVIRONMENT: [(&str, &str); 4] = [
    ("SAKKA_TINYMIST_OFFLINE", "1"),
    ("RAYON_NUM_THREADS", "2"),
    ("TOKIO_WORKER_THREADS", "2"),
    ("MALLOC_ARENA_MAX", "2"),
];

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod elf;
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
pub(crate) mod linux;
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod seccomp;
#[cfg(windows)]
pub(crate) mod windows;
#[cfg(windows)]
mod windows_journal;
#[cfg(windows)]
mod windows_lock;
#[cfg(windows)]
mod windows_profile;

pub(crate) struct LaunchSpec {
    pub executable: PathBuf,
    pub args: Vec<OsString>,
    pub policy: ProcessPolicy,
    pub limits: ProcessLimits,
    pub workspace: PathBuf,
    pub runtime_reads: Vec<PathBuf>,
}

pub(crate) fn spawn(spec: LaunchSpec) -> Result<OwnedProcess, CompileError> {
    if !spec.executable.is_absolute() || !spec.workspace.is_absolute() {
        return Err(CompileError::IsolationUnavailable(
            "Compiler paths must be absolute".into(),
        ));
    }
    if matches!(spec.policy, ProcessPolicy::Compiler)
        && spec.args
            != [OsString::from(
                crate::compiler_process::worker::WORKER_ARGUMENT,
            )]
    {
        return Err(CompileError::IsolationUnavailable(
            "Invalid compiler invocation".into(),
        ));
    }
    if spec.limits.memory_bytes == 0 || spec.limits.cpu_seconds == 0 {
        return Err(CompileError::IsolationUnavailable(
            "Invalid compiler resource limits".into(),
        ));
    }
    if spec.policy.is_language_server() && spec.args != [OsString::from("lsp")] {
        return Err(CompileError::IsolationUnavailable(
            "Invalid language server invocation".into(),
        ));
    }
    if spec.runtime_reads.len() > 64 {
        return Err(CompileError::IsolationUnavailable(
            "Too many compiler runtime grants".into(),
        ));
    }
    #[cfg(windows)]
    {
        windows::spawn(spec)
    }
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    {
        linux::spawn(spec)
    }
    #[cfg(not(any(
        windows,
        all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )
    )))]
    {
        Err(CompileError::IsolationUnavailable(
            "Compiler isolation is unsupported on this platform".into(),
        ))
    }
}

#[cfg(all(
    test,
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
#[path = "../tests/linux.rs"]
mod linux_tests;
// A separate cfg(test) lets clippy's allow-unwrap-in-tests see the module as
// test code; it does not look inside cfg(all(test, ...)).
#[cfg(test)]
#[cfg(windows)]
#[path = "../tests/windows.rs"]
mod tests;
