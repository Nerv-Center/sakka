//! Owns confined Tinymist execution, byte-counted queues and pipe workers.
//! Connection capacity is released only after process death and pipe joins.

use crate::api::lsp::framing::{FrameDecoder, MAX_FRAME};
use crate::compiler_process::{
    CompileError, MAX_DIAGNOSTIC_BYTES, ProcessLimits, ProcessPolicy,
    os::{self, LaunchSpec},
    process::OwnedProcess,
    sources::load_modules,
    supervisor::CancelSignal,
};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};

pub(super) const QUEUE_BYTES: usize = 8 * 1024 * 1024;
pub(super) const QUEUE_MESSAGES: usize = 8;
pub(super) const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
pub(super) const INITIALIZE_TIMEOUT: Duration = Duration::from_secs(10);
pub(super) struct Packet {
    pub bytes: Vec<u8>,
    _budget: OwnedSemaphorePermit,
}
pub(super) struct Ready {
    pub workspace: PathBuf,
    pub modules: Vec<(String, String)>,
    #[cfg(test)]
    pub pid: u32,
}
#[derive(Clone, Copy)]
pub(super) struct SessionLimits {
    pub initialize: Duration,
    pub write: Duration,
    pub window: Duration,
    pub window_cpu: Duration,
    pub process: ProcessLimits,
}
impl SessionLimits {
    const DEFAULT: Self = Self {
        initialize: INITIALIZE_TIMEOUT,
        write: WRITE_TIMEOUT,
        window: Duration::from_secs(30),
        window_cpu: Duration::from_secs(20),
        process: ProcessLimits::LANGUAGE_SERVER,
    };
}
pub(super) struct Channels {
    pub input: mpsc::Receiver<Packet>,
    pub output: mpsc::Sender<Packet>,
    pub output_budget: Arc<Semaphore>,
    pub ready: oneshot::Sender<Ready>,
    pub cancel: CancelSignal,
    pub initialized: Arc<AtomicBool>,
    pub runtime: tokio::runtime::Handle,
}

pub(super) async fn send(
    sender: &mpsc::Sender<Packet>,
    budget: &Arc<Semaphore>,
    bytes: Vec<u8>,
) -> Result<(), CompileError> {
    if bytes.len() > MAX_FRAME + 64 {
        return Err(CompileError::InputLimit);
    }
    tokio::time::timeout(WRITE_TIMEOUT, async {
        let permit = budget
            .clone()
            .acquire_many_owned(bytes.len() as u32)
            .await
            .map_err(|_| CompileError::Cancelled)?;
        sender
            .send(Packet {
                bytes,
                _budget: permit,
            })
            .await
            .map_err(|_| CompileError::Cancelled)
    })
    .await
    .map_err(|_| CompileError::Deadline)?
}

pub(super) fn run(
    image: PathBuf,
    project: PathBuf,
    channels: Channels,
    _permit: OwnedSemaphorePermit,
) -> Result<(), CompileError> {
    run_with_limits(image, project, channels, _permit, SessionLimits::DEFAULT)
}

fn run_with_limits(
    image: PathBuf,
    project: PathBuf,
    channels: Channels,
    _permit: OwnedSemaphorePermit,
    limits: SessionLimits,
) -> Result<(), CompileError> {
    let started = Instant::now();
    let directory = tempfile::Builder::new()
        .prefix("sakka-lsp-")
        .tempdir()
        .map_err(|error| CompileError::IsolationUnavailable(error.to_string()))?;
    let modules = load_modules(&project, 0)?;
    if channels.cancel.is_cancelled() {
        return Err(CompileError::Cancelled);
    }
    let child = os::spawn(LaunchSpec {
        executable: image,
        args: vec!["lsp".into()],
        policy: ProcessPolicy::LanguageServer,
        limits: limits.process,
        workspace: directory.path().to_owned(),
        runtime_reads: vec![],
    })?;
    tracing::debug!(pid = child.id(), "Started isolated language server");
    let mut process = SessionProcess {
        child,
        threads: Vec::new(),
        cancel: channels.cancel.clone(),
    };
    let workspace = process.child.workspace().to_owned();
    let Channels {
        mut input,
        output,
        output_budget,
        ready,
        cancel,
        initialized,
        runtime,
    } = channels;
    let (failures, failure) = std::sync::mpsc::sync_channel(3);
    ready
        .send(Ready {
            workspace,
            modules,
            #[cfg(test)]
            pid: process.child.id(),
        })
        .map_err(|_| CompileError::Cancelled)?;
    let writing_since = Arc::new(AtomicU64::new(0));
    let writing = writing_since.clone();
    let stopped = cancel.clone();
    let failed = failures.clone();
    let mut stdin = process.child.take_stdin()?;
    process.start("lsp-input", move || {
        while let Some(packet) = input.blocking_recv() {
            if stopped.is_cancelled() {
                break;
            }
            writing.store(started.elapsed().as_millis() as u64 + 1, Ordering::Release);
            let result = stdin.write_all(&packet.bytes).and_then(|_| stdin.flush());
            writing.store(0, Ordering::Release);
            if let Err(error) = result {
                if !stopped.is_cancelled() {
                    let _ = failed.try_send(CompileError::WorkerFailed(format!(
                        "Language-server input failed: {error}"
                    )));
                }
                stopped.cancel();
                break;
            }
        }
    })?;
    let mut stdout = process.child.take_stdout()?;
    let stopped = cancel.clone();
    let failed = failures.clone();
    process.start("lsp-output", move || {
        let mut decoder = FrameDecoder::default();
        let mut buffer = [0; 8192];
        let result = (|| -> Result<(), String> {
            loop {
                let count = stdout
                    .read(&mut buffer)
                    .map_err(|error| error.to_string())?;
                if count == 0 {
                    decoder.finish().map_err(|error| format!("{error:?}"))?;
                    return Ok(());
                }
                for bytes in decoder
                    .push(&buffer[..count])
                    .map_err(|error| format!("{error:?}"))?
                {
                    if stopped.is_cancelled() {
                        return Ok(());
                    }
                    runtime
                        .block_on(send(&output, &output_budget, bytes))
                        .map_err(|error| error.to_string())?;
                }
            }
        })();
        if !stopped.is_cancelled() {
            let message = result
                .err()
                .unwrap_or_else(|| "Language-server output closed unexpectedly".into());
            let _ = failed.try_send(CompileError::WorkerFailed(message));
        }
        stopped.cancel();
    })?;
    let stderr = process.child.take_stderr()?;
    let stopped = cancel.clone();
    let failed = failures;
    let (diagnostics, diagnostic) = std::sync::mpsc::sync_channel(1);
    process.start("lsp-errors", move || {
        let mut errors = Vec::new();
        match stderr
            .take(MAX_DIAGNOSTIC_BYTES as u64 + 1)
            .read_to_end(&mut errors)
        {
            Ok(_) if errors.len() <= MAX_DIAGNOSTIC_BYTES => {}
            _ => {
                let _ = failed.try_send(CompileError::OutputLimit);
                stopped.cancel();
            }
        }
        errors.truncate(MAX_DIAGNOSTIC_BYTES);
        let _ = diagnostics.try_send(errors);
    })?;
    let mut samples = VecDeque::new();
    let result = loop {
        if let Ok(error) = failure.try_recv() {
            break Err(error);
        }
        if cancel.is_cancelled() || crate::compiler_process::supervisor::shared().is_shutdown() {
            break Ok(());
        }
        let elapsed = started.elapsed();
        if !initialized.load(Ordering::Acquire) && elapsed >= limits.initialize {
            break Err(CompileError::Deadline);
        }
        let writing = writing_since.load(Ordering::Acquire);
        if writing != 0
            && (elapsed.as_millis() as u64 + 1).saturating_sub(writing)
                >= limits.write.as_millis() as u64
        {
            break Err(CompileError::Deadline);
        }
        let status = process.child.poll()?;
        if status.cpu_limit_exceeded {
            break Err(CompileError::ResourceLimit);
        }
        if status.exited {
            break if status.exit_code == Some(0) {
                Ok(())
            } else {
                Err(CompileError::WorkerFailed(format!(
                    "Language server stopped: {:?}",
                    status.exit_code
                )))
            };
        }
        let now = Instant::now();
        while samples
            .front()
            .is_some_and(|(at, _)| now.duration_since(*at) > limits.window)
        {
            samples.pop_front();
        }
        if samples
            .front()
            .is_some_and(|(_, cpu)| status.cpu_time.saturating_sub(*cpu) > limits.window_cpu)
        {
            break Err(CompileError::ResourceLimit);
        }
        samples.push_back((now, status.cpu_time));
        std::thread::sleep(Duration::from_millis(20));
    };
    process.cancel.cancel();
    process.finish()?;
    if result.is_err()
        && let Ok(bytes) = diagnostic.try_recv()
    {
        tracing::warn!(diagnostic = %String::from_utf8_lossy(&bytes), "Language-server failure details");
        #[cfg(test)]
        eprintln!(
            "Language-server failure details ({} bytes, first 2048 shown): {}",
            bytes.len(),
            String::from_utf8_lossy(&bytes[..bytes.len().min(2048)])
        );
    }
    result
}

struct SessionProcess {
    child: OwnedProcess,
    threads: Vec<JoinHandle<()>>,
    cancel: CancelSignal,
}
impl SessionProcess {
    fn start(
        &mut self,
        name: &str,
        work: impl FnOnce() + Send + 'static,
    ) -> Result<(), CompileError> {
        self.threads.push(
            std::thread::Builder::new()
                .name(name.into())
                .spawn(work)
                .map_err(|error| CompileError::WorkerFailed(error.to_string()))?,
        );
        Ok(())
    }
    fn finish(&mut self) -> Result<(), CompileError> {
        self.child.terminate_and_reap()?;
        let mut panicked = false;
        for worker in self.threads.drain(..) {
            panicked |= worker.join().is_err();
        }
        if panicked {
            return Err(CompileError::WorkerFailed(
                "Language-server pipe worker panicked".into(),
            ));
        }
        Ok(())
    }
}
impl Drop for SessionProcess {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Err(error) = self.finish() {
            eprintln!("Language-server cleanup failed: {error}");
            std::process::abort();
        }
    }
}

#[cfg(test)]
#[path = "transport_tests.rs"]
mod tests;
