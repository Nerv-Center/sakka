//! A media delete whose account is deleted after its claim was taken.
//!
//! The claim authorizes the delete, and the stored bytes are removed before
//! the metadata transaction. An account delete that commits in that window
//! must not stop the metadata delete: its audit row names no account, as
//! `ON DELETE SET NULL` would have left any earlier row of that account.

use super::{BulkDeleteRequest, bulk_delete, delete};
use crate::api::auth::AuthUser;
use crate::api::auth::credential_race_tests::install;
use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use std::sync::Arc;

const FLOW: &str = "media-delete-metadata";

pub(super) struct Setup {
    pub(super) state: Arc<crate::serve::AppState>,
    pub(super) user: AuthUser,
    pub(super) filename: &'static str,
    _tmp: tempfile::TempDir,
}

/// A user, and a stored public file it uploaded, with its media row.
pub(super) async fn setup(
    username: &str,
    role: sakka_db::users::Role,
    filename: &'static str,
) -> Setup {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title='Media test'\nbase_url='http://localhost'\n",
    )
    .unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    let id = sakka_db::users::create(&state.pool, username, "*", role)
        .await
        .unwrap();
    let contents = b"account delete media";
    state
        .backend("local")
        .unwrap()
        .upload(filename, contents, "image/png")
        .await
        .unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: filename.into(),
            content_type: "image/png".into(),
            size: contents.len() as i64,
            sha256: "account-delete".into(),
            uploaded_at: 1,
            uploaded_by: Some(id),
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    let user = AuthUser {
        id,
        username: username.into(),
        role: role.to_string(),
    };
    Setup {
        state,
        user,
        filename,
        _tmp: tmp,
    }
}

impl Setup {
    /// Wait for the request to reach its metadata transaction, delete the
    /// account, then let the request go on.
    async fn delete_account_at_gate(
        &self,
        started: tokio::sync::oneshot::Receiver<()>,
        resume: tokio::sync::oneshot::Sender<()>,
    ) {
        started
            .await
            .expect("the delete reached its metadata transaction");
        sakka_db::users::delete(&self.state.pool, self.user.id)
            .await
            .unwrap();
        resume.send(()).unwrap();
    }

    /// The media row is gone and its one audit row names no account.
    async fn assert_deleted_without_actor(&self) {
        assert!(
            sakka_db::media::find(&self.state.pool, self.filename)
                .await
                .unwrap()
                .is_none(),
            "the media row was left behind"
        );
        let rows = sakka_db::audit::list_for_resource(&self.state.pool, "media", self.filename)
            .await
            .unwrap();
        let actors: Vec<_> = rows
            .iter()
            .map(|row| (row.action.as_str(), row.user_id))
            .collect();
        assert_eq!(actors, [(sakka_db::audit::actions::MEDIA_DELETE, None)]);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn media_delete_finishes_when_its_account_is_deleted_after_the_claim() {
    let setup = setup(
        "deleted-owner",
        sakka_db::users::Role::User,
        "account-delete.png",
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
    setup.delete_account_at_gate(started, resume).await;
    let response = request.await.unwrap();
    assert!(
        response.is_ok(),
        "{:?}",
        response.err().map(|error| error.0)
    );
    setup.assert_deleted_without_actor().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bulk_media_delete_finishes_when_its_account_is_deleted_after_the_claim() {
    let setup = setup(
        "deleted-admin",
        sakka_db::users::Role::Admin,
        "account-bulk-delete.png",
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
    setup.delete_account_at_gate(started, resume).await;
    let response = request
        .await
        .unwrap()
        .unwrap_or_else(|error| panic!("bulk delete failed: {:?}", error.0));
    assert_eq!(response.status, axum::http::StatusCode::OK);
    let response = response.body;
    assert_eq!(response.deleted, [setup.filename]);
    setup.assert_deleted_without_actor().await;
}
