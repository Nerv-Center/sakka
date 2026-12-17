//! Raster worker measurement. `--write-request` writes one clean, WebP or card
//! request frame for an image file to stdout; `--measure` serves one request
//! from stdin in this process, as a worker does, and reports its peak memory
//! and CPU time to stderr; `--confined` sends one image through the confined
//! worker pools. These figures set `ProcessLimits::RASTER`. Nothing here
//! checks the pixels of a result.

use crate::compiler_process::{raster, supervisor, worker};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

/// The WebP quality uploads use by default.
#[cfg(feature = "serve")]
const WEBP_QUALITY: f32 = 80.0;

pub(crate) fn write_request(kind: &str, path: &Path) {
    let data = std::fs::read(path).unwrap();
    let mut output = std::io::stdout().lock();
    match kind {
        #[cfg(feature = "serve")]
        "clean" => raster::write_clean_request(&mut output, &file_name(path), &data),
        #[cfg(feature = "serve")]
        "webp" => raster::write_webp_request(&mut output, WEBP_QUALITY, &data),
        "card" => raster::write_card_request(&mut output, &card_request(data)),
        _ => panic!("Unknown raster request: {kind}"),
    }
    .unwrap();
    output.flush().unwrap();
}

pub(crate) fn measure() {
    let started = Instant::now();
    let mut response = Response::default();
    let result = worker::run_worker(std::io::stdin().lock(), &mut response);
    let wall = started.elapsed();
    let usage = usage();
    eprintln!(
        "{}",
        serde_json::json!({
            "error": result.err().map(|error| error.to_string()),
            "response_bytes": response.bytes,
            "response_status": response.status,
            "wall_ms": wall.as_millis(),
            "user_ms": usage.user_ms,
            "kernel_ms": usage.kernel_ms,
            "peak_commit_bytes": usage.peak_commit,
            "vm_peak_bytes": usage.vm_peak,
            "vm_hwm_bytes": usage.vm_hwm,
        })
    );
}

pub(crate) fn confined(kind: &str, path: &Path) {
    let data = std::fs::read(path).unwrap();
    let cancel = supervisor::CancelSignal::default();
    let started = Instant::now();
    let outcome = match kind {
        #[cfg(feature = "serve")]
        "clean" => supervisor::raster_uploads()
            .clean_image(data, &file_name(path), cancel)
            .map(|outcome| match outcome {
                raster::CleanOutcome::Unchanged => "unchanged".to_owned(),
                raster::CleanOutcome::Cleaned(image) => format!("cleaned, {} bytes", image.len()),
                raster::CleanOutcome::Refused(reason) => format!("refused: {reason}"),
            }),
        #[cfg(feature = "serve")]
        "webp" => supervisor::raster_uploads()
            .webp_variant(data, WEBP_QUALITY, cancel)
            .map(|outcome| match outcome {
                raster::WebpOutcome::Variant(webp) => format!("variant, {} bytes", webp.len()),
                raster::WebpOutcome::NotSmaller => "no variant".to_owned(),
                raster::WebpOutcome::Refused(reason) => format!("refused: {reason}"),
            }),
        "card" => supervisor::card_renderer()
            .render_card(card_request(data), cancel)
            .map(|outcome| match outcome {
                raster::CardOutcome::Drawn { png, warning } => {
                    format!("drawn, {} bytes, warning {warning:?}", png.len())
                }
                raster::CardOutcome::Refused(reason) => format!("refused: {reason}"),
            }),
        _ => panic!("Unknown raster request: {kind}"),
    };
    println!(
        "{}",
        serde_json::json!({
            "outcome": outcome.as_ref().ok(),
            "error": outcome.as_ref().err().map(ToString::to_string),
            "wall_ms": started.elapsed().as_millis(),
        })
    );
}

#[cfg(feature = "serve")]
fn file_name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

fn card_request(cover: Vec<u8>) -> raster::CardRequest {
    raster::CardRequest {
        text: raster::CardText {
            site_card: false,
            site_title: "Hanami Weekly".into(),
            title: "Cherry blossoms under the night sky".into(),
            summary: "A walk along the river.".into(),
            space_name: "Travel".into(),
            category_name: "Notes".into(),
            date: "2026-12-04".into(),
            tags: vec!["spring".into(), "night".into()],
            bg: "#101418".into(),
            fg: "#f4f4f4".into(),
            accent: "#d9467a".into(),
            cover_focal: None,
        },
        icon: None,
        cover: Some(Arc::new(cover)),
    }
}

/// Counts the response without keeping it, as the worker's stdout pipe does,
/// and keeps the status byte that follows the 8-byte magic.
#[derive(Default)]
struct Response {
    bytes: u64,
    status: Option<u8>,
}

impl Write for Response {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.status.is_none() && self.bytes + buf.len() as u64 > 8 {
            self.status = buf.get(8usize.saturating_sub(self.bytes as usize)).copied();
        }
        self.bytes += buf.len() as u64;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[derive(Default)]
struct Usage {
    user_ms: u64,
    kernel_ms: u64,
    peak_commit: Option<u64>,
    vm_peak: Option<u64>,
    vm_hwm: Option<u64>,
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "reads this process's CPU times and memory counters through Win32"
)]
fn usage() -> Usage {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::{ProcessStatus::*, Threading::*},
    };
    let ticks =
        |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    let mut times = [FILETIME::default(); 4];
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: the current-process pseudo handle needs no closing; the four
    // FILETIMEs and the counters are live out-parameters, and the counters'
    // size is passed with them.
    unsafe {
        let [creation, exit, kernel, user] = &mut times;
        assert_ne!(
            GetProcessTimes(GetCurrentProcess(), creation, exit, kernel, user),
            0
        );
        assert_ne!(
            K32GetProcessMemoryInfo(GetCurrentProcess(), &raw mut counters, counters.cb),
            0
        );
    }
    // FILETIME counts 100 ns intervals.
    Usage {
        user_ms: ticks(times[3]) / 10_000,
        kernel_ms: ticks(times[2]) / 10_000,
        peak_commit: Some(counters.PeakPagefileUsage as u64),
        ..Default::default()
    }
}

/// No CPU time or memory figures on other platforms; the probe still runs.
#[cfg(not(any(windows, target_os = "linux")))]
fn usage() -> Usage {
    Usage::default()
}

#[cfg(target_os = "linux")]
#[allow(
    unsafe_code,
    reason = "reads this process's CPU times with getrusage(2)"
)]
fn usage() -> Usage {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let kib = |name: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .map(|value| {
                value
                    .trim()
                    .trim_end_matches("kB")
                    .trim()
                    .parse::<u64>()
                    .unwrap()
                    * 1024
            })
    };
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: usage is a live, zeroed rusage for getrusage to fill.
    let result = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
    assert_eq!(result, 0);
    // SAFETY: getrusage succeeded, so it filled the whole struct.
    let usage = unsafe { usage.assume_init() };
    let millis = |time: libc::timeval| time.tv_sec as u64 * 1000 + time.tv_usec as u64 / 1000;
    Usage {
        user_ms: millis(usage.ru_utime),
        kernel_ms: millis(usage.ru_stime),
        vm_peak: kib("VmPeak:"),
        vm_hwm: kib("VmHWM:"),
        ..Default::default()
    }
}
