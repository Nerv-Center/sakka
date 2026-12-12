//! Shared compiler admission and cancellation. A permit owns the complete
//! process-and-pipe lifetime, including termination and reaping on failure.

use crate::compiler_process::{
    CARD_PERMITS, CompileError, CompileRequest, MAX_DIAGNOSTIC_BYTES, ProcessLimits, ProcessPolicy,
    os::{self, LaunchSpec},
    process::OwnedProcess,
    protocol,
    raster::{self, CardOutcome, CardRequest},
};
#[cfg(any(feature = "serve", test))]
use crate::compiler_process::{
    RASTER_UPLOAD_PERMITS,
    raster::{CleanOutcome, WebpOutcome},
};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{
    Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const POLL_INTERVAL: Duration = Duration::from_millis(10);
const COMPILE_TIMEOUT: Duration = Duration::from_secs(30);
#[cfg(any(feature = "serve", test))]
const SVG_TIMEOUT: Duration = Duration::from_secs(10);
const RASTER_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Default)]
pub(crate) struct CancelSignal(Arc<AtomicBool>);
impl CancelSignal {
    #[cfg(any(feature = "serve", test))]
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}
#[cfg(feature = "serve")]
pub(crate) struct CancelOnDrop(pub CancelSignal);
#[cfg(feature = "serve")]
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// The permits in use and the callers waiting for one.
#[derive(Default)]
struct Admission {
    active: usize,
    /// The tickets of waiting callers, oldest first.
    waiting: VecDeque<u64>,
    next_ticket: u64,
}

impl Admission {
    /// Takes a permit for a caller that has not queued: only while nobody
    /// waits, so a freed permit always goes to the oldest waiter.
    fn take_unqueued(&mut self, capacity: usize) -> bool {
        let free = self.active < capacity && self.waiting.is_empty();
        if free {
            self.active += 1;
        }
        free
    }
    /// Puts a waiting caller at the back of the queue and returns its ticket.
    fn join_queue(&mut self) -> u64 {
        let ticket = self.next_ticket;
        self.next_ticket += 1;
        self.waiting.push_back(ticket);
        ticket
    }
    /// Takes a permit for `ticket` once a permit is free and `ticket` is the
    /// oldest waiter.
    fn take_queued(&mut self, ticket: u64, capacity: usize) -> bool {
        let turn = self.active < capacity && self.waiting.front() == Some(&ticket);
        if turn {
            self.waiting.pop_front();
            self.active += 1;
        }
        turn
    }
    fn leave_queue(&mut self, ticket: u64) {
        self.waiting.retain(|&waiting| waiting != ticket);
    }
}

/// A waiting caller's ticket. Dropped before the caller is served, on
/// cancellation, shutdown or a panic, it takes the ticket out of the queue
/// and wakes the other waiters, since the next one may now be the oldest.
struct QueuedTicket {
    shared: Arc<Shared>,
    ticket: u64,
    served: bool,
}

impl QueuedTicket {
    /// Puts a caller at the back of `shared`'s queue. `admission` is
    /// `shared`'s locked counts, and the lock must be released before the
    /// ticket drops, since dropping it takes the lock.
    fn join(shared: &Arc<Shared>, admission: &mut Admission) -> Self {
        Self {
            shared: shared.clone(),
            ticket: admission.join_queue(),
            served: false,
        }
    }
}

impl Drop for QueuedTicket {
    fn drop(&mut self) {
        if !self.served {
            self.shared.lock_admission().leave_queue(self.ticket);
            self.shared.changed.notify_all();
        }
    }
}

struct Shared {
    admission: Mutex<Admission>,
    changed: Condvar,
    shutdown: AtomicBool,
    capacity: usize,
    image: PathBuf,
    args: Vec<OsString>,
    policy: ProcessPolicy,
    limits: ProcessLimits,
    timeout: Duration,
    #[cfg(test)]
    last_pid: std::sync::atomic::AtomicU32,
    #[cfg(test)]
    launches: std::sync::atomic::AtomicU32,
}

impl Shared {
    /// The admission counts. No change made under this lock can panic
    /// partway through, so a poisoned lock still holds consistent counts and
    /// is used as it is: a queued ticket must still be served or removed,
    /// and a freed permit must still be counted.
    fn lock_admission(&self) -> MutexGuard<'_, Admission> {
        self.admission
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Clone)]
pub(crate) struct CompilerService(Arc<Shared>);
pub(crate) struct CompilePermit(Arc<Shared>);
impl Drop for CompilePermit {
    fn drop(&mut self) {
        let mut admission = self.0.lock_admission();
        admission.active -= 1;
        self.0.changed.notify_all();
    }
}

/// The process-wide compiler pool. Builds and preview compiles share its two
/// permits, so at most two compilers run at once.
pub(crate) fn shared() -> &'static CompilerService {
    static SERVICE: OnceLock<CompilerService> = OnceLock::new();
    SERVICE.get_or_init(|| CompilerService::worker_pool(worker_image()))
}

/// The process-wide SVG validation pool, with its own two permits so uploads
/// and compiles never wait for one another.
#[cfg(any(feature = "serve", test))]
pub(crate) fn svg_validator() -> &'static CompilerService {
    static SERVICE: OnceLock<CompilerService> = OnceLock::new();
    SERVICE.get_or_init(|| CompilerService::svg_pool(worker_image()))
}

/// The process-wide pool that cleans uploaded images and makes their WebP
/// variants. A full pool answers [`CompileError::Busy`] at once.
#[cfg(any(feature = "serve", test))]
pub(crate) fn raster_uploads() -> &'static CompilerService {
    static SERVICE: OnceLock<CompilerService> = OnceLock::new();
    SERVICE.get_or_init(|| CompilerService::raster_pool(worker_image(), RASTER_UPLOAD_PERMITS))
}

/// The process-wide social card pool, apart from uploads so a build's cards
/// never take an upload's permit. Cards wait for a free permit.
pub(crate) fn card_renderer() -> &'static CompilerService {
    static SERVICE: OnceLock<CompilerService> = OnceLock::new();
    SERVICE.get_or_init(|| CompilerService::raster_pool(worker_image(), CARD_PERMITS))
}

fn worker_image() -> PathBuf {
    #[cfg(test)]
    let image = crate::compiler_process::tests::support::probe_path();
    #[cfg(not(test))]
    let image = std::env::current_exe().unwrap_or_default();
    image
}

impl CompilerService {
    /// A pool that runs `image` as the compiler worker, with the permits and
    /// time budget of [`shared`].
    fn worker_pool(image: PathBuf) -> Self {
        Self::new(
            image,
            vec![crate::compiler_process::worker::WORKER_ARGUMENT.into()],
            ProcessPolicy::Compiler,
            ProcessLimits::COMPILER,
            2,
            COMPILE_TIMEOUT,
        )
    }
    /// A pool with the settings of [`shared`] that only its owner uses, so a
    /// test's previews neither wait for nor fill another test's compiles. The
    /// probe worker has to be built only once something compiles.
    #[cfg(test)]
    pub(crate) fn standalone() -> Self {
        Self::worker_pool(crate::compiler_process::tests::support::probe_location())
    }
    /// A pool with the settings of [`svg_validator`] that only its owner uses.
    #[cfg(test)]
    pub(crate) fn standalone_svg() -> Self {
        Self::svg_pool(crate::compiler_process::tests::support::probe_location())
    }
    /// A pool with the settings of [`raster_uploads`] that only its owner uses.
    #[cfg(test)]
    pub(crate) fn standalone_raster_uploads() -> Self {
        Self::raster_pool(
            crate::compiler_process::tests::support::probe_location(),
            RASTER_UPLOAD_PERMITS,
        )
    }
    /// A pool with the settings of [`card_renderer`] that only its owner uses.
    #[cfg(test)]
    pub(crate) fn standalone_cards() -> Self {
        Self::raster_pool(
            crate::compiler_process::tests::support::probe_location(),
            CARD_PERMITS,
        )
    }
    fn raster_pool(image: PathBuf, capacity: usize) -> Self {
        Self::new(
            image,
            vec![crate::compiler_process::worker::WORKER_ARGUMENT.into()],
            ProcessPolicy::Compiler,
            ProcessLimits::RASTER,
            capacity,
            RASTER_TIMEOUT,
        )
    }
    #[cfg(any(feature = "serve", test))]
    fn svg_pool(image: PathBuf) -> Self {
        Self::new(
            image,
            vec![crate::compiler_process::worker::WORKER_ARGUMENT.into()],
            ProcessPolicy::Compiler,
            ProcessLimits::SVG_VALIDATOR,
            2,
            SVG_TIMEOUT,
        )
    }
    fn new(
        image: PathBuf,
        args: Vec<OsString>,
        policy: ProcessPolicy,
        limits: ProcessLimits,
        capacity: usize,
        timeout: Duration,
    ) -> Self {
        Self(Arc::new(Shared {
            admission: Mutex::new(Admission::default()),
            changed: Condvar::new(),
            shutdown: AtomicBool::new(false),
            capacity,
            image,
            args,
            policy,
            limits,
            timeout,
            #[cfg(test)]
            last_pid: std::sync::atomic::AtomicU32::new(0),
            #[cfg(test)]
            launches: std::sync::atomic::AtomicU32::new(0),
        }))
    }
    #[cfg(test)]
    pub(crate) fn fixture(image: PathBuf, args: Vec<OsString>, timeout: Duration) -> Self {
        Self::fixture_limited(image, args, ProcessLimits::COMPILER, timeout)
    }
    #[cfg(test)]
    pub(crate) fn fixture_limited(
        image: PathBuf,
        args: Vec<OsString>,
        limits: ProcessLimits,
        timeout: Duration,
    ) -> Self {
        Self::new(image, args, ProcessPolicy::Probe, limits, 1, timeout)
    }
    #[cfg(test)]
    pub(crate) fn last_pid(&self) -> u32 {
        self.0.last_pid.load(Ordering::Acquire)
    }
    /// The number of workers this pool has started.
    #[cfg(test)]
    pub(crate) fn launches(&self) -> u32 {
        self.0.launches.load(Ordering::Acquire)
    }
    /// A permit if one is free and nobody waits for one, otherwise
    /// [`CompileError::Busy`] at once.
    #[cfg(any(feature = "serve", test))]
    pub fn try_reserve(&self) -> Result<CompilePermit, CompileError> {
        if self.0.shutdown.load(Ordering::Acquire) {
            return Err(CompileError::Cancelled);
        }
        if !self.0.lock_admission().take_unqueued(self.0.capacity) {
            return Err(CompileError::Busy);
        }
        Ok(CompilePermit(self.0.clone()))
    }
    /// Compiles a build's `request` in a confined worker, waiting for a free
    /// permit as [`Self::reserve_waiting`] does.
    pub fn compile(
        &self,
        request: CompileRequest,
        cancel: CancelSignal,
    ) -> Result<String, CompileError> {
        protocol::validate_request(&request)?;
        let permit = self.reserve_waiting(&cancel)?;
        self.compile_reserved(permit, request, cancel)
    }
    /// Waits for a free permit, first come, first served; only cancellation
    /// and shutdown end the wait. A freed permit goes to the oldest waiter,
    /// and [`Self::try_reserve`] answers Busy while anyone waits, so a waiter
    /// is never passed over. Each permit holder's worker has its own time
    /// limit, so the wait lasts as long as the work queued ahead of it.
    /// Builds wait here instead of failing with [`CompileError::Busy`];
    /// requests a person waits on take [`Self::try_reserve`].
    fn reserve_waiting(&self, cancel: &CancelSignal) -> Result<CompilePermit, CompileError> {
        let stopped = || cancel.is_cancelled() || self.0.shutdown.load(Ordering::Acquire);
        if stopped() {
            return Err(CompileError::Cancelled);
        }
        let mut queued = {
            let mut admission = self.0.lock_admission();
            if admission.take_unqueued(self.0.capacity) {
                return Ok(CompilePermit(self.0.clone()));
            }
            QueuedTicket::join(&self.0, &mut admission)
        };
        // Locked after `queued` exists, so on every way out of this function
        // the lock is released before `queued` drops and takes it.
        let mut admission = self.0.lock_admission();
        loop {
            if stopped() {
                return Err(CompileError::Cancelled);
            }
            if admission.take_queued(queued.ticket, self.0.capacity) {
                queued.served = true;
                // A second free permit belongs to the next waiter.
                self.0.changed.notify_all();
                return Ok(CompilePermit(self.0.clone()));
            }
            // A freed permit and shutdown notify; a `CancelSignal` notifies
            // no one, so the wait is polled. A poisoned lock is used as it
            // is, as in `Shared::lock_admission`.
            admission = self
                .0
                .changed
                .wait_timeout(admission, POLL_INTERVAL)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
    #[cfg(any(feature = "serve", test))]
    pub fn shutdown(&self) {
        self.0.shutdown.store(true, Ordering::Release);
        // A waiter checks the flag under this lock, so once the lock is free
        // every waiter that missed the flag is waiting and hears the notify.
        drop(self.0.lock_admission());
        self.0.changed.notify_all();
    }
    #[cfg(feature = "serve")]
    pub fn is_shutdown(&self) -> bool {
        self.0.shutdown.load(Ordering::Acquire)
    }
    pub fn compile_reserved(
        &self,
        permit: CompilePermit,
        request: CompileRequest,
        cancel: CancelSignal,
    ) -> Result<String, CompileError> {
        if !Arc::ptr_eq(&self.0, &permit.0) {
            return Err(CompileError::WorkerFailed(
                "Invalid compiler reservation".into(),
            ));
        }
        let deadline = Instant::now() + self.0.timeout;
        protocol::validate_request(&request)?;
        let result = self.exchange(
            &permit,
            deadline,
            &cancel,
            move |mut stdin| protocol::write_request(&mut stdin, &request),
            |mut stdout| protocol::read_response(&mut stdout),
        )?;
        let html = sakka_content::compiler::sanitize::sanitize_html(&result?);
        if html.len() > crate::compiler_process::MAX_HTML_BYTES {
            return Err(CompileError::OutputLimit);
        }
        self.check_budget(&cancel, deadline)?;
        Ok(html)
    }
    /// Runs one request through a confined worker: `write` gets its stdin and
    /// `read` its stdout, each on its own thread, and the worker must exit
    /// successfully for `read`'s result to be returned. `write` and `read` may
    /// block only on the pipe they are given, because the child's exit is what
    /// ends them. The child is reaped and the threads joined before the
    /// workspace is removed and before this returns, on every exit path, so the
    /// caller holds the permit past the reap. The caller's deadline, cancellation
    /// and shutdown are checked before the spawn, while the worker runs, and
    /// after it is reaped, and the worker's stderr stays bounded, whatever is
    /// exchanged.
    fn exchange<T: Send + 'static>(
        &self,
        permit: &CompilePermit,
        deadline: Instant,
        cancel: &CancelSignal,
        write: impl FnOnce(&mut dyn Write) -> Result<(), CompileError> + Send + 'static,
        read: impl FnOnce(&mut dyn Read) -> Result<T, CompileError> + Send + 'static,
    ) -> Result<T, CompileError> {
        debug_assert!(Arc::ptr_eq(&self.0, &permit.0));
        self.check_budget(cancel, deadline)?;
        let workspace = tempfile::Builder::new()
            .prefix("sakka-worker-")
            .tempdir()
            .map_err(|error| {
                CompileError::IsolationUnavailable(format!(
                    "Cannot create worker workspace: {error}"
                ))
            })?;
        let child = os::spawn(LaunchSpec {
            executable: self.0.image.clone(),
            args: self.0.args.clone(),
            policy: self.0.policy,
            limits: self.0.limits,
            workspace: workspace.path().to_owned(),
            runtime_reads: vec![],
        })?;
        #[cfg(feature = "serve")]
        tracing::debug!(pid = child.id(), "Started isolated worker");
        // Declared after the workspace, and the caller holds the permit: every
        // exit path reaps and joins before either workspace removal or
        // admission-slot release.
        let mut running = Running {
            child,
            threads: Vec::new(),
        };
        #[cfg(test)]
        {
            self.0.last_pid.store(running.child.id(), Ordering::Release);
            self.0.launches.fetch_add(1, Ordering::AcqRel);
        }
        self.check_budget(cancel, deadline)?;
        let (events, received) = mpsc::sync_channel(3);
        let mut stdin = running.child.take_stdin()?;
        let sender = events.clone();
        running.start("worker-input", move || {
            let result = write(&mut *stdin);
            drop(stdin);
            let _ = sender.send(Event::Input(result));
        })?;
        let mut stdout = running.child.take_stdout()?;
        let sender = events.clone();
        running.start("worker-output", move || {
            let result = read(&mut *stdout);
            let _ = sender.send(Event::Output(result));
        })?;
        let stderr = running.child.take_stderr()?;
        running.start("worker-errors", move || {
            let mut errors = Vec::new();
            let result = stderr
                .take(MAX_DIAGNOSTIC_BYTES as u64 + 1)
                .read_to_end(&mut errors)
                .map_err(|error| CompileError::Protocol(format!("Worker stderr failed: {error}")))
                .and({
                    if errors.len() > MAX_DIAGNOSTIC_BYTES {
                        Err(CompileError::OutputLimit)
                    } else {
                        Ok(())
                    }
                });
            let _ = events.send(Event::Stderr(result));
        })?;
        let mut complete = 0;
        let mut output = None;
        let result = loop {
            if let Err(error) = self.check_budget(cancel, deadline) {
                break Err(error);
            }
            let observation = running.child.poll()?;
            if observation.cpu_limit_exceeded {
                break Err(CompileError::ResourceLimit);
            }
            // Read the bounded result even if the worker has already exited.
            // Exit status is still required; a partial result is never accepted.
            match received.recv_timeout(POLL_INTERVAL) {
                Ok(event) => {
                    complete += 1;
                    match event {
                        Event::Input(Err(error)) | Event::Stderr(Err(error)) => break Err(error),
                        Event::Output(Err(error)) => break Err(error),
                        Event::Output(Ok(result)) => output = Some(result),
                        _ => {}
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) if complete < 3 => {
                    break Err(CompileError::WorkerFailed(
                        "Worker transport stopped".into(),
                    ));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {}
            }
            if observation.exited && complete == 3 {
                if observation.exit_code != Some(0) {
                    break Err(CompileError::WorkerFailed(
                        "Worker process exited unsuccessfully".into(),
                    ));
                }
                break output
                    .take()
                    .ok_or_else(|| CompileError::Protocol("Worker returned no result".into()));
            }
        };
        running.finish()?;
        self.check_budget(cancel, deadline)?;
        result
    }
    /// Whether `data` is a static SVG, decided in a confined worker. A full pool
    /// answers [`CompileError::Busy`] at once.
    #[cfg(any(feature = "serve", test))]
    pub fn validate_svg(
        &self,
        data: impl AsRef<[u8]> + Send + 'static,
        cancel: CancelSignal,
    ) -> Result<bool, CompileError> {
        if data.as_ref().len() > crate::compiler_process::MAX_SVG_BYTES {
            return Err(CompileError::InputLimit);
        }
        let permit = self.try_reserve()?;
        let deadline = Instant::now() + self.0.timeout;
        self.exchange(
            &permit,
            deadline,
            &cancel,
            move |mut stdin| protocol::write_svg_request(&mut stdin, data.as_ref()),
            |mut stdout| protocol::read_svg_verdict(&mut stdout),
        )
    }
    /// Cleans an uploaded image in a confined worker. A full pool answers
    /// [`CompileError::Busy`] at once.
    #[cfg(any(feature = "serve", test))]
    pub fn clean_image(
        &self,
        data: impl AsRef<[u8]> + Send + 'static,
        filename: &str,
        cancel: CancelSignal,
    ) -> Result<CleanOutcome, CompileError> {
        raster::check_clean_request(filename, data.as_ref())?;
        let permit = self.try_reserve()?;
        let deadline = Instant::now() + self.0.timeout;
        let filename = filename.to_owned();
        self.exchange(
            &permit,
            deadline,
            &cancel,
            move |mut stdin| raster::write_clean_request(&mut stdin, &filename, data.as_ref()),
            |mut stdout| raster::read_clean_outcome(&mut stdout),
        )
    }
    /// A WebP variant of `source` at `quality`, made in a confined worker, or
    /// the reason the worker made none. A variant that does not start like a
    /// WebP file is a [`CompileError::Protocol`]. A full pool answers
    /// [`CompileError::Busy`] at once.
    #[cfg(any(feature = "serve", test))]
    pub fn webp_variant(
        &self,
        source: impl AsRef<[u8]> + Send + 'static,
        quality: f32,
        cancel: CancelSignal,
    ) -> Result<WebpOutcome, CompileError> {
        raster::check_webp_request(quality, source.as_ref())?;
        let permit = self.try_reserve()?;
        let deadline = Instant::now() + self.0.timeout;
        let outcome = self.exchange(
            &permit,
            deadline,
            &cancel,
            move |mut stdin| raster::write_webp_request(&mut stdin, quality, source.as_ref()),
            |mut stdout| raster::read_webp_outcome(&mut stdout),
        )?;
        if let WebpOutcome::Variant(webp) = &outcome {
            raster::check_webp_variant(webp)?;
        }
        Ok(outcome)
    }
    /// Draws a build's social card in a confined worker, waiting for a free
    /// permit as [`Self::reserve_waiting`] does. A card that is not a PNG of
    /// the social card size is a [`CompileError::Protocol`].
    pub fn render_card(
        &self,
        request: CardRequest,
        cancel: CancelSignal,
    ) -> Result<CardOutcome, CompileError> {
        raster::check_card_request(&request)?;
        let permit = self.reserve_waiting(&cancel)?;
        let deadline = Instant::now() + self.0.timeout;
        let outcome = self.exchange(
            &permit,
            deadline,
            &cancel,
            move |mut stdin| raster::write_card_request(&mut stdin, &request),
            |mut stdout| raster::read_card_outcome(&mut stdout),
        )?;
        if let CardOutcome::Drawn { png, .. } = &outcome {
            raster::check_card_png(png)?;
        }
        Ok(outcome)
    }
    fn check_budget(&self, cancel: &CancelSignal, deadline: Instant) -> Result<(), CompileError> {
        if cancel.is_cancelled() || self.0.shutdown.load(Ordering::Acquire) {
            return Err(CompileError::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(CompileError::Deadline);
        }
        Ok(())
    }
}

enum Event<T> {
    Input(Result<(), CompileError>),
    Output(Result<T, CompileError>),
    Stderr(Result<(), CompileError>),
}

struct Running {
    child: OwnedProcess,
    threads: Vec<JoinHandle<()>>,
}
impl Running {
    fn start(
        &mut self,
        name: &str,
        work: impl FnOnce() + Send + 'static,
    ) -> Result<(), CompileError> {
        self.threads.push(
            std::thread::Builder::new()
                .name(name.into())
                .spawn(work)
                .map_err(|error| {
                    CompileError::WorkerFailed(format!("Cannot start worker transport: {error}"))
                })?,
        );
        Ok(())
    }
    fn finish(&mut self) -> Result<(), CompileError> {
        self.child.terminate_and_reap()?;
        let mut panicked = false;
        for thread in self.threads.drain(..) {
            panicked |= thread.join().is_err();
        }
        if panicked {
            return Err(CompileError::WorkerFailed(
                "Worker transport panicked".into(),
            ));
        }
        Ok(())
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        // A failure to kill must not recycle the permit or detach pipe threads.
        // Abort is the last resort: Windows closes the private kill-on-close
        // job and Linux delivers the configured parent-death signal.
        if let Err(error) = self.child.terminate_and_reap() {
            eprintln!("Worker cleanup failed: {error}");
            std::process::abort();
        }
        for thread in self.threads.drain(..) {
            if thread.join().is_err() {
                eprintln!("Worker transport panicked during cleanup");
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/supervisor.rs"]
mod tests;
