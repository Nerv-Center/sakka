//! Contains native document execution behind bounded process and IPC boundaries.
//! This module owns worker lifetimes; it never grants access to live site data.

pub(crate) mod os;
pub(crate) mod process;
pub(crate) mod protocol;
pub(crate) mod raster;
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
pub(crate) const MAX_SVG_BYTES: usize = 50 * 1024 * 1024;
/// An uploaded image or a WebP variant, equal to the upload size limit.
#[cfg(any(feature = "serve", test))]
pub(crate) const MAX_RASTER_INPUT_BYTES: usize = 50 * 1024 * 1024;
/// The decoder's 512 MiB allocation limit plus 1 MiB: a cleaned image, and a
/// card's icon and cover.
pub(crate) const MAX_STORED_IMAGE_BYTES: usize = 513 * 1024 * 1024;
pub(crate) const MAX_CARD_TEXT_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_CARD_PNG_BYTES: usize = 4 * 1024 * 1024;
/// Refusal and warning text in UTF-8.
pub(crate) const MAX_REFUSAL_BYTES: usize = 1024;
/// Concurrent upload cleanings and WebP variants, equal to the media
/// conversion task limit.
#[cfg(any(feature = "serve", test))]
pub(crate) const RASTER_UPLOAD_PERMITS: usize = 4;
pub(crate) const CARD_PERMITS: usize = 2;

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
    /// A 50 MiB SVG of 200,000 nodes peaks at 107 MiB of commit on Windows and
    /// 146 MiB of address space on Linux, measured on the 39 MiB release bench
    /// binary. A 39 MiB SVG with 20 attributes per element peaks at 341 MiB and
    /// 380 MiB.
    #[cfg(any(feature = "serve", test))]
    pub const SVG_VALIDATOR: Self = Self {
        memory_bytes: 512 * 1024 * 1024,
        cpu_seconds: 5,
    };
    /// Image cleaning, WebP variants and social cards. Cards are drawn in
    /// builds without the server, so this is not gated. Both raster pools
    /// use it, 4 upload workers and 2 card workers, so together they can
    /// commit up to 12 GiB.
    ///
    /// Measured on the release probe with the largest image the decoder
    /// accepts, 11,585 x 11,585: cleaning peaks at 1,151 MiB of commit on
    /// Windows and 1,060 MiB of address space on Linux, a card with an
    /// 8,192 x 8,192 cover at 746 MiB and 785 MiB, and a WebP variant of a
    /// flat image at 1,298 MiB and 1,333 MiB, all within 5.5 s of CPU. The
    /// memory limit is 54% above the largest of these. A WebP variant of the
    /// largest images with detailed content needs up to 3.4 GiB and 74 s of
    /// CPU; it exceeds this limit, the variant is skipped and the upload is
    /// stored without one.
    pub const RASTER: Self = Self {
        memory_bytes: 2 * 1024 * 1024 * 1024,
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

pub(crate) use sakka_content::compiler::virtual_inputs::DocumentCompileInput as CompileRequest;

#[derive(Debug)]
pub(crate) enum CompileError {
    InputLimit,
    InvalidInput(String),
    Source(String),
    #[cfg(any(feature = "serve", test))]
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
            #[cfg(any(feature = "serve", test))]
            Self::Busy => f.write_str("Compiler is busy. Try again."),
            Self::Deadline => f.write_str("Compilation timed out."),
            Self::Cancelled => f.write_str("Compilation was cancelled."),
            Self::OutputLimit => f.write_str("Compiled output exceeds the size limit."),
            Self::ResourceLimit => f.write_str("Compiler exceeded its resource limit."),
        }
    }
}

impl std::error::Error for CompileError {}
