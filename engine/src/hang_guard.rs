//! A limit in real time for tests on a paused clock.
//!
//! A paused clock jumps to the next deadline once every task waits. When the
//! code under test has lost its deadline there is none to jump to, and the test
//! would wait without end, also inside `tokio::time::timeout`.

use sakka_db::test_support::HANG_LIMIT;
use std::sync::mpsc::{RecvTimeoutError, channel};

/// Waits for `work`, which a deadline of its own must end, and lets the paused
/// clock jump. Panics after [`HANG_LIMIT`] of real time.
pub(crate) async fn ending<T>(work: impl Future<Output = T>) -> T {
    // Dropped at the end of this function, which ends the thread.
    let (_running, ended) = channel::<()>();
    let (hung, limit) = tokio::sync::oneshot::channel();
    // Not `spawn_blocking`, which would keep the paused clock from jumping.
    std::thread::spawn(move || {
        if ended.recv_timeout(HANG_LIMIT) == Err(RecvTimeoutError::Timeout) {
            let _ = hung.send(());
        }
    });
    tokio::select! {
        biased;
        value = work => value,
        Ok(()) = limit => panic!("nothing ended the wait"),
    }
}
