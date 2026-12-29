//! A seeded instance over the API router, and the two measurements every
//! attack uses: how long the attack holds the runtime thread, and how far the
//! process's peak memory rises during it.

use crate::api::rbac_http_test::{create_test_user, grant_space_role, make_state, seed_space};
use crate::serve::AppState;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use sakka_db::users::Role;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tower::ServiceExt;

pub(super) const MIB: u64 = 1024 * 1024;
/// How far peak memory may rise during one request, beyond its own body.
pub(super) const MEMORY_BUDGET: u64 = 64 * MIB;
/// How late the probe may be answered while a request runs.
pub(super) const STALL_BUDGET: Duration = Duration::from_secs(1);
/// How soon after the attack starts the probe is due.
pub(super) const PROBE_DELAY: Duration = Duration::from_millis(50);
/// How long the ticker beside each probe sleeps between checks of the thread.
const TICK: Duration = Duration::from_millis(10);
/// A space anyone can read, where the author writes.
pub(super) const PUBLIC_SPACE: &str = "rb-public";
/// The theme the scaffold ships, which every instance starts with.
pub(super) const DEFAULT_THEME: &str = "vanilla-base";

/// A project with a site admin who is also an operator, a space admin and an
/// author of [`PUBLIC_SPACE`], each with a session, over
/// [`crate::api::local_router`].
pub(super) struct Instance {
    _directory: TempDir,
    pub(super) state: Arc<AppState>,
    pub(super) app: Router,
    pub(super) admin: String,
    pub(super) space_admin: String,
    pub(super) author: String,
    pub(super) author_id: i64,
}

impl Instance {
    pub(super) async fn build() -> Self {
        Self::build_with(|_| {}).await
    }

    /// An instance whose server state `configure` changes before the router
    /// is built over it.
    pub(super) async fn build_with(configure: impl FnOnce(&mut AppState)) -> Self {
        let directory = TempDir::new().expect("project directory");
        let mut state = Arc::try_unwrap(make_state(directory.path()).await)
            .unwrap_or_else(|_| panic!("a fresh state has one owner"));
        configure(&mut state);
        let state = Arc::new(state);
        let (admin_id, admin) = create_test_user(&state.pool, "rb-admin", Role::Admin).await;
        sakka_db::operators::grant(&state.pool, admin_id)
            .await
            .expect("operator grant");
        let (space_admin_id, space_admin) =
            create_test_user(&state.pool, "rb-space-admin", Role::User).await;
        let (author_id, author) = create_test_user(&state.pool, "rb-author", Role::User).await;
        seed_space(&state.pool, &state.project_dir, PUBLIC_SPACE, "public").await;
        grant_space_role(&state.pool, space_admin_id, PUBLIC_SPACE, "space-admin").await;
        grant_space_role(&state.pool, author_id, PUBLIC_SPACE, "author").await;
        let app = crate::api::local_router(state.clone());
        Self {
            _directory: directory,
            state,
            app,
            admin,
            space_admin,
            author,
            author_id,
        }
    }

    /// Copy the scaffold's default theme into the project's `themes/`.
    pub(super) fn install_default_theme(&self) {
        crate::api::captured_worlds::copy_tree(
            &default_theme_source(),
            &self.state.project_dir.join("themes").join(DEFAULT_THEME),
        );
    }

    /// Install a copy of the default theme as `name` and make it the theme of
    /// [`PUBLIC_SPACE`], so the author may preview in it.
    pub(super) async fn install_space_theme(&self, name: &str) {
        crate::api::captured_worlds::copy_tree(
            &default_theme_source(),
            &self.state.project_dir.join("themes").join(name),
        );
        sakka_db::theme_assignments::set(&self.state.pool, &format!("space.{PUBLIC_SPACE}"), name)
            .await
            .expect("space theme");
    }

    /// Save `content` as `path` in theme `theme`, as the operator.
    pub(super) async fn save_theme_file(&self, theme: &str, path: &str, content: &str) {
        let saved = send(
            &self.app,
            json_request(
                &self.admin,
                "PUT",
                &format!("/themes/{theme}/files/{path}"),
                &serde_json::json!({ "content": content }),
            ),
        )
        .await;
        assert!(saved.status.is_success(), "{theme}/{path} saved: {saved:?}");
    }

    /// The author's editor preview of a short page in theme `theme`.
    pub(super) fn theme_preview(&self, theme: &str) -> Request<Body> {
        json_request(
            &self.author,
            "POST",
            "/preview/html",
            &serde_json::json!({"html": "<p>preview</p>", "theme": theme}),
        )
    }

    /// Store `bytes` on the `local` backend under `filename` with a public
    /// media row.
    pub(super) async fn seed_media(&self, filename: &str, bytes: &[u8], content_type: &str) {
        use sha2::{Digest, Sha256};
        self.state
            .backend("local")
            .expect("local backend")
            .upload(filename, bytes, content_type)
            .await
            .expect("upload seeded media");
        sakka_db::media::upsert(
            &self.state.pool,
            &sakka_db::media::MediaRow {
                filename: filename.into(),
                content_type: content_type.into(),
                size: i64::try_from(bytes.len()).expect("seeded media size"),
                sha256: Sha256::digest(bytes)
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect(),
                uploaded_at: 1,
                uploaded_by: None,
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .expect("seeded media row");
    }
}

/// The scaffold's copy of [`DEFAULT_THEME`].
pub(super) fn default_theme_source() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scaffold/themes")
        .join(DEFAULT_THEME)
}

/// A request with `session` as its session cookie.
pub(super) fn request(
    session: &str,
    method: &str,
    uri: &str,
    content_type: Option<&str>,
    body: Body,
) -> Request<Body> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, format!("sakka_session={session}"));
    if let Some(content_type) = content_type {
        builder = builder.header(header::CONTENT_TYPE, content_type);
    }
    builder.body(body).expect("request")
}

/// A JSON request with `session` as its session cookie.
pub(super) fn json_request(
    session: &str,
    method: &str,
    uri: &str,
    body: &serde_json::Value,
) -> Request<Body> {
    request(
        session,
        method,
        uri,
        Some("application/json"),
        Body::from(body.to_string()),
    )
}

/// What a response held: its status, its length, and its first bytes as text
/// for error messages. The body is read frame by frame and each frame is
/// dropped, so a large body is never held whole by the test.
#[derive(Debug)]
pub(super) struct Answer {
    pub(super) status: StatusCode,
    pub(super) length: u64,
    pub(super) start: String,
    /// When the last byte arrived.
    pub(super) finished: Instant,
}

pub(super) async fn send(app: &Router, request: Request<Body>) -> Answer {
    const KEEP: usize = 4096;
    let response = app.clone().oneshot(request).await.expect("router");
    let status = response.status();
    let mut body = response.into_body();
    let mut length = 0_u64;
    let mut start = Vec::new();
    while let Some(frame) = body.frame().await {
        let Ok(data) = frame.expect("response body").into_data() else {
            continue;
        };
        length += data.len() as u64;
        if start.len() < KEEP {
            let take = data.len().min(KEEP - start.len());
            start.extend_from_slice(&data[..take]);
        }
    }
    Answer {
        status,
        length,
        start: String::from_utf8_lossy(&start).into_owned(),
        finished: Instant::now(),
    }
}

/// The attack's answer and how late the probe was.
#[derive(Debug)]
pub(super) struct Probed {
    pub(super) answer: Answer,
    /// How long the attack took, from its start to its last byte.
    pub(super) took: Duration,
    /// How long after it was due the probe `GET /health` was answered.
    pub(super) probe_late: Duration,
    /// The longest the runtime thread ran other work past a [`TICK`] sleep,
    /// minus the tick.
    pub(super) thread_held: Duration,
}

impl Probed {
    /// Whether the attack held the runtime thread past [`STALL_BUDGET`]. The
    /// probe's lateness is not the measure: `/health` queries the database,
    /// and the test database has one connection, so the probe also waits for
    /// any transaction the attack holds. A server has several connections, so
    /// there only a held thread delays every other request.
    pub(super) fn stalled(&self) -> bool {
        self.thread_held > STALL_BUDGET
    }
}

/// Send `attack` and, [`PROBE_DELAY`] after it starts, a probe `GET /health`,
/// both on this test's current-thread runtime, beside a task that records how
/// long the thread was held between its [`TICK`] sleeps.
pub(super) async fn probe_while(app: &Router, attack: Request<Body>) -> Probed {
    assert_eq!(
        tokio::runtime::Handle::current().runtime_flavor(),
        tokio::runtime::RuntimeFlavor::CurrentThread,
        "the probe measures a single runtime thread"
    );
    let started = Instant::now();
    let attack = tokio::spawn({
        let app = app.clone();
        async move { send(&app, attack).await }
    });
    let probe = tokio::spawn({
        let app = app.clone();
        async move {
            tokio::time::sleep(PROBE_DELAY).await;
            // Reported, not checked: `/health` times out on the test
            // database's one connection while the attack holds a transaction.
            let response = app.oneshot(health()).await.expect("router");
            (Instant::now(), response.status())
        }
    });
    let held = Arc::new(std::sync::Mutex::new(Duration::ZERO));
    let ticker = tokio::spawn({
        let held = held.clone();
        async move {
            loop {
                let slept = Instant::now();
                tokio::time::sleep(TICK).await;
                let over = slept.elapsed().saturating_sub(TICK);
                let mut held = held.lock().expect("hold");
                *held = (*held).max(over);
            }
        }
    });
    let answer = attack.await.expect("attack task");
    let (answered, probe_status) = probe.await.expect("probe task");
    ticker.abort();
    let thread_held = *held.lock().expect("hold");
    eprintln!("runtime thread held for at most {thread_held:?}; probe answered {probe_status}");
    Probed {
        took: answer.finished.duration_since(started),
        probe_late: answered.saturating_duration_since(started + PROBE_DELAY),
        thread_held,
        answer,
    }
}

/// The probe: `GET /health`, signed out.
pub(super) fn health() -> Request<Body> {
    Request::builder()
        .uri("/health")
        .body(Body::empty())
        .expect("probe request")
}

/// Set in the child process that runs a measurement alone.
const ALONE: &str = "SAKKA_RESOURCE_BOUNDS_ALONE";

/// Whether this process runs `test` alone. Otherwise run it alone in a child
/// process, fail with the child's output when it fails, print that output
/// when it passes, and return `false`: another test's allocations would
/// count towards this process's peak memory.
pub(super) fn alone(module: &str, test: &str) -> bool {
    alone_with(module, test, Vec::new)
}

/// [`alone`], with the environment variables `prepare` returns set in the
/// child. `prepare` runs only in this process, so work whose allocations
/// would raise the child's peak memory can happen here instead.
pub(super) fn alone_with(
    module: &str,
    test: &str,
    prepare: impl FnOnce() -> Vec<(&'static str, String)>,
) -> bool {
    if std::env::var_os(ALONE).is_some() {
        return true;
    }
    let module = module.split_once("::").map_or(module, |(_, path)| path);
    let name = format!("{module}::{test}");
    let output = std::process::Command::new(std::env::current_exe().expect("test binary"))
        .args([
            name.as_str(),
            "--exact",
            "--test-threads=1",
            "--nocapture",
            "--include-ignored",
        ])
        .env(ALONE, "1")
        .envs(prepare())
        .output()
        .expect("run the measurement alone");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{name} failed alone: {stdout}{stderr}"
    );
    eprintln!("{name} alone:\n{stderr}");
    false
}

/// How far this process's peak memory rose while `work` ran, and its output.
pub(super) async fn peak_growth<T>(work: impl Future<Output = T>) -> (u64, T) {
    use crate::compiler_process::tests::support::peak_memory_bytes;
    let before = peak_memory_bytes();
    let output = work.await;
    (peak_memory_bytes().saturating_sub(before), output)
}

/// A stylesheet of at most `length` bytes that the CSS parser accepts, page CSS
/// scoping included, and that takes it about as long to parse as any accepted
/// sheet of that length, by the `sakka-css` `parse_limits` bench.
pub(super) fn costly_sheet(length: usize) -> String {
    const PAYING_SELECTOR: usize = 1_900;
    let unit = format!(
        ".{}{{grid:{}x{}}}",
        "x".repeat(PAYING_SELECTOR),
        "calc(".repeat(10),
        ")".repeat(10)
    );
    let mut sheet = String::with_capacity(length);
    while sheet.len() + unit.len() <= length {
        sheet.push_str(&unit);
    }
    sheet
}

/// `length` bytes from an xorshift generator started at `seed`, which deflate
/// cannot shrink.
pub(super) fn incompressible(length: usize, seed: u64) -> Vec<u8> {
    let mut state = seed | 1;
    let mut bytes = Vec::with_capacity(length + 8);
    while bytes.len() < length {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        bytes.extend_from_slice(&state.to_le_bytes());
    }
    bytes.truncate(length);
    bytes
}
