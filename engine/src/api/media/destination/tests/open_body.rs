//! Uploads whose bodies stay open: how long they may take and what they hold
//! meanwhile. The clock is paused. It moves with real time while the server
//! works, and jumps only while an upload waits for its client.

use super::*;
use crate::api::media::destination::lease::DestinationLease;
use sakka_db::test_support::HANG_LIMIT;
use std::pin::pin;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;

mod access;
mod queue;
mod refused_forms;
mod rest_of_body;
#[cfg(feature = "s3")]
mod s3;
mod storage;

const END: &str = "\r\n--sakka-destination--\r\n";
const STALLED: &str = "The upload stopped sending data. Try again.";
const BUSY: &str = "Media uploads are busy; retry the upload";

/// Waits for `work` without letting a paused clock jump to the next deadline,
/// which would end the database calls and requests in it. The clock then follows
/// real time. One that runs does so by itself and is never moved.
async fn working<T>(work: impl Future<Output = T>) -> T {
    // Read before the real time, so a running clock is never behind it.
    let clock = Instant::now();
    let started = std::time::Instant::now();
    let mut work = pin!(work);
    loop {
        tokio::select! {
            biased;
            done = &mut work => return done,
            () = tokio::task::yield_now() => {}
        }
        let passed = started.elapsed();
        assert!(passed < HANG_LIMIT, "the server did not answer");
        let behind = passed.saturating_sub(clock.elapsed());
        if behind >= Duration::from_millis(1) {
            tokio::time::advance(behind).await;
        }
    }
}

#[tokio::test]
async fn waiting_for_work_follows_real_time_with_a_paused_or_a_running_clock() {
    const WORK: Duration = Duration::from_millis(50);
    for paused in [false, true] {
        if paused {
            tokio::time::pause();
        }
        let clock = Instant::now();
        let (done, work) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            std::thread::sleep(WORK);
            done.send(()).unwrap();
        });
        working(work).await.unwrap();
        let passed = clock.elapsed();
        assert!(passed >= WORK / 2, "paused: {paused}, {passed:?}");
        assert!(passed < HANG_LIMIT, "paused: {paused}, {passed:?}");
    }
}

async fn until(condition: impl Fn() -> bool) {
    working(async {
        while !condition() {
            tokio::task::yield_now().await;
        }
    })
    .await;
}

/// The start of a file part, open for more bytes.
fn file_start(name: &str) -> String {
    file_part(name).trim_end().to_owned()
}

/// A request that is still sending its body.
struct OpenUpload {
    body: mpsc::Sender<Result<Bytes, std::io::Error>>,
    answer: JoinHandle<axum::response::Response>,
}

impl OpenUpload {
    async fn open(app: axum::Router, request: Request<()>, first: impl Into<Bytes>) -> Self {
        let (body, chunks) = mpsc::channel(1);
        let request = request
            .map(|()| Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(chunks)));
        let answer = tokio::spawn(async move { app.oneshot(request).await.unwrap() });
        let upload = Self { body, answer };
        upload.send(first).await;
        upload
    }

    /// Opens an upload and returns once it waits for more of its file.
    async fn receiving(state: &Arc<AppState>, session: &str, name: &str) -> Self {
        Self::receiving_with(state, request(session, Body::empty()), name).await
    }

    /// [`Self::receiving`] with the headers of `head`.
    async fn receiving_with(state: &Arc<AppState>, head: Request<Body>, name: &str) -> Self {
        let app = crate::api::router(state.clone());
        let upload = Self::open(app, head.map(|_| ()), file_start(name)).await;
        // The first chunk is read before the file's checks, this one after.
        upload.send(" ").await;
        upload
    }

    /// Returns once the server has read the chunk or ended the request.
    async fn send(&self, chunk: impl Into<Bytes>) {
        let _ = working(self.body.send(Ok(chunk.into()))).await;
        until(|| self.body.is_closed() || self.body.capacity() == 1).await;
    }

    async fn finish(self) -> (StatusCode, String) {
        self.send(END).await;
        self.answered().await
    }

    /// The answer to a request that has sent everything.
    async fn answered(self) -> (StatusCode, String) {
        drop(self.body);
        read(working(self.answer).await.unwrap()).await
    }
}

/// The routes and limits of the running server, not the API's alone, and the
/// head of an upload request to it.
fn running_server(state: &Arc<AppState>, session: &str) -> (axum::Router, Request<()>) {
    let app = crate::api::apply_global_limits(
        axum::Router::new().nest("/api", crate::api::router(state.clone())),
        state.clone(),
    );
    let mut head = request(session, Body::empty()).map(|_| ());
    *head.uri_mut() = "/api/media".parse().unwrap();
    head.extensions_mut().insert(crate::api::local_peer());
    (app, head)
}

async fn read(answer: axum::response::Response) -> (StatusCode, String) {
    let status = answer.status();
    let body = to_bytes(answer.into_body(), 64 * 1024).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

async fn upload_whole(state: &Arc<AppState>, session: &str, name: &str) -> (StatusCode, String) {
    let body = format!("{}{END}", file_start(name));
    let app = crate::api::router(state.clone());
    let answer = working(app.oneshot(request(session, Body::from(body)))).await;
    read(answer.unwrap()).await
}

async fn is_stored(state: &AppState, name: &str) -> bool {
    working(sakka_db::media::find(&state.pool, name))
        .await
        .unwrap()
        .is_some()
}

/// A request whose first file is stored and whose second has not begun.
async fn after_first_file(state: &Arc<AppState>, session: &str) -> OpenUpload {
    let upload = OpenUpload::open(
        crate::api::router(state.clone()),
        request(session, Body::empty()).map(|_| ()),
        format!("{}--{BOUNDARY}\r\n", file_part("first.pdf")),
    )
    .await;
    let started = std::time::Instant::now();
    while !is_stored(state, "first.pdf").await {
        assert!(started.elapsed() < HANG_LIMIT, "the first file is stored");
    }
    upload
}

/// [`after_first_file`], waiting for more of the second file.
async fn receiving_second_file(state: &Arc<AppState>, session: &str) -> OpenUpload {
    let upload = after_first_file(state, session).await;
    let second = file_start("second.pdf");
    let (_, second) = second.split_once("\r\n").unwrap();
    upload.send(second.to_owned()).await;
    upload.send(" ").await;
    upload
}

async fn claims(state: &AppState) -> i64 {
    working(sqlx::query_scalar("SELECT COUNT(*) FROM media_uploads").fetch_one(&state.pool))
        .await
        .unwrap()
}

/// Every temporary file of the project with its size, asked of the file
/// itself. On Windows a folder listing shows an open file's old size.
fn temporary_files(project: &Path) -> Vec<(std::path::PathBuf, u64)> {
    let mut folders = vec![project.to_owned()];
    let mut files = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let Ok(metadata) = std::fs::metadata(entry.path()) else {
                continue;
            };
            if metadata.is_dir() {
                folders.push(entry.path());
            } else if entry.file_name().to_string_lossy().starts_with(".tmp-") {
                files.push((entry.path(), metadata.len()));
            }
        }
    }
    files
}

/// Nothing another request needs is held: no storage lock, no project lock
/// and no processing slot.
async fn assert_nothing_locked(project: &Path, state: &AppState) {
    working(DestinationLease::exclusive(project, "local"))
        .await
        .expect("the storage is not locked");
    working(crate::mutation_store::recovery::acquire(
        project,
        &state.pool,
    ))
    .await
    .expect("the project is not locked");
    assert_eq!(state.conversion_semaphore.available_permits(), 2);
}

#[tokio::test]
async fn an_upload_that_sends_a_little_every_20_seconds_succeeds_after_10_minutes() {
    let (_project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let (app, head) = running_server(&state, &session);
    let started = Instant::now();
    let upload = OpenUpload::open(app, head, file_start("slow.pdf")).await;
    upload.send(" ").await;
    for _ in 0..30 {
        tokio::time::sleep(Duration::from_secs(20)).await;
        upload.send("x").await;
    }
    assert!(started.elapsed() >= Duration::from_secs(600));
    let (status, body) = upload.finish().await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(is_stored(&state, "slow.pdf").await);
}

#[tokio::test]
async fn an_upload_that_stops_sending_ends_after_30_seconds_and_holds_nothing() {
    let (project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let mut stalled = Vec::new();
    for name in ["a.pdf", "b.pdf", "c.pdf", "d.pdf"] {
        stalled.push(OpenUpload::receiving(&state, &session, name).await);
    }
    assert_eq!(temporary_files(project.path()).len(), 4);
    let quiet = Instant::now();
    for upload in stalled {
        let (status, body) = read(upload.answer.await.unwrap()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body.contains(STALLED), "{body}");
        drop(upload.body);
    }
    let waited = quiet.elapsed();
    assert!(waited > Duration::from_secs(25), "{waited:?}");
    assert!(waited < Duration::from_secs(31), "{waited:?}");

    until(|| temporary_files(project.path()).is_empty()).await;
    assert_nothing_locked(project.path(), &state).await;
    // All four places of the account are free again.
    let mut next = Vec::new();
    for name in ["e.pdf", "f.pdf", "g.pdf", "h.pdf"] {
        next.push(OpenUpload::receiving(&state, &session, name).await);
    }
    for upload in next {
        assert_eq!(upload.finish().await.0, StatusCode::OK);
    }
}

#[tokio::test]
async fn an_upload_that_stops_between_two_files_ends_after_30_seconds() {
    let (_project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let upload = after_first_file(&state, &session).await;
    // Read only once the server waits for the second file.
    upload.send("Content-").await;
    let quiet = Instant::now();
    let (status, body) = read(upload.answer.await.unwrap()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains(STALLED), "{body}");
    assert!(quiet.elapsed() < Duration::from_secs(31));
}

#[tokio::test]
async fn an_upload_that_keeps_sending_ends_after_30_minutes() {
    let (project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let started = Instant::now();
    let upload = OpenUpload::receiving(&state, &session, "endless.pdf").await;
    while !upload.answer.is_finished() {
        tokio::time::sleep(Duration::from_secs(20)).await;
        upload.send("x").await;
        assert!(started.elapsed() < Duration::from_secs(1900));
    }
    assert!(started.elapsed() >= Duration::from_secs(1800));
    let answer = upload.answer.await.unwrap();
    assert_eq!(answer.status(), StatusCode::GATEWAY_TIMEOUT);
    until(|| temporary_files(project.path()).is_empty()).await;
    assert!(!is_stored(&state, "endless.pdf").await);
    assert_nothing_locked(project.path(), &state).await;
}

#[tokio::test]
async fn receiving_uploads_leave_other_work_free_to_run() {
    let (project, state, session) = upload_fixture().await;
    let (operator, operator_session) = create_test_user(
        &state.pool,
        "storage-operator",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::operators::grant(&state.pool, operator)
        .await
        .unwrap();
    tokio::time::pause();
    let mut open = Vec::new();
    for name in ["a.pdf", "b.pdf", "c.pdf", "d.pdf"] {
        open.push(OpenUpload::receiving(&state, &session, name).await);
    }

    assert_nothing_locked(project.path(), &state).await;
    let (status, body) = upload_whole(&state, &operator_session, "other.pdf").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let save = Request::put("/media/config")
        .header("cookie", format!("sakka_session={operator_session}"))
        .header("content-type", "application/json")
        .body(Body::from(r#"{"name":"local","type":"local"}"#))
        .unwrap();
    let saved = working(crate::api::router(state.clone()).oneshot(save))
        .await
        .unwrap();
    let (status, body) = read(saved).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    for upload in open {
        let (status, body) = upload.finish().await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
}

#[tokio::test]
async fn one_accounts_fifth_receiving_upload_is_refused_and_anothers_first_is_not() {
    let (_project, state, session) = upload_fixture().await;
    let (_, other) =
        create_test_user(&state.pool, "other-writer", sakka_db::users::Role::Admin).await;
    tokio::time::pause();
    let mut open = Vec::new();
    for name in ["a.pdf", "b.pdf", "c.pdf", "d.pdf"] {
        open.push(OpenUpload::receiving(&state, &session, name).await);
    }
    let (status, body) = upload_whole(&state, &session, "fifth.pdf").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(body.contains(BUSY), "{body}");
    let (status, body) = upload_whole(&state, &other, "first.pdf").await;
    assert_eq!(status, StatusCode::OK, "{body}");

    assert_eq!(open.remove(0).finish().await.0, StatusCode::OK);
    let (status, body) = upload_whole(&state, &session, "fifth.pdf").await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn a_disconnect_half_way_leaves_nothing_behind() {
    let (project, state, session) = upload_fixture().await;
    tokio::time::pause();
    for broken_body in [false, true] {
        let upload = OpenUpload::receiving(&state, &session, "half.pdf").await;
        upload.send(vec![b'x'; 300 * 1024]).await;
        until(|| matches!(temporary_files(project.path())[..], [(_, 1..)])).await;
        if broken_body {
            let reset = std::io::ErrorKind::ConnectionReset.into();
            working(upload.body.send(Err(reset))).await.unwrap();
            let answer = working(upload.answer).await.unwrap();
            assert_eq!(answer.status(), StatusCode::INTERNAL_SERVER_ERROR);
        } else {
            upload.answer.abort();
            assert!(working(upload.answer).await.unwrap_err().is_cancelled());
        }

        until(|| temporary_files(project.path()).is_empty()).await;
        assert!(!is_stored(&state, "half.pdf").await);
        assert_eq!(claims(&state).await, 0);
        assert!(!project.path().join("media").join("half.pdf").exists());
        assert_nothing_locked(project.path(), &state).await;
    }
}

#[tokio::test]
async fn a_second_file_holds_no_storage_lock_while_it_arrives() {
    let (project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let upload = receiving_second_file(&state, &session).await;

    assert_nothing_locked(project.path(), &state).await;
    assert_eq!(temporary_files(project.path()).len(), 1);
    let (status, body) = upload.finish().await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(is_stored(&state, "second.pdf").await);
}

#[tokio::test]
async fn a_storage_removed_between_two_files_refuses_the_second() {
    let (project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let upload = receiving_second_file(&state, &session).await;
    save_config(
        project.path(),
        "[media]\ndefault_upload_backend = 'archive'\n[media.backends.archive]\ntype = 'local'",
    );
    let (status, body) = upload.finish().await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(body.contains("'local' is unavailable"), "{body}");
    assert!(!is_stored(&state, "second.pdf").await);
    until(|| temporary_files(project.path()).is_empty()).await;
}

#[tokio::test]
async fn a_file_over_the_size_limit_is_refused_while_it_still_arrives() {
    let (project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let upload = OpenUpload::receiving(&state, &session, "large.pdf").await;
    let chunk = Bytes::from(vec![b'x'; 1024 * 1024]);
    for _ in 0..50 {
        upload.send(chunk.clone()).await;
    }
    let (status, body) = read(working(upload.answer).await.unwrap()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("exceeds maximum size of 50 MB"), "{body}");
    until(|| temporary_files(project.path()).is_empty()).await;
    assert!(!is_stored(&state, "large.pdf").await);
}
