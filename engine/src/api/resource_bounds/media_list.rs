//! `GET /media` over a large media folder: the time, the response size, the
//! server's memory and its async thread.

use super::support::{
    Instance, MEMORY_BUDGET, MIB, PUBLIC_SPACE, alone, peak_growth, probe_while, request, send,
};
use axum::body::Body;
use axum::http::StatusCode;

/// At 20,000 files a debug build held the runtime thread 0.8 to 1.0 s, at the
/// stall budget; the walk costs the same for each file and has no limit.
const FILES: usize = 40_000;

/// An instance whose `local` media folder holds [`FILES`] one-byte files:
/// half at the root, a quarter in [`PUBLIC_SPACE`], a quarter under `_meta/`.
/// Files without media rows are listed as well, so none get rows.
async fn seeded() -> Instance {
    let instance = Instance::build().await;
    let root = instance
        .state
        .backend("local")
        .expect("local backend")
        .local_directory()
        .expect("local media folder")
        .to_path_buf();
    let folders = [
        (root.clone(), FILES / 2),
        (root.join(PUBLIC_SPACE), FILES / 4),
        (root.join("_meta").join("rb"), FILES / 4),
    ];
    tokio::task::spawn_blocking(move || {
        for (folder, count) in folders {
            std::fs::create_dir_all(&folder).expect("media folder");
            for index in 0..count {
                std::fs::write(folder.join(format!("listed-{index:05}.png")), b"x")
                    .expect("media file");
            }
        }
    })
    .await
    .expect("seed media files");
    instance
}

#[tokio::test]
async fn listing_a_large_media_folder_leaves_server_memory_flat() {
    if !alone(
        module_path!(),
        "listing_a_large_media_folder_leaves_server_memory_flat",
    ) {
        return;
    }
    let instance = seeded().await;
    let (growth, answer) = peak_growth(send(
        &instance.app,
        request(&instance.author, "GET", "/media", None, Body::empty()),
    ))
    .await;
    eprintln!(
        "{FILES} files: status {}, response {} bytes, peak memory grew by {} MiB",
        answer.status,
        answer.length,
        growth / MIB
    );
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.start);
    assert!(
        growth < MEMORY_BUDGET,
        "peak memory grew by {} MiB",
        growth / MIB
    );
}

#[tokio::test]
async fn listing_a_large_media_folder_leaves_the_server_answering() {
    let instance = seeded().await;
    let probed = probe_while(
        &instance.app,
        request(&instance.author, "GET", "/media", None, Body::empty()),
    )
    .await;
    eprintln!(
        "{FILES} files: status {}, response {} bytes, took {:?}, probe answered {:?} late",
        probed.answer.status, probed.answer.length, probed.took, probed.probe_late
    );
    assert_eq!(
        probed.answer.status,
        StatusCode::OK,
        "{}",
        probed.answer.start
    );
    assert!(
        !probed.stalled(),
        "the listing held the runtime thread {:?} of its {:?}",
        probed.thread_held,
        probed.took
    );
}
