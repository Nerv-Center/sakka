//! Owns a restricted process until it has exited and been reaped.

#[cfg(any(feature = "serve", test, windows))]
use std::time::Duration;

#[derive(Debug)]
pub(crate) struct ProcessObservation {
    pub exited: bool,
    pub exit_code: Option<i32>,
    #[cfg(any(feature = "serve", test, windows))]
    pub cpu_time: Duration,
    pub cpu_limit_exceeded: bool,
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
pub(crate) use crate::compiler_process::os::linux::OwnedProcess;
#[cfg(windows)]
pub(crate) use crate::compiler_process::os::windows::OwnedProcess;

#[cfg(not(any(
    windows,
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
)))]
pub(crate) enum OwnedProcess {}

#[cfg(not(any(
    windows,
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
)))]
impl OwnedProcess {
    #[cfg_attr(
        not(any(feature = "serve", test)),
        allow(
            dead_code,
            reason = "without serve, only the compiler_probe example calls it"
        )
    )]
    pub fn id(&self) -> u32 {
        match *self {}
    }
    #[cfg(feature = "serve")]
    pub fn workspace(&self) -> &std::path::Path {
        match *self {}
    }
    pub fn poll(&mut self) -> Result<ProcessObservation, crate::compiler_process::CompileError> {
        match *self {}
    }
    pub fn terminate_and_reap(&mut self) -> Result<(), crate::compiler_process::CompileError> {
        match *self {}
    }
    pub fn take_stdin(
        &mut self,
    ) -> Result<Box<dyn std::io::Write + Send>, crate::compiler_process::CompileError> {
        match *self {}
    }
    pub fn take_stdout(
        &mut self,
    ) -> Result<Box<dyn std::io::Read + Send>, crate::compiler_process::CompileError> {
        match *self {}
    }
    pub fn take_stderr(
        &mut self,
    ) -> Result<Box<dyn std::io::Read + Send>, crate::compiler_process::CompileError> {
        match *self {}
    }
}
