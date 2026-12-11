//! Collects what `tracing` logs on the current thread, for tests that check a
//! message is written. Lines logged on other threads, such as in
//! `spawn_blocking` work, are not collected. Events that other threads reached
//! first are collected.

use std::sync::{Arc, Mutex, OnceLock};

/// A dispatcher registered for the life of the process, so tracing never sees
/// just one. tracing caches each callsite's interest globally when the
/// callsite is first reached. While a single dispatcher is registered it asks
/// only the default of the thread that reached the callsite, so one first
/// reached on a thread without a capture, such as a parallel test, stays
/// disabled for every capture afterwards. With two or more registered it
/// combines all their answers, and each event is then checked against its own
/// thread's subscriber.
static SECOND_DISPATCHER: OnceLock<tracing::Dispatch> = OnceLock::new();

#[derive(Clone, Default)]
struct Buffer(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Buffer {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .map_err(|_| std::io::Error::other("log buffer poisoned"))?
            .extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Collects log lines from [`LogCapture::start`] until it is dropped.
pub(crate) struct LogCapture {
    buffer: Buffer,
    _guard: tracing::subscriber::DefaultGuard,
}

impl LogCapture {
    pub(crate) fn start() -> Self {
        SECOND_DISPATCHER
            .get_or_init(|| tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default()));
        let buffer = Buffer::default();
        let writer = buffer.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        Self {
            buffer,
            _guard: tracing::subscriber::set_default(subscriber),
        }
    }

    /// The lines collected so far.
    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.buffer.0.lock().expect("log buffer poisoned")).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::LogCapture;

    fn log() {
        tracing::warn!("reached first on another thread");
    }

    #[test]
    fn an_event_first_reached_on_another_thread_is_still_collected() {
        let capture = LogCapture::start();
        // The other thread has no subscriber of its own and reaches the
        // callsite first, so tracing caches the callsite's interest then.
        std::thread::spawn(log).join().unwrap();
        log();
        let text = capture.text();
        assert!(
            text.contains("reached first on another thread"),
            "max level {}: {text:?}",
            tracing::level_filters::LevelFilter::current()
        );
    }
}
