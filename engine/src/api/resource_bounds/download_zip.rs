//! `POST /admin/media/download-zip` with large files: the server's memory and
//! its async thread while it builds the archive.

use super::support::{
    Instance, MEMORY_BUDGET, MIB, alone, incompressible, json_request, peak_growth, probe_while,
    send,
};
use axum::http::StatusCode;

const FILES: usize = 20;
const FILE_BYTES: usize = 8 * 1024 * 1024;

async fn seeded() -> (Instance, serde_json::Value) {
    let instance = Instance::build().await;
    let mut names = Vec::new();
    for index in 0..FILES {
        let name = format!("archive-{index}.bin");
        instance
            .seed_media(
                &name,
                &incompressible(FILE_BYTES, index as u64 + 1),
                "application/octet-stream",
            )
            .await;
        names.push(name);
    }
    (instance, serde_json::json!({ "filenames": names }))
}

#[tokio::test]
async fn an_archive_of_large_files_leaves_server_memory_flat() {
    if !alone(
        module_path!(),
        "an_archive_of_large_files_leaves_server_memory_flat",
    ) {
        return;
    }
    let (instance, body) = seeded().await;
    let (growth, answer) = peak_growth(send(
        &instance.app,
        json_request(&instance.admin, "POST", "/admin/media/download-zip", &body),
    ))
    .await;
    eprintln!(
        "{FILES} files of {} MiB: status {}, archive {} bytes, peak memory grew by {} MiB",
        FILE_BYTES as u64 / MIB,
        answer.status,
        answer.length,
        growth / MIB
    );
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.start);
    assert!(
        answer.length >= (FILES * FILE_BYTES) as u64,
        "archive of {} bytes",
        answer.length
    );
    assert!(
        growth < MEMORY_BUDGET,
        "peak memory grew by {} MiB for a {} MiB archive",
        growth / MIB,
        answer.length / MIB
    );
}

#[tokio::test]
async fn an_archive_of_large_files_leaves_the_server_answering() {
    let (instance, body) = seeded().await;
    let probed = probe_while(
        &instance.app,
        json_request(&instance.admin, "POST", "/admin/media/download-zip", &body),
    )
    .await;
    eprintln!(
        "{FILES} files of {} MiB: status {}, took {:?}, probe answered {:?} late",
        FILE_BYTES as u64 / MIB,
        probed.answer.status,
        probed.took,
        probed.probe_late
    );
    assert_eq!(
        probed.answer.status,
        StatusCode::OK,
        "{}",
        probed.answer.start
    );
    assert!(
        !probed.stalled(),
        "the archive held the runtime thread {:?} of its {:?}",
        probed.thread_held,
        probed.took
    );
}

/// The whole response body, or the error that ended it.
async fn body_of(
    app: &axum::Router,
    request: axum::http::Request<axum::body::Body>,
) -> (StatusCode, Result<Vec<u8>, String>) {
    use http_body_util::BodyExt;
    use tower::ServiceExt;
    let response = app.clone().oneshot(request).await.expect("router");
    let status = response.status();
    let mut body = response.into_body();
    let mut bytes = Vec::new();
    while let Some(frame) = body.frame().await {
        match frame {
            Ok(frame) => {
                if let Some(data) = frame.data_ref() {
                    bytes.extend_from_slice(data);
                }
            }
            Err(error) => return (status, Err(error.to_string())),
        }
    }
    (status, Ok(bytes))
}

#[tokio::test]
async fn an_archive_holds_each_file_under_its_last_path_segment() {
    let instance = Instance::build().await;
    let large = incompressible(FILE_BYTES, 7);
    let files = [
        ("first.bin", b"first file".to_vec()),
        ("rb-public/second.bin", large),
        ("rb-public/third.bin", b"third file".to_vec()),
    ];
    for (name, bytes) in &files {
        instance
            .seed_media(name, bytes, "application/octet-stream")
            .await;
    }
    let names: Vec<_> = files.iter().map(|(name, _)| *name).collect();
    let (status, body) = body_of(
        &instance.app,
        json_request(
            &instance.admin,
            "POST",
            "/admin/media/download-zip",
            &serde_json::json!({ "filenames": names }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let body = body.expect("a complete archive");
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(body)).expect("a valid archive");
    assert_eq!(archive.len(), files.len());
    for (name, bytes) in &files {
        let last = name.rsplit('/').next().expect("a name");
        let mut entry = archive.by_name(last).expect("the file in the archive");
        let mut read = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut read).expect("read the file");
        assert!(read == *bytes, "{name} came back changed");
    }
}

#[tokio::test]
async fn files_sharing_a_last_path_segment_are_refused() {
    let instance = Instance::build().await;
    for name in ["same.bin", "rb-public/same.bin"] {
        instance
            .seed_media(name, b"same", "application/octet-stream")
            .await;
    }
    let (status, body) = body_of(
        &instance.app,
        json_request(
            &instance.admin,
            "POST",
            "/admin/media/download-zip",
            &serde_json::json!({ "filenames": ["same.bin", "rb-public/same.bin"] }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body:?}");
}

/// A file whose bytes are gone once the archive has started must not leave
/// the client a complete archive without it.
#[tokio::test]
async fn a_file_that_cannot_be_read_never_yields_a_complete_archive() {
    let instance = Instance::build().await;
    for name in ["kept.bin", "gone.bin"] {
        instance
            .seed_media(name, b"bytes", "application/octet-stream")
            .await;
    }
    let directory = instance
        .state
        .backend("local")
        .and_then(|backend| backend.local_directory().map(std::path::Path::to_path_buf))
        .expect("local media directory");
    std::fs::remove_file(directory.join("gone.bin")).expect("remove the stored bytes");
    let (status, body) = body_of(
        &instance.app,
        json_request(
            &instance.admin,
            "POST",
            "/admin/media/download-zip",
            &serde_json::json!({ "filenames": ["kept.bin", "gone.bin"] }),
        ),
    )
    .await;
    let complete = status == StatusCode::OK
        && body
            .as_ref()
            .is_ok_and(|bytes| zip::ZipArchive::new(std::io::Cursor::new(bytes)).is_ok());
    assert!(!complete, "status {status}, body {body:?}");
}
