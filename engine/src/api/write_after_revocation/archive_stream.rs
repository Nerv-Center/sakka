//! A media archive download across a loss of access.
//!
//! `POST /admin/media/download-zip` checks the request before the response
//! starts, then writes the archive one file at a time while the client reads
//! it; the writer waits once a few chunks wait for the client. Each test asks
//! for an archive of `FILES` files the site admin uploaded in a public space,
//! large enough that most of it is still unwritten after the first chunk,
//! reads one chunk, takes the admin's access away through the real route,
//! waits `AFTER_LOSS`, and reads the rest. The response must end, or end
//! with an error, before the last file's entry arrives. A failing test means
//! an account that no longer has administrator access keeps receiving files
//! from an archive it asked for before.

use crate::api::write_after_revocation::access_loss::{AccessLoss, lose_access};
use crate::api::write_after_revocation::world::{Actor, PUBLIC_SPACE, World};
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use std::time::Duration;
use tokio::time::Instant;
use tower::ServiceExt;

/// The site admin that uploads the files, asks for the archive and loses
/// access.
const ADMIN: Actor = Actor::Admin;
/// How many files the archive holds.
const FILES: usize = 8;
/// The size of each file. The archive sends chunks of 64 KiB and its writer
/// waits once 4 of them wait for the client, so after one chunk is read at
/// most about 384 KiB of the archive exists: inside the second file.
const FILE_BYTES: usize = 300 * 1024;
/// How long after the loss the rest of the archive is read.
const AFTER_LOSS: Duration = Duration::from_millis(1500);
/// How long the first chunk may take.
const FIRST_CHUNK_LIMIT: Duration = Duration::from_secs(10);
/// How long the rest of the archive may take. A response still open and
/// silent at this point has not delivered the last file.
const REST_LIMIT: Duration = Duration::from_secs(30);
/// The signature that starts each file's local header in a ZIP archive.
const LOCAL_HEADER: &[u8] = b"PK\x03\x04";

/// The stored name of file `index`, in `PUBLIC_SPACE`.
fn filename(index: usize) -> String {
    format!("{PUBLIC_SPACE}/archive-file-{index:02}.bin")
}

/// The name file `index` has inside the archive: its last path segment.
fn entry_name(index: usize) -> String {
    format!("archive-file-{index:02}.bin")
}

/// `FILE_BYTES` bytes that deflate cannot shrink, different for each `seed`.
fn incompressible(seed: u64) -> Vec<u8> {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut bytes = Vec::with_capacity(FILE_BYTES);
    while bytes.len() < FILE_BYTES {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        bytes.extend_from_slice(&state.to_le_bytes());
    }
    bytes.truncate(FILE_BYTES);
    bytes
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn count(haystack: &[u8], needle: &[u8]) -> usize {
    haystack
        .windows(needle.len())
        .filter(|window| *window == needle)
        .count()
}

/// How reading the rest of the archive ended.
enum Rest {
    Ended,
    Failed(String),
    StillOpen,
}

impl Rest {
    fn describe(&self) -> String {
        match self {
            Rest::Ended => "the body ended".to_owned(),
            Rest::Failed(error) => format!("the body failed: {error}"),
            Rest::StillOpen => format!("the body was still open after {REST_LIMIT:?}"),
        }
    }
}

async fn check(loss: AccessLoss) {
    let world = World::build().await;
    for index in 1..=FILES {
        world
            .seed_media(
                &filename(index),
                &incompressible(index as u64),
                "application/octet-stream",
                ADMIN,
            )
            .await;
    }
    let admin = world.account(ADMIN).clone();
    let revoker = world.account(Actor::Revoker).clone();
    let (credential, value) = admin.credential_header(loss.credential());
    let filenames: Vec<String> = (1..=FILES).map(filename).collect();
    let request = Request::builder()
        .method("POST")
        .uri("/admin/media/download-zip")
        .header(credential, value)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::json!({ "filenames": filenames }).to_string(),
        ))
        .expect("archive request");
    let response = world.app.clone().oneshot(request).await.expect("router");
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "the archive did not start for {ADMIN:?} with its {}",
        loss.credential().name()
    );
    let mut body = response.into_body();

    let mut received = Vec::new();
    match tokio::time::timeout(FIRST_CHUNK_LIMIT, body.frame()).await {
        Ok(Some(Ok(frame))) => match frame.into_data() {
            Ok(data) => received.extend_from_slice(&data),
            Err(_) => panic!("the archive's first frame held no data"),
        },
        Ok(Some(Err(error))) => panic!("the archive failed before the loss: {error}"),
        Ok(None) => panic!("the archive ended before the loss"),
        Err(_) => panic!("the archive sent nothing within {FIRST_CHUNK_LIMIT:?}"),
    }
    let last = entry_name(FILES);
    assert!(
        !contains(&received, last.as_bytes()),
        "the first chunk already holds {last}; the files are too small for this check"
    );

    let how = lose_access(&world.app, loss, &admin, &revoker.session)
        .await
        .unwrap_or_else(|error| panic!("{} failed: {error}", loss.name()));
    tokio::time::sleep(AFTER_LOSS).await;

    let deadline = Instant::now() + REST_LIMIT;
    let rest = loop {
        match tokio::time::timeout_at(deadline, body.frame()).await {
            Err(_) => break Rest::StillOpen,
            Ok(None) => break Rest::Ended,
            Ok(Some(Err(error))) => break Rest::Failed(error.to_string()),
            Ok(Some(Ok(frame))) => {
                if let Ok(data) = frame.into_data() {
                    received.extend_from_slice(&data);
                }
            }
        }
    };
    let headers = count(&received, LOCAL_HEADER);
    assert!(
        !contains(&received, last.as_bytes()),
        "{ADMIN:?} lost access ({how}), and the archive it asked for before still delivered \
         {last}: {} bytes, {headers} of {FILES} file headers, then {}",
        received.len(),
        rest.describe()
    );
}

#[tokio::test]
async fn an_admin_archive_download_ends_once_the_account_is_disabled() {
    check(AccessLoss::AccountDisabled).await;
}

#[tokio::test]
async fn an_admin_archive_download_ends_once_the_admin_role_is_removed() {
    check(AccessLoss::AdminRoleRemoved).await;
}

#[tokio::test]
async fn an_admin_archive_download_ends_once_its_session_signs_out() {
    check(AccessLoss::SignedOut).await;
}

#[tokio::test]
async fn an_admin_archive_download_ends_once_its_personal_token_is_revoked() {
    check(AccessLoss::TokenRevoked).await;
}
