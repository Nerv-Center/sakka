//! What the read access walk and the write-after-revocation suite share to
//! capture a seeded world and make copies of it: copying a project
//! directory, waiting until no site build runs, and refusing a copy made
//! too long after its capture.

/// Longest wait for a background site build before a capture or a snapshot.
pub(super) const BUILD_IDLE_WAIT: std::time::Duration = std::time::Duration::from_secs(120);

/// Copy every directory and file under `source` to `destination`. The
/// mutation store and media locks need private directories in the copy
/// just as in the source. Reject anything other than directories and
/// regular files, including symlinks.
pub(super) fn copy_tree(source: &std::path::Path, destination: &std::path::Path) {
    copy_directory(source, destination, false);
}

fn copy_directory(source: &std::path::Path, destination: &std::path::Path, private: bool) {
    if private {
        crate::project_lock::private_directory(destination).expect("create private directory");
    } else {
        std::fs::create_dir_all(destination).expect("create directory");
    }
    for entry in std::fs::read_dir(source).expect("read directory") {
        let entry = entry.expect("directory entry");
        let target = destination.join(entry.file_name());
        let kind = entry.file_type().expect("entry type");
        if kind.is_dir() {
            let name = entry.file_name();
            let private = private
                || name == crate::project_lock::STORE
                || name == crate::api::media::destination::lease::LOCK_DIRECTORY;
            copy_directory(&entry.path(), &target, private);
        } else if kind.is_file() {
            std::fs::copy(entry.path(), &target).expect("copy file");
            // `posts.file_mtime` holds each post file's modification time,
            // and a sync rereads every file whose time differs. Windows
            // copies keep the time; Unix copies get the current one.
            let modified = entry
                .metadata()
                .expect("file metadata")
                .modified()
                .expect("modification time");
            let copy = std::fs::File::open(&target).expect("open the copy");
            if copy.metadata().and_then(|meta| meta.modified()).ok() != Some(modified) {
                copy.set_modified(modified)
                    .expect("keep the file's modification time");
            }
        } else {
            panic!(
                "{} is neither a file nor a directory",
                entry.path().display()
            );
        }
    }
}

/// Wait until no site build is running in `state`. Every commit a handler
/// queues is awaited before it answers, so none is pending either.
pub(super) async fn wait_for_builds(state: &crate::serve::AppState) {
    tokio::time::timeout(BUILD_IDLE_WAIT, state.build_queue.idle())
        .await
        .unwrap_or_else(|_| panic!("a site build was still running after {BUILD_IDLE_WAIT:?}"));
}

/// Panic when a copy of a captured world is made `age` after the capture
/// and that is more than `limit`. Rows keep the time they were written, so
/// time-limited state a setup wrote would expire during the run.
pub(super) fn check_capture_age(age: std::time::Duration, limit: std::time::Duration) {
    assert!(
        age <= limit,
        "restoring a world captured {}s ago, over the {}s limit: time-limited state its \
         setup wrote would expire during the run",
        age.as_secs(),
        limit.as_secs()
    );
}

#[tokio::test]
async fn copied_media_lock_directory_accepts_a_writer() {
    use crate::api::media::destination::lease::{DestinationLease, LOCK_DIRECTORY};

    let original = tempfile::tempdir().unwrap();
    let copy = tempfile::tempdir().unwrap();
    drop(
        DestinationLease::shared(original.path(), "local")
            .await
            .unwrap(),
    );
    copy_tree(original.path(), copy.path());
    assert!(copy.path().join(LOCK_DIRECTORY).is_dir());
    let _writer = DestinationLease::shared(copy.path(), "local")
        .await
        .unwrap();
}
