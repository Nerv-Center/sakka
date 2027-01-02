//! What the server log says when a request cannot open the lock of the project.

use crate::api::media::operations;
use crate::log_capture::LogCapture;
use crate::mutation_store::recovery;
use rustix::thread::{CapabilitySet, capabilities, set_capabilities};
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;

/// Runs `work` in a thread for which the mode of a file counts, also if it is
/// root's. Linux keeps this right for each thread, and a new thread gets those
/// of the thread that starts it.
fn without_right_to_ignore_modes(work: impl FnOnce() + Send) {
    std::thread::scope(|scope| {
        let limited = scope.spawn(|| {
            let mut rights = capabilities(None).unwrap();
            let ignores_modes = CapabilitySet::DAC_OVERRIDE | CapabilitySet::DAC_READ_SEARCH;
            rights.effective.remove(ignores_modes);
            set_capabilities(None, rights).unwrap();
            work();
        });
        limited.join().unwrap();
    });
}

async fn each_way_to_open_the_lock_logs_the_reason(project: &std::path::Path) {
    let pool = sakka_db::test_support::concurrent_pool(project).await;
    let state = crate::serve::test_app_state(project, pool.clone()).await;
    drop(recovery::acquire(project, &pool).await.ok().unwrap());
    let lock = project.join(".sakka-mutations").join("writer.lock");
    fs::set_permissions(&lock, Permissions::from_mode(0o000)).unwrap();

    for way in ["write", "read", "media"] {
        let logs = LogCapture::start();
        let error = match way {
            "write" => recovery::acquire(project, &pool).await.err(),
            "read" => recovery::read(project, &pool).await.err(),
            _ => operations::lease(&state).await.err(),
        };

        let logged = logs.text();
        assert!(logged.contains(lock.to_str().unwrap()), "{way}: {logged}");
        assert!(logged.contains("Permission denied"), "{way}: {logged}");
        let answer = error.unwrap().1;
        assert!(!answer.contains("writer.lock"), "{way}: {answer}");
    }
}

#[test]
fn the_log_has_the_path_of_a_lock_that_cannot_be_opened_and_the_reason() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path().canonicalize().unwrap();
    without_right_to_ignore_modes(|| {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(each_way_to_open_the_lock_logs_the_reason(&project));
    });
}
