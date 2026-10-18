//! Contains native document execution behind bounded process and IPC boundaries.
//! This module owns worker lifetimes; it never grants access to live site data.

pub(crate) mod os;
pub(crate) mod process;
pub(crate) mod protocol;
pub(crate) mod sources;
pub(crate) mod supervisor;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod worker;

use std::fmt;

pub(crate) const MAX_DOCUMENT_BYTES: usize = 4 * 1024 * 1024;
pub(crate) const MAX_SOURCE_BYTES: usize = 8 * 1024 * 1024;
pub(crate) const MAX_MODULES: usize = 256;
pub(crate) const MAX_MANIFEST_BYTES: usize = 64 * 1024;
pub(crate) const MAX_HTML_BYTES: usize = 10 * 1024 * 1024;
pub(crate) const MAX_DIAGNOSTIC_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug)]
pub(crate) struct ProcessLimits {
    pub memory_bytes: u64,
    pub cpu_seconds: u64,
}

impl ProcessLimits {
    pub const COMPILER: Self = Self {
        memory_bytes: 1024 * 1024 * 1024,
        cpu_seconds: 20,
    };
    #[cfg(any(feature = "serve", all(test, target_os = "linux")))]
    pub const LANGUAGE_SERVER: Self = Self {
        memory_bytes: 1024 * 1024 * 1024,
        cpu_seconds: 300,
    };
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum ProcessPolicy {
    Compiler,
    #[cfg(any(feature = "serve", all(test, target_os = "linux")))]
    LanguageServer,
    #[cfg(test)]
    Probe,
    #[cfg(all(test, windows))]
    AppContainerProbe,
}

impl ProcessPolicy {
    pub fn is_language_server(self) -> bool {
        match self {
            Self::Compiler => false,
            #[cfg(any(feature = "serve", all(test, target_os = "linux")))]
            Self::LanguageServer => true,
            #[cfg(test)]
            Self::Probe => false,
            #[cfg(all(test, windows))]
            Self::AppContainerProbe => false,
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct CompileRequest {
    pub body: String,
    pub modules: Vec<(String, String)>,
    pub spoiler_labels_json: String,
    pub media_base: String,
}

#[derive(Debug)]
pub(crate) enum CompileError {
    InputLimit,
    InvalidInput(String),
    Source(String),
    Busy,
    Deadline,
    Cancelled,
    OutputLimit,
    ResourceLimit,
    IsolationUnavailable(String),
    WorkerFailed(String),
    Protocol(String),
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputLimit => f.write_str("Compiler input exceeds the size limit."),
            Self::InvalidInput(message)
            | Self::Source(message)
            | Self::Protocol(message)
            | Self::IsolationUnavailable(message)
            | Self::WorkerFailed(message) => f.write_str(message),
            Self::Busy => f.write_str("Compiler is busy. Try again."),
            Self::Deadline => f.write_str("Compilation timed out."),
            Self::Cancelled => f.write_str("Compilation was cancelled."),
            Self::OutputLimit => f.write_str("Compiled output exceeds the size limit."),
            Self::ResourceLimit => f.write_str("Compiler exceeded its resource limit."),
        }
    }
}

impl std::error::Error for CompileError {}
