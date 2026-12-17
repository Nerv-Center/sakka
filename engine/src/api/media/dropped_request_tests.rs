//! Media deletes whose request is dropped after the stored bytes are gone.
//!
//! A route timeout or a client disconnect drops the handler future. Once the
//! storage delete is done, the metadata commit that resolves the filename
//! claim must still run, or the claim is left unverified and the name stays
//! blocked for every reader.

use super::account_delete_tests::{Setup, setup};
use super::{BulkDeleteRequest, bulk_delete, delete};
use crate::api::auth::credential_race_tests::install;
use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use std::time::Duration;

const FLOW: &str = "media-delete-metadata";

/// Wait at the metadata pause, drop the request there, then let any work
/// still waiting at the pause go on.
async fn drop_at_metadata<T: Send + 'static>(
    request: tokio::task::JoinHandle<T>,
    started: tokio::sync::oneshot::Receiver<()>,
    resume: tokio::sync::oneshot::Sender<()>,
) {
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("the delete must reach its metadata transaction")
        .unwrap();
    request.abort();
    assert!(request.await.unwrap_err().is_cancelled());
    let _ = resume.send(());
}

/// The media row and the stored bytes are gone and no claim blocks the name.
async fn assert_deleted_and_usable(setup: &Setup) {
    let pool = &setup.state.pool;
    let backend = setup.state.backend("local").unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let row = sakka_db::media::find(pool, setup.filename).await.unwrap();
        let blocked = sakka_db::media::uploads::read_blocked(pool, setup.filename)
            .await
            .unwrap();
        let stored = backend.get(setup.filename).await.is_ok();
        if row.is_none() && !blocked && !stored {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "after the dropped delete: media row present {}, name blocked {blocked}, bytes stored {stored}",
            row.is_some()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_media_delete_dropped_after_its_storage_delete_leaves_the_name_usable() {
    let setup = setup(
        "dropped-owner",
        sakka_db::users::Role::User,
        "dropped-delete.png",
    )
    .await;
    let headers = super::test_session_headers(&setup.state.pool, setup.user.id).await;
    let (started, resume) = install(FLOW, &setup.user.username);
    let request = tokio::spawn(delete(
        State(setup.state.clone()),
        Extension(setup.user.clone()),
        headers,
        Path(setup.filename.into()),
    ));
    drop_at_metadata(request, started, resume).await;
    assert_deleted_and_usable(&setup).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bulk_delete_dropped_after_its_storage_delete_leaves_the_name_usable() {
    let setup = setup(
        "dropped-admin",
        sakka_db::users::Role::Admin,
        "dropped-bulk-delete.png",
    )
    .await;
    let headers = super::test_session_headers(&setup.state.pool, setup.user.id).await;
    let (started, resume) = install(FLOW, &setup.user.username);
    let request = tokio::spawn(bulk_delete(
        State(setup.state.clone()),
        Extension(setup.user.clone()),
        headers,
        Json(BulkDeleteRequest {
            filenames: vec![setup.filename.into()],
        }),
    ));
    drop_at_metadata(request, started, resume).await;
    assert_deleted_and_usable(&setup).await;
}
