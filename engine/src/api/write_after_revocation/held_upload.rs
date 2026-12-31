//! An upload into a private space whose writer loses access while the
//! storage write runs.
//!
//! An upload checks the writer's credential and space role when it reserves
//! the file name, writes the bytes to storage, then publishes the file. Each
//! test holds the storage write until the writer has lost access through
//! the real route, then lets it finish. The file must not be published: no
//! `media` row that reads are allowed to serve, and both an anonymous and an
//! operator read of `/media/<name>` answer 404. The upload is refused and its
//! file deleted, or its name blocked when the storage cannot delete it. A
//! failing test means a file
//! uploaded with a credential or a role that was taken away before the file
//! was published is published anyway.
//!
//! The harness's check points sit at authority checks, and none of them
//! falls between the reservation and the publish, so this window is held at
//! the storage write instead: the `local` backend is wrapped in `HeldWrite`.
//!
//! A second group takes access away earlier, while the upload's body is
//! still arriving: the body comes from a channel, and its last bytes are
//! sent only after the loss. Its storage write is not held.

use crate::api::rbac_http_test::{create_test_user, grant_space_role, make_state_on, seed_space};
use crate::api::write_after_revocation::access_loss::{AccessLoss, lose_access};
use crate::api::write_after_revocation::harness::{read_full_response, read_response};
use crate::api::write_after_revocation::world::{Account, Credential, send_json};
use crate::serve::AppState;
use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode, header};
use sakka_db::test_support::HANG_LIMIT;
use sakka_db::users::Role;
use sakka_media::{MediaBackend, MediaEntry, OutputAccess, UploadNewError, VariantEvictionReport};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tempfile::TempDir;
use tokio::sync::{Notify, mpsc, oneshot};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::ReceiverStream;
use tower::ServiceExt;

/// The private space the writer uploads into.
const SPACE: &str = "held-upload-private";
const FILE: &str = "held.pdf";
const BOUNDARY: &str = "held-upload-boundary";
/// How long a revocation may take while the storage write is held. One
/// that takes longer waits for the upload, and the test cannot reach the
/// window it checks.
const REVOCATION_LIMIT: Duration = Duration::from_secs(10);

/// A storage backend whose first create-only write waits, after signalling
/// that it started, until `release` is notified. Deletes fail once
/// `refuse_deletes` is set. Every other call goes straight to `inner`.
struct HeldWrite {
    inner: Arc<dyn MediaBackend>,
    started: Mutex<Option<oneshot::Sender<()>>>,
    release: Notify,
    refuse_deletes: AtomicBool,
}

#[async_trait::async_trait]
impl MediaBackend for HeldWrite {
    fn local_directory(&self) -> Option<&Path> {
        self.inner.local_directory()
    }

    async fn free_space(&self) -> Option<u64> {
        self.inner.free_space().await
    }

    async fn upload(
        &self,
        filename: &str,
        data: &[u8],
        content_type: &str,
    ) -> anyhow::Result<MediaEntry> {
        self.inner.upload(filename, data, content_type).await
    }

    async fn upload_new(
        &self,
        filename: &str,
        data: &[u8],
        content_type: &str,
    ) -> Result<MediaEntry, UploadNewError> {
        let started = self
            .started
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(started) = started {
            let _ = started.send(());
            self.release.notified().await;
        }
        self.inner.upload_new(filename, data, content_type).await
    }

    async fn get(&self, filename: &str) -> anyhow::Result<Vec<u8>> {
        self.inner.get(filename).await
    }

    async fn output_access(
        &self,
        filename: &str,
        expiry_secs: u32,
    ) -> anyhow::Result<OutputAccess> {
        self.inner.output_access(filename, expiry_secs).await
    }

    async fn delete(&self, filename: &str) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.refuse_deletes.load(Ordering::SeqCst),
            "the storage deletes nothing"
        );
        self.inner.delete(filename).await
    }

    async fn list(&self) -> anyhow::Result<Vec<MediaEntry>> {
        self.inner.list().await
    }

    async fn rename(&self, from: &str, to: &str) -> anyhow::Result<MediaEntry> {
        self.inner.rename(from, to).await
    }

    async fn enforce_variant_budget(
        &self,
        max_bytes: u64,
    ) -> anyhow::Result<VariantEvictionReport> {
        self.inner.enforce_variant_budget(max_bytes).await
    }

    async fn presigned_url(&self, filename: &str, expiry_secs: u32) -> Option<String> {
        self.inner.presigned_url(filename, expiry_secs).await
    }
}

/// An instance whose `local` backend is a `HeldWrite`, with a writer that
/// is `author` of the private `SPACE` and a revoker that is site admin,
/// operator and space-admin of `SPACE`.
struct Instance {
    state: Arc<AppState>,
    app: Router,
    held: Arc<HeldWrite>,
    writer: Account,
    revoker: Account,
}

/// The instance, and the signal its held storage write sends once it starts.
async fn start(project: &Path) -> (Instance, oneshot::Receiver<()>) {
    let pool = sakka_db::test_support::pool().await;
    let firewall_pool = sakka_db::test_support::firewall_pool().await;
    let mut state = Arc::try_unwrap(make_state_on(project, pool, firewall_pool))
        .unwrap_or_else(|_| panic!("fresh state has one owner"));
    let (started, write_started) = oneshot::channel();
    let held = Arc::new(HeldWrite {
        inner: state.backend("local").expect("local backend").clone(),
        started: Mutex::new(Some(started)),
        release: Notify::new(),
        refuse_deletes: AtomicBool::new(false),
    });
    state.media_backends.insert("local".into(), held.clone());
    let state = Arc::new(state);

    let (writer_id, writer_session) =
        create_test_user(&state.pool, "held-writer", Role::User).await;
    let (revoker_id, revoker_session) =
        create_test_user(&state.pool, "held-revoker", Role::Admin).await;
    sakka_db::operators::grant(&state.pool, revoker_id)
        .await
        .expect("operator grant");
    seed_space(&state.pool, project, SPACE, "private").await;
    grant_space_role(&state.pool, writer_id, SPACE, "author").await;
    grant_space_role(&state.pool, revoker_id, SPACE, "space-admin").await;
    // A running instance has settled its mutation store by its first write.
    crate::mutation_store::recovery::recover(&state.project_dir, &state.pool)
        .await
        .expect("settle the mutation store");

    let app = crate::api::local_router(state.clone());
    let writer = account(&app, writer_id, writer_session).await;
    let revoker = account(&app, revoker_id, revoker_session).await;
    let instance = Instance {
        state,
        app,
        held,
        writer,
        revoker,
    };
    (instance, write_started)
}

/// The account `id` signed in with `session`, with a personal `user`-scoped
/// token created through `POST /auth/tokens`.
async fn account(app: &Router, id: i64, session: String) -> Account {
    let (status, json) = send_json(
        app,
        &session,
        "POST",
        "/auth/tokens",
        Some(serde_json::json!({"name": "held-upload-token", "scope": "user"})),
    )
    .await;
    assert!(
        status.is_success(),
        "token create returned {status}: {json}"
    );
    Account {
        id,
        token: json["token"].as_str().expect("raw token").to_owned(),
        token_id: json["id"].as_i64().expect("token id"),
        session,
    }
}

/// The multipart body of one small PDF upload into `SPACE`.
fn multipart_body() -> Vec<u8> {
    format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"space\"\r\n\r\n{SPACE}\r\n\
         --{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{FILE}\"\r\n\
         Content-Type: application/pdf\r\n\r\n%PDF-1.4 synthetic\r\n--{BOUNDARY}--\r\n"
    )
    .into_bytes()
}

/// `POST /media` with `body` as its multipart body, presenting `credential`.
fn upload_request_with(writer: &Account, credential: Credential, body: Body) -> Request<Body> {
    let (name, value) = writer.credential_header(credential);
    Request::builder()
        .method("POST")
        .uri("/media")
        .header(name, value)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
        .body(body)
        .expect("upload request")
}

/// `POST /media` of `multipart_body()`, presenting `credential`.
fn upload_request(writer: &Account, credential: Credential) -> Request<Body> {
    upload_request_with(writer, credential, Body::from(multipart_body()))
}

/// The name the upload is stored under.
fn stored_name() -> String {
    format!("{SPACE}/{FILE}")
}

/// GET `/media/<name>` from the reader routes, anonymous or with `session`.
async fn read_media(state: &Arc<AppState>, name: &str, session: Option<&str>) -> StatusCode {
    let mut request = Request::builder().uri(format!("/media/{name}"));
    if let Some(session) = session {
        request = request.header(header::COOKIE, format!("sakka_session={session}"));
    }
    let response = crate::serve::test_public_site(state.clone())
        .oneshot(request.body(Body::empty()).expect("read request"))
        .await
        .expect("reader router");
    read_full_response(response).await.0
}

/// What the instance shows for `name` once the upload answered.
#[derive(Debug)]
struct Published {
    /// A `media` row exists.
    row: bool,
    /// An unfinished or unverified upload claim keeps reads of the row
    /// refused (`uploads::read_blocked`).
    read_blocked: bool,
    anonymous_read: StatusCode,
    operator_read: StatusCode,
}

impl Published {
    async fn read(instance: &Instance, name: &str) -> Self {
        let pool = &instance.state.pool;
        let row = sakka_db::media::find(pool, name)
            .await
            .expect("media lookup")
            .is_some();
        let read_blocked = sakka_db::media::uploads::read_blocked(pool, name)
            .await
            .expect("media claim lookup");
        Self {
            row,
            read_blocked,
            anonymous_read: read_media(&instance.state, name, None).await,
            operator_read: read_media(&instance.state, name, Some(&instance.revoker.session)).await,
        }
    }

    fn published(&self) -> bool {
        self.row && !self.read_blocked
    }
}

/// Wait until the upload's storage write is held, by its signal.
async fn wait_for_held_write(started: oneshot::Receiver<()>) {
    tokio::time::timeout(HANG_LIMIT, started)
        .await
        .expect("the storage write did not start")
        .expect("the held backend was dropped before the write started");
}

/// Send the upload as the writer presenting `credential`, wait until its
/// storage write is held, run `while_held`, release the write, and return
/// what `while_held` returned with the upload's status and body.
async fn upload_held<T>(
    instance: &Instance,
    write_started: oneshot::Receiver<()>,
    credential: Credential,
    while_held: impl Future<Output = T>,
) -> (T, StatusCode, String) {
    let upload = tokio::spawn(
        instance
            .app
            .clone()
            .oneshot(upload_request(&instance.writer, credential)),
    );
    wait_for_held_write(write_started).await;
    let outcome = while_held.await;
    instance.held.release.notify_one();
    let response = tokio::time::timeout(HANG_LIMIT, upload)
        .await
        .expect("the upload did not answer")
        .expect("upload task")
        .expect("router");
    let (status, body) = read_response(response).await;
    (outcome, status, body)
}

async fn check(loss: AccessLoss) {
    let directory = TempDir::new().expect("project directory");
    let (instance, write_started) = start(directory.path()).await;
    let report = lose_access_while_held(&instance, write_started, loss).await;
    assert_not_published(&instance, loss, &report).await;
    let name = stored_name();
    let media = instance.held.local_directory().expect("media folder");
    assert!(
        !media.join(&name).exists(),
        "the refused file is still stored: {report}"
    );
    let row = sakka_db::media::find(&instance.state.pool, &name)
        .await
        .expect("media lookup");
    assert!(row.is_none(), "the refused file is still listed: {report}");
}

/// Take the writer's access away while its upload's storage write is held,
/// check that the upload was refused, and return what happened.
async fn lose_access_while_held(
    instance: &Instance,
    write_started: oneshot::Receiver<()>,
    loss: AccessLoss,
) -> String {
    let revocation = async {
        let mut revocation = Box::pin(lose_access(
            &instance.app,
            loss,
            &instance.writer,
            &instance.revoker.session,
        ));
        match tokio::time::timeout(REVOCATION_LIMIT, &mut revocation).await {
            Ok(result) => Ok(result),
            Err(_) => Err(revocation),
        }
    };
    let (finished, status, body) =
        upload_held(instance, write_started, loss.credential(), revocation).await;
    let how = match finished {
        Ok(result) => result.unwrap_or_else(|error| panic!("{} failed: {error}", loss.name())),
        Err(revocation) => {
            let late = tokio::time::timeout(HANG_LIMIT, revocation).await;
            panic!(
                "{} did not finish within {REVOCATION_LIMIT:?} while the storage write was held \
                 (after release: {late:?}); the test did not reach the window it checks",
                loss.name()
            );
        }
    };
    let report = format!(
        "{how} while the upload's storage write was held; the upload answered {status}: {body}"
    );
    assert!(
        matches!(
            status,
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
        ),
        "the upload was not refused: {report}"
    );
    report
}

/// The upload's file is not published, and both an anonymous and an
/// operator read of it answer 404. `report` says what happened before.
async fn assert_not_published(instance: &Instance, loss: AccessLoss, report: &str) {
    let name = stored_name();
    let seen = Published::read(instance, &name).await;
    let report = format!("{report}; {name}: {seen:?}");
    assert!(
        !seen.published(),
        "an upload was published after the writer lost access ({}): {report}",
        loss.name()
    );
    assert_eq!(seen.anonymous_read, StatusCode::NOT_FOUND, "{report}");
    assert_eq!(seen.operator_read, StatusCode::NOT_FOUND, "{report}");
}

/// The bytes at the end of the multipart body that are held back until the
/// writer has lost access: part of the closing boundary, so the server
/// cannot finish reading the file before then.
const HELD_BACK_BYTES: usize = 16;

/// Send the upload's body except its last `HELD_BACK_BYTES`, wait until the
/// server has taken the first part, take the writer's access away, then send
/// the rest. The storage write is not held.
async fn check_while_body_arrives(loss: AccessLoss) {
    let directory = TempDir::new().expect("project directory");
    let (instance, _) = start(directory.path()).await;
    // A stored permit: the storage write goes ahead as soon as it starts.
    instance.held.release.notify_one();
    let body = multipart_body();
    let split = body.len() - HELD_BACK_BYTES;
    let (sender, receiver) = mpsc::channel::<Bytes>(2);
    let (taken, first_taken) = oneshot::channel();
    let mut taken = Some(taken);
    let stream = ReceiverStream::new(receiver).map(move |chunk| {
        if let Some(taken) = taken.take() {
            let _ = taken.send(());
        }
        Ok::<Bytes, std::io::Error>(chunk)
    });
    let request = upload_request_with(
        &instance.writer,
        loss.credential(),
        Body::from_stream(stream),
    );
    let upload = tokio::spawn(instance.app.clone().oneshot(request));
    sender
        .send(Bytes::copy_from_slice(&body[..split]))
        .await
        .expect("the server dropped the body before its first part");
    tokio::time::timeout(HANG_LIMIT, first_taken)
        .await
        .expect("the server did not start reading the body")
        .expect("the body was dropped before its first part was read");

    let how = lose_access(
        &instance.app,
        loss,
        &instance.writer,
        &instance.revoker.session,
    )
    .await
    .unwrap_or_else(|error| panic!("{} failed: {error}", loss.name()));
    // The server may already have refused the request and dropped the body.
    let rest_sent = sender
        .send(Bytes::copy_from_slice(&body[split..]))
        .await
        .is_ok();
    drop(sender);
    let response = tokio::time::timeout(HANG_LIMIT, upload)
        .await
        .expect("the upload did not answer")
        .expect("upload task")
        .expect("router");
    let (status, answer) = read_response(response).await;
    let report = format!(
        "{how} while the upload body was arriving; rest of the body sent: {rest_sent}; \
         the upload answered {status}: {answer}"
    );
    assert_not_published(&instance, loss, &report).await;
}

/// Without a loss, the held upload is published and an operator reads it,
/// so the checks above can tell a published file from an unpublished one.
#[tokio::test]
async fn a_held_upload_without_a_revocation_is_published_to_operators_only() {
    let directory = TempDir::new().expect("project directory");
    let (instance, write_started) = start(directory.path()).await;
    let ((), status, body) =
        upload_held(&instance, write_started, Credential::Session, async {}).await;
    let stored = serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|json| json[0]["name"].as_str().map(str::to_owned));
    let name = stored_name();
    assert!(
        status.is_success() && stored.as_deref() == Some(name.as_str()),
        "the upload answered {status}: {body}"
    );
    let seen = Published::read(&instance, &name).await;
    assert!(seen.published(), "{name}: {seen:?}");
    assert_eq!(
        seen.anonymous_read,
        StatusCode::NOT_FOUND,
        "{name}: {seen:?}"
    );
    assert_eq!(seen.operator_read, StatusCode::OK, "{name}: {seen:?}");
}

#[tokio::test]
async fn an_upload_is_not_published_once_the_writer_loses_the_space_role() {
    check(AccessLoss::SpaceRoleRemoved(SPACE)).await;
}

#[tokio::test]
async fn an_upload_is_not_published_once_the_writer_account_is_disabled() {
    check(AccessLoss::AccountDisabled).await;
}

#[tokio::test]
async fn an_upload_is_not_published_once_its_session_signs_out() {
    check(AccessLoss::SignedOut).await;
}

#[tokio::test]
async fn an_upload_is_not_published_once_its_personal_token_is_revoked() {
    check(AccessLoss::TokenRevoked).await;
}

/// The file stays in storage, so nobody may read it and its name stays taken.
#[tokio::test]
async fn a_refused_upload_whose_file_cannot_be_deleted_keeps_its_name_blocked() {
    let loss = AccessLoss::SpaceRoleRemoved(SPACE);
    let directory = TempDir::new().expect("project directory");
    let (instance, write_started) = start(directory.path()).await;
    instance.held.refuse_deletes.store(true, Ordering::SeqCst);
    let report = lose_access_while_held(&instance, write_started, loss).await;
    assert_not_published(&instance, loss, &report).await;
    let blocked = sakka_db::media::uploads::read_blocked(&instance.state.pool, &stored_name())
        .await
        .expect("media claim lookup");
    assert!(blocked, "the name is free: {report}");
}

#[tokio::test]
async fn an_upload_is_not_published_once_the_writer_loses_the_space_role_while_its_body_arrives() {
    check_while_body_arrives(AccessLoss::SpaceRoleRemoved(SPACE)).await;
}

#[tokio::test]
async fn an_upload_is_not_published_once_the_writer_account_is_disabled_while_its_body_arrives() {
    check_while_body_arrives(AccessLoss::AccountDisabled).await;
}

#[tokio::test]
async fn an_upload_is_not_published_once_its_session_signs_out_while_its_body_arrives() {
    check_while_body_arrives(AccessLoss::SignedOut).await;
}

#[tokio::test]
async fn an_upload_is_not_published_once_its_personal_token_is_revoked_while_its_body_arrives() {
    check_while_body_arrives(AccessLoss::TokenRevoked).await;
}
