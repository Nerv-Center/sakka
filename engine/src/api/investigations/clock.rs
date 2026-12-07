//! Wall-clock seconds for grant deadlines. Tests can script the readings of
//! one runtime to step the clock backwards.

/// The current Unix time in seconds. In tests, the next reading scripted for
/// the current runtime comes first.
pub(super) fn now_seconds() -> i64 {
    #[cfg(test)]
    if let Some(seconds) = scripted::next() {
        return seconds;
    }
    sakka_content::dates::now_seconds()
}

#[cfg(test)]
pub(super) mod scripted {
    use std::collections::{HashMap, VecDeque};
    use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

    type Readings = HashMap<tokio::runtime::Id, VecDeque<i64>>;

    static READINGS: OnceLock<Mutex<Readings>> = OnceLock::new();

    fn readings() -> MutexGuard<'static, Readings> {
        READINGS
            .get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Return `seconds`, in order, from the next calls to `now_seconds` on
    /// the current runtime. Later calls read the system clock again.
    pub(crate) fn script(seconds: impl IntoIterator<Item = i64>) {
        let runtime = tokio::runtime::Handle::current().id();
        readings().insert(runtime, seconds.into_iter().collect());
    }

    pub(super) fn next() -> Option<i64> {
        let runtime = tokio::runtime::Handle::try_current().ok()?.id();
        let mut readings = readings();
        let queue = readings.get_mut(&runtime)?;
        let seconds = queue.pop_front();
        if queue.is_empty() {
            readings.remove(&runtime);
        }
        seconds
    }
}
