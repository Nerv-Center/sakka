//! Media writes whose request is dropped between the storage step and the
//! metadata commit.
//!
//! A route timeout or a client disconnect drops the handler future. Once the
//! stored bytes are deleted or renamed, the metadata commit that resolves the
//! filename claims must still run, or the claims are left unverified and the
//! names stay blocked for every reader.

use super::account_delete_tests::{Setup, setup};
use super::move_ops::{BulkMoveRequest, MoveMediaRequest};
use super::{BulkDeleteRequest, bulk_delete, bulk_move, delete, move_file};
use crate::api::auth::credential_race_tests::install;
use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use sakka_db::test_support::HANG_LIMIT;
use std::time::Duration;

/// Wait at the metadata pause, drop the request there, then let any work
/// still waiting at the pause go on.
async fn drop_at_metadata<T: Send + 'static>(
    request: tokio::task::JoinHandle<T>,
    started: tokio::sync::oneshot::Receiver<()>,
    resume: tokio::sync::oneshot::Sender<()>,
) {
    tokio::time::timeout(HANG_LIMIT, started)
        .await
        .expect("the request must reach its metadata transaction")
        .unwrap();
    request.abort();
    assert!(request.await.is_err_and(|error| error.is_cancelled()));
    let _ = resume.send(());
}

/// What the database and the store hold for one filename.
#[derive(Debug, PartialEq)]
struct Name {
    row: bool,
    stored: bool,
    blocked: bool,
}

const GONE: Name = Name {
    row: false,
    stored: false,
    blocked: false,
};

const PRESENT: Name = Name {
    row: true,
    stored: true,
    blocked: false,
};

async fn observe(setup: &Setup, name: &str) -> Name {
    let pool = &setup.state.pool;
    Name {
        row: sakka_db::media::find(pool, name).await.unwrap().is_some(),
        stored: setup
            .state
            .backend("local")
            .unwrap()
            .get(name)
            .await
            .is_ok(),
        blocked: sakka_db::media::uploads::read_blocked(pool, name)
            .await
            .unwrap(),
    }
}

/// Wait until every name is in its expected state. The work the dropped
/// request started may still be finishing.
async fn assert_settled(setup: &Setup, expected: &[(&str, Name)]) {
    let deadline = tokio::time::Instant::now() + HANG_LIMIT;
    loop {
        let mut observed = Vec::new();
        for (name, _) in expected {
            observed.push((*name, observe(setup, name).await));
        }
        if observed
            .iter()
            .zip(expected)
            .all(|((_, seen), (_, wanted))| seen == wanted)
        {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "after the dropped request: {observed:?}"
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
    let (started, resume) = install("media-delete-metadata", &setup.user.username);
    let request = tokio::spawn(delete(
        State(setup.state.clone()),
        Extension(setup.user.clone()),
        headers,
        Path(setup.filename.into()),
    ));
    drop_at_metadata(request, started, resume).await;
    assert_settled(&setup, &[(setup.filename, GONE)]).await;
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
    let (started, resume) = install("media-delete-metadata", &setup.user.username);
    let request = tokio::spawn(bulk_delete(
        State(setup.state.clone()),
        Extension(setup.user.clone()),
        headers,
        Json(BulkDeleteRequest {
            filenames: vec![setup.filename.into()],
        }),
    ));
    drop_at_metadata(request, started, resume).await;
    assert_settled(&setup, &[(setup.filename, GONE)]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_move_dropped_after_its_storage_rename_leaves_both_names_usable() {
    let setup = setup(
        "dropped-mover",
        sakka_db::users::Role::Admin,
        "dropped-move.png",
    )
    .await;
    let headers = super::test_session_headers(&setup.state.pool, setup.user.id).await;
    let (started, resume) = install("media-move-metadata", &setup.user.username);
    let request = tokio::spawn(move_file(
        State(setup.state.clone()),
        Extension(setup.user.clone()),
        headers,
        Json(MoveMediaRequest {
            from: setup.filename.into(),
            to: "dropped-moved.png".into(),
        }),
    ));
    drop_at_metadata(request, started, resume).await;
    assert_settled(
        &setup,
        &[(setup.filename, GONE), ("dropped-moved.png", PRESENT)],
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bulk_move_dropped_after_its_storage_renames_leaves_both_names_usable() {
    let setup = setup(
        "dropped-bulk-mover",
        sakka_db::users::Role::Admin,
        "dropped-bulk-move.png",
    )
    .await;
    let pool = &setup.state.pool;
    crate::api::rbac_http_test::seed_space(pool, &setup.state.project_dir, "news", "public").await;
    crate::api::rbac_http_test::grant_space_role(pool, setup.user.id, "news", "author").await;
    let headers = super::test_session_headers(pool, setup.user.id).await;
    let (started, resume) = install("media-bulk-move-metadata", &setup.user.username);
    let request = tokio::spawn(bulk_move(
        State(setup.state.clone()),
        Extension(setup.user.clone()),
        headers,
        Json(BulkMoveRequest {
            filenames: vec![setup.filename.into()],
            target_space: "news".into(),
        }),
    ));
    drop_at_metadata(request, started, resume).await;
    assert_settled(
        &setup,
        &[
            (setup.filename, GONE),
            ("news/dropped-bulk-move.png", PRESENT),
        ],
    )
    .await;
}
