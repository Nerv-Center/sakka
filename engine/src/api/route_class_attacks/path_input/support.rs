//! A seeded site over the API router for the path-name tests: a project
//! folder with a sibling folder outside it, an operator who is also a site
//! admin, and an author of one public space. Also the checks those tests
//! share: whether any folder, file or database row carries a Windows device
//! name, whether a full site build succeeds, and a design-token file holding
//! a marker colour.

pub(super) use crate::api::path_names::query_value;

use crate::api::path_names::is_device_name;
use crate::api::rbac_http_test::{create_test_user, grant_space_role, make_state, seed_space};
use crate::serve::AppState;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use sakka_db::users::Role;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::TempDir;
use tower::ServiceExt;

/// A space anyone can read, where the author writes.
pub(super) const PUBLIC_SPACE: &str = "rb-public";
/// The theme the scaffold ships, which every build loads.
pub(super) const DEFAULT_THEME: &str = "vanilla-base";
/// The colour the marker token file sets. No scaffold theme uses it.
pub(super) const MARKER_COLOUR: &str = "#5a4b3c";
/// The names a test tries for a category, space or post.
pub(super) const DEVICE_NAMES: [&str; 5] = ["Con", "nul", "aux", "com1", "lpt9"];

/// Largest response body a test reads.
const BODY_LIMIT: usize = 8 * 1024 * 1024;

/// A project at `<root>/project` and an empty folder at `<root>/outside`,
/// with a site admin who is also an operator and an author of
/// [`PUBLIC_SPACE`], each with a session, over [`crate::api::local_router`].
pub(super) struct Site {
    _root: TempDir,
    pub(super) project: PathBuf,
    pub(super) outside: PathBuf,
    pub(super) state: Arc<AppState>,
    pub(super) app: Router,
    pub(super) admin: String,
    pub(super) author: String,
}

/// What a response held.
#[derive(Debug)]
pub(super) struct Reply {
    pub(super) status: StatusCode,
    pub(super) body: String,
}

impl Site {
    pub(super) async fn open() -> Self {
        let root = TempDir::new().expect("temporary root");
        let project = root.path().join("project");
        let outside = root.path().join("outside");
        std::fs::create_dir_all(&project).expect("project folder");
        std::fs::create_dir_all(&outside).expect("outside folder");
        let state = make_state(&project).await;
        let (admin_id, admin) = create_test_user(&state.pool, "pi-admin", Role::Admin).await;
        sakka_db::operators::grant(&state.pool, admin_id)
            .await
            .expect("operator grant");
        let (author_id, author) = create_test_user(&state.pool, "pi-author", Role::User).await;
        seed_space(&state.pool, &project, PUBLIC_SPACE, "public").await;
        grant_space_role(&state.pool, author_id, PUBLIC_SPACE, "author").await;
        let app = crate::api::local_router(state.clone());
        Self {
            _root: root,
            project,
            outside,
            state,
            app,
            admin,
            author,
        }
    }

    /// Write the scaffold's default theme into the project's `themes/`.
    pub(super) fn install_default_theme(&self) {
        crate::commands::restore_default_theme(&self.project).expect("default theme");
    }

    /// Write a copy of the scaffold's default theme as `themes/<name>`.
    pub(super) fn install_theme_copy(&self, name: &str) {
        crate::commands::restore_default_theme_at(&self.project.join("themes").join(name))
            .expect("theme copy");
    }

    /// Send `request` and read the whole answer.
    pub(super) async fn send(&self, request: Request<Body>) -> Reply {
        send(&self.app, request).await
    }

    /// A request with a JSON body, as the holder of `session`.
    pub(super) async fn call(
        &self,
        session: &str,
        method: &str,
        uri: &str,
        body: serde_json::Value,
    ) -> Reply {
        self.send(json_request(Some(session), method, uri, &body))
            .await
    }

    /// A GET, as the holder of `session` or signed out.
    pub(super) async fn get(&self, session: Option<&str>, uri: &str) -> Reply {
        let mut builder = Request::builder().method("GET").uri(uri);
        if let Some(session) = session {
            builder = builder.header(header::COOKIE, format!("sakka_session={session}"));
        }
        self.send(builder.body(Body::empty()).expect("request"))
            .await
    }

    /// A multipart upload of one file field `file` named `filename`.
    pub(super) async fn upload(
        &self,
        session: &str,
        uri: &str,
        filename: &str,
        content_type: &str,
        bytes: &[u8],
    ) -> Reply {
        const BOUNDARY: &str = "path-input-boundary";
        let mut body = format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; \
             filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
        let request = Request::builder()
            .method("POST")
            .uri(uri)
            .header(header::COOKIE, format!("sakka_session={session}"))
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={BOUNDARY}"),
            )
            .body(Body::from(body))
            .expect("request");
        self.send(request).await
    }

    /// Run a full site build. The error is the build's message.
    pub(super) async fn builds(&self) -> Result<(), String> {
        self.state
            .build_queue
            .build()
            .await
            .map(drop)
            .map_err(|error| format!("{error:#}"))
    }

    /// The stored value of instance setting `key`.
    pub(super) async fn setting(&self, key: &str) -> Option<String> {
        sakka_db::settings::get(&self.state.pool, key)
            .await
            .expect("read setting")
    }

    /// `<outside>` as text, for a request field naming an absolute folder.
    pub(super) fn outside_text(&self) -> String {
        self.outside.to_string_lossy().into_owned()
    }
}

/// Send `request` to `app` and read the whole answer.
pub(super) async fn send(app: &Router, request: Request<Body>) -> Reply {
    let response = app.clone().oneshot(request).await.expect("router");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), BODY_LIMIT)
        .await
        .expect("response body");
    Reply {
        status,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

/// A JSON request, with `session` as its session cookie when given.
pub(super) fn json_request(
    session: Option<&str>,
    method: &str,
    uri: &str,
    body: &serde_json::Value,
) -> Request<Body> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(session) = session {
        builder = builder.header(header::COOKIE, format!("sakka_session={session}"));
    }
    builder.body(Body::from(body.to_string())).expect("request")
}

/// Every folder or file under `root` whose name is a device name, as paths
/// relative to `root`. A missing `root` has none.
pub(super) fn device_named_entries(root: &Path) -> Vec<String> {
    if !root.exists() {
        return Vec::new();
    }
    walkdir::WalkDir::new(root)
        .min_depth(1)
        .into_iter()
        .map(|entry| entry.expect("walk project folder"))
        .filter(|entry| is_device_name(&entry.file_name().to_string_lossy()))
        .map(|entry| {
            entry
                .path()
                .strip_prefix(root)
                .expect("entry under root")
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}

/// Every space, category and post row with a device name in its address.
pub(super) async fn device_named_rows(pool: &sakka_db::Pool) -> Vec<String> {
    let mut found = Vec::new();
    let spaces: Vec<(String,)> = sqlx::query_as("SELECT slug FROM spaces")
        .fetch_all(pool)
        .await
        .expect("spaces");
    for (slug,) in spaces {
        if is_device_name(&slug) {
            found.push(format!("space {slug}"));
        }
    }
    let categories: Vec<(String, String)> = sqlx::query_as("SELECT space, slug FROM categories")
        .fetch_all(pool)
        .await
        .expect("categories");
    for (space, slug) in categories {
        if is_device_name(&space) || is_device_name(&slug) {
            found.push(format!("category {space}/{slug}"));
        }
    }
    let posts: Vec<(String, String, String)> =
        sqlx::query_as("SELECT space, category, slug FROM posts")
            .fetch_all(pool)
            .await
            .expect("posts");
    for (space, category, slug) in posts {
        if [&space, &category, &slug]
            .iter()
            .any(|part| is_device_name(part))
        {
            found.push(format!("post {space}/{category}/{slug}"));
        }
    }
    found
}

/// The scaffold default theme's design tokens plus one colour token,
/// `color.probe`, set to [`MARKER_COLOUR`]. Every token the default theme
/// defines is present, so the file resolves as a base for that theme too.
pub(super) fn marker_tokens() -> String {
    let scaffold = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scaffold/themes")
        .join(DEFAULT_THEME)
        .join("tokens.json");
    let mut tokens: serde_json::Value =
        serde_json::from_slice(&std::fs::read(scaffold).expect("scaffold tokens"))
            .expect("scaffold tokens are JSON");
    tokens["color"]["probe"] = serde_json::json!({
        "$type": "color",
        "$value": MARKER_COLOUR,
        "$extensions": { "sakka": { "cssVar": "--probe-marker" } }
    });
    serde_json::to_string_pretty(&tokens).expect("tokens serialize")
}
