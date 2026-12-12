//! A seeded instance: accounts with sessions and personal API tokens, a
//! private and a public space, and a category and post in each, on a
//! temporary project directory. The harness builds one per fixture and
//! preparation and restores it before each run (see `restore`).

use super::restore::Pools;
use super::snapshot::Source;
use crate::api::rbac_http_test::{
    create_test_user, grant_space_role, make_state_on, seed_post_with_file, seed_space,
};
use crate::serve::AppState;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use sakka_db::users::Role;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use tempfile::TempDir;
use tower::ServiceExt;

/// The password `create_test_user` gives every account.
pub(super) const PASSWORD: &str = "test-password-xyz";
pub(super) const PRIVATE_SPACE: &str = "waw-private";
pub(super) const PUBLIC_SPACE: &str = "waw-public";
pub(super) const CATEGORY: &str = "general";
pub(super) const PRIVATE_POST: &str = "private-post";
pub(super) const PUBLIC_POST: &str = "public-post";
/// The theme a project without a theme setting renders with.
pub(super) const DEFAULT_THEME: &str = "vanilla-base";
/// A second local media backend beside `local`, for migrations.
pub(super) const OTHER_BACKEND: &str = "waw-other";
/// A private space the media move fixtures create as their destination.
pub(super) const DESTINATION_SPACE: &str = "waw-destination";
/// A private space the media move fixtures create with one post that
/// references the moved file. No seeded account holds a role in it.
pub(super) const REFERENCING_SPACE: &str = "waw-referencing";
/// The post in `REFERENCING_SPACE`.
pub(super) const REFERENCING_POST: &str = "referencing-post";

/// A seeded account a fixture can send requests as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Actor {
    /// Site admin that sends the requests under test.
    Admin,
    /// Second site admin with an operator assignment that performs
    /// revocations. Space-admin of both spaces.
    Revoker,
    /// Site admin with an operator assignment.
    Operator,
    /// Plain user who is space-admin of both spaces.
    SpaceAdmin,
    /// Plain user with the `author` role in both spaces. Author of both posts.
    Writer,
    /// Plain user that account-management fixtures act on.
    Target,
}

impl Actor {
    pub(super) const ALL: [Actor; 6] = [
        Actor::Admin,
        Actor::Revoker,
        Actor::Operator,
        Actor::SpaceAdmin,
        Actor::Writer,
        Actor::Target,
    ];

    pub(super) fn username(self) -> &'static str {
        match self {
            Actor::Admin => "waw-admin",
            Actor::Revoker => "waw-revoker",
            Actor::Operator => "waw-operator",
            Actor::SpaceAdmin => "waw-space-admin",
            Actor::Writer => "waw-writer",
            Actor::Target => "waw-target",
        }
    }

    pub(super) fn is_site_admin(self) -> bool {
        matches!(self, Actor::Admin | Actor::Revoker | Actor::Operator)
    }

    fn role(self) -> Role {
        if self.is_site_admin() {
            Role::Admin
        } else {
            Role::User
        }
    }
}

/// How a request proves who sent it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Credential {
    /// The `sakka_session` cookie.
    Session,
    /// A personal `user`-scoped API token as a Bearer header.
    Token,
}

impl Credential {
    pub(super) fn name(self) -> &'static str {
        match self {
            Credential::Session => "session",
            Credential::Token => "token",
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Account {
    pub(super) id: i64,
    pub(super) session: String,
    /// Raw personal API token, created through `POST /auth/tokens`.
    pub(super) token: String,
    pub(super) token_id: i64,
}

impl Account {
    /// The header that presents `credential` for this account.
    pub(super) fn credential_header(&self, credential: Credential) -> (header::HeaderName, String) {
        match credential {
            Credential::Session => (header::COOKIE, format!("sakka_session={}", self.session)),
            Credential::Token => (header::AUTHORIZATION, format!("Bearer {}", self.token)),
        }
    }
}

pub(super) struct World {
    directory: TempDir,
    pub(super) state: Arc<AppState>,
    pub(super) app: Router,
    accounts: Vec<(Actor, Account)>,
    /// Values a fixture's setup records for its request, such as created ids.
    values: Mutex<HashMap<&'static str, String>>,
    /// Where snapshots of this world read its databases.
    snapshot_source: Source,
}

impl World {
    pub(super) async fn build() -> Self {
        let directory = TempDir::new().expect("project directory");
        let project = directory.path();
        // Restores copy rows between this world's databases and captured
        // ones in one transaction, so on PostgreSQL every world is a set of
        // schemas in one database.
        let pool = sakka_db::test_support::shared_database_pool().await;
        let firewall_pool = sakka_db::test_support::shared_database_firewall_pool().await;
        let mut state = Arc::try_unwrap(make_state_on(project, pool, firewall_pool))
            .unwrap_or_else(|_| panic!("fresh state has one owner"));
        add_other_backend(&mut state);
        let state = Arc::new(state);
        let mut seeded = Vec::new();
        for actor in Actor::ALL {
            let (id, session) = create_test_user(&state.pool, actor.username(), actor.role()).await;
            seeded.push((actor, id, session));
        }
        let world_id = |actor: Actor| {
            seeded
                .iter()
                .find(|(candidate, _, _)| *candidate == actor)
                .map(|(_, id, _)| *id)
                .expect("seeded account")
        };
        for actor in [Actor::Operator, Actor::Revoker] {
            sakka_db::operators::grant(&state.pool, world_id(actor))
                .await
                .expect("operator grant");
        }
        for (space, visibility, post) in [
            (PRIVATE_SPACE, "private", PRIVATE_POST),
            (PUBLIC_SPACE, "public", PUBLIC_POST),
        ] {
            seed_space(&state.pool, project, space, visibility).await;
            grant_space_role(&state.pool, world_id(Actor::Revoker), space, "space-admin").await;
            grant_space_role(
                &state.pool,
                world_id(Actor::SpaceAdmin),
                space,
                "space-admin",
            )
            .await;
            grant_space_role(&state.pool, world_id(Actor::Writer), space, "author").await;
            seed_post_with_file(
                &state.pool,
                project,
                space,
                CATEGORY,
                post,
                world_id(Actor::Writer),
                false,
                "public",
            )
            .await;
        }
        // A running instance has settled its mutation store by its first
        // write; settle it here so its lock and format files exist before
        // any snapshot.
        crate::mutation_store::recovery::recover(&state.project_dir, &state.pool)
            .await
            .expect("settle the mutation store");
        let app = crate::api::local_router(state.clone());
        let mut accounts = Vec::new();
        for (actor, id, session) in seeded {
            let (token, token_id) = create_token(&app, &session).await;
            accounts.push((
                actor,
                Account {
                    id,
                    session,
                    token,
                    token_id,
                },
            ));
        }
        let snapshot_source = Source::listing_each_time(Pools::of(&state));
        Self {
            directory,
            state,
            app,
            accounts,
            values: Mutex::default(),
            snapshot_source,
        }
    }

    /// A world over a project directory and databases restored from a built
    /// one. `state` is new; the accounts and recorded values are the built
    /// world's. Its snapshots read through `snapshot_source`.
    pub(super) fn restored(
        directory: TempDir,
        mut state: AppState,
        accounts: Vec<(Actor, Account)>,
        values: HashMap<&'static str, String>,
        snapshot_source: Source,
    ) -> Self {
        add_other_backend(&mut state);
        let state = Arc::new(state);
        let app = crate::api::local_router(state.clone());
        Self {
            directory,
            state,
            app,
            accounts,
            values: Mutex::new(values),
            snapshot_source,
        }
    }

    pub(super) fn directory(&self) -> &std::path::Path {
        self.directory.path()
    }

    pub(super) fn accounts(&self) -> &[(Actor, Account)] {
        &self.accounts
    }

    pub(super) fn snapshot_source(&self) -> &Source {
        &self.snapshot_source
    }

    /// Every value the fixture's setup recorded.
    pub(super) fn values(&self) -> HashMap<&'static str, String> {
        self.values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(super) fn account(&self, actor: Actor) -> &Account {
        self.accounts
            .iter()
            .find(|(candidate, _)| *candidate == actor)
            .map(|(_, account)| account)
            .expect("seeded account")
    }

    /// Make `actor` space-admin of `space`.
    pub(super) async fn grant_space_admin(&self, actor: Actor, space: &str) {
        grant_space_role(
            &self.state.pool,
            self.account(actor).id,
            space,
            "space-admin",
        )
        .await;
    }

    /// Record a value for the fixture's request to read.
    pub(super) fn set(&self, name: &'static str, value: impl Into<String>) {
        self.values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name, value.into());
    }

    /// A value recorded by the fixture's setup.
    pub(super) fn get(&self, name: &str) -> String {
        self.values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .cloned()
            .unwrap_or_else(|| panic!("setup recorded no value {name}"))
    }

    /// Send a setup request as `actor` with their session cookie and return
    /// the status and the body parsed as JSON, or as a JSON string holding
    /// the text when it is not JSON.
    pub(super) async fn send_as(
        &self,
        actor: Actor,
        method: &str,
        uri: &str,
        body: Option<serde_json::Value>,
    ) -> (StatusCode, serde_json::Value) {
        send_json(&self.app, &self.account(actor).session, method, uri, body).await
    }

    /// Like `send_as`, but panics unless the response is a 2xx.
    pub(super) async fn setup_as(
        &self,
        actor: Actor,
        method: &str,
        uri: &str,
        body: Option<serde_json::Value>,
    ) -> serde_json::Value {
        let (status, json) = self.send_as(actor, method, uri, body).await;
        assert!(
            status.is_success(),
            "setup {method} {uri} as {actor:?} returned {status}: {json}"
        );
        json
    }
}

impl World {
    /// Store `bytes` on the `local` backend under `filename` and record its
    /// media row, uploaded by `owner`.
    pub(super) async fn seed_media(
        &self,
        filename: &str,
        bytes: &[u8],
        content_type: &str,
        owner: Actor,
    ) {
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
                uploaded_by: Some(self.account(owner).id),
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .expect("seeded media row");
    }

    /// Create the private space `slug` with the revoker as its space-admin,
    /// so revocations can remove roles in it.
    pub(super) async fn seed_private_space(&self, slug: &str) {
        seed_space(&self.state.pool, &self.state.project_dir, slug, "private").await;
        self.grant_space_admin(Actor::Revoker, slug).await;
    }

    /// Create `REFERENCING_SPACE` with one post by the writer whose source
    /// references `media`.
    pub(super) async fn seed_referencing_post(&self, media: &str) {
        self.seed_private_space(REFERENCING_SPACE).await;
        seed_post_with_file(
            &self.state.pool,
            &self.state.project_dir,
            REFERENCING_SPACE,
            CATEGORY,
            REFERENCING_POST,
            self.account(Actor::Writer).id,
            false,
            "public",
        )
        .await;
        let path = self
            .state
            .project_dir
            .join("content")
            .join(REFERENCING_SPACE)
            .join(CATEGORY)
            .join(format!("{REFERENCING_POST}.typ"));
        let mut source = std::fs::read_to_string(&path).expect("referencing post source");
        source.push_str(&format!("\n#media(\"{media}\")\n"));
        std::fs::write(path, source).expect("referencing post source");
    }

    /// Copy the scaffold theme `vanilla-base`, the site default, into the
    /// project under `name`, so pages can render.
    pub(super) fn install_default_theme(&self, name: &str) {
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("scaffold/themes")
            .join(DEFAULT_THEME);
        copy_tree(&source, &self.state.project_dir.join("themes").join(name));
    }

    /// Install the default theme under `name`, declaring a sidebar region.
    pub(super) fn install_sidebar_theme(&self, name: &str) {
        self.install_default_theme(name);
        let manifest = self
            .state
            .project_dir
            .join("themes")
            .join(name)
            .join("theme.toml");
        let mut text = std::fs::read_to_string(&manifest).expect("theme manifest");
        text.push_str(
            "
[regions]
sidebar = true
",
        );
        std::fs::write(&manifest, text).expect("theme manifest");
    }
}

/// The second local backend, which `AppState` construction does not add.
fn add_other_backend(state: &mut AppState) {
    let root = state.project_dir.join(OTHER_BACKEND);
    state.media_backends.insert(
        OTHER_BACKEND.into(),
        Arc::new(sakka_media::local::LocalBackend::new(&root)),
    );
}

/// Copy every directory and file under `source` to `destination`. The
/// mutation store's directories are created private, as the store creates
/// them, so its permission check accepts the copy. Anything else, such as a
/// symlink, panics: a world's project holds only directories and files.
pub(super) fn copy_tree(source: &std::path::Path, destination: &std::path::Path) {
    copy_directory(source, destination, false);
}

fn copy_directory(source: &std::path::Path, destination: &std::path::Path, private: bool) {
    if private {
        crate::project_lock::private_directory(destination).expect("create private directory");
    } else {
        std::fs::create_dir_all(destination).expect("create directory");
    }
    for entry in std::fs::read_dir(source).expect("read directory") {
        let entry = entry.expect("directory entry");
        let target = destination.join(entry.file_name());
        let kind = entry.file_type().expect("entry type");
        if kind.is_dir() {
            let private = private || entry.file_name() == crate::project_lock::STORE;
            copy_directory(&entry.path(), &target, private);
        } else if kind.is_file() {
            std::fs::copy(entry.path(), &target).expect("copy file");
            // `posts.file_mtime` holds each post file's modification time,
            // and a sync rereads every file whose time differs. Windows
            // copies keep the time; Unix copies get the current one.
            let modified = entry
                .metadata()
                .expect("file metadata")
                .modified()
                .expect("modification time");
            let copy = std::fs::File::open(&target).expect("open the copy");
            if copy.metadata().and_then(|meta| meta.modified()).ok() != Some(modified) {
                copy.set_modified(modified)
                    .expect("keep the file's modification time");
            }
        } else {
            panic!(
                "{} is neither a file nor a directory",
                entry.path().display()
            );
        }
    }
}

/// Send `method uri` to `app` with `session` as the session cookie and `body`
/// as JSON; the status and the body parsed as JSON, or as a JSON string
/// holding the text when it is not JSON.
pub(super) async fn send_json(
    app: &Router,
    session: &str,
    method: &str,
    uri: &str,
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, format!("sakka_session={session}"));
    let request = match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => builder.body(Body::empty()),
    }
    .expect("setup request");
    let response = app.clone().oneshot(request).await.expect("router");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .map(|body| body.to_bytes())
        .unwrap_or_default();
    let json = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| serde_json::Value::String(String::from_utf8_lossy(&bytes).into()));
    (status, json)
}

async fn create_token(app: &Router, session: &str) -> (String, i64) {
    let (status, json) = send_json(
        app,
        session,
        "POST",
        "/auth/tokens",
        Some(serde_json::json!({"name": "waw-token", "scope": "user"})),
    )
    .await;
    assert!(
        status.is_success(),
        "token create returned {status}: {json}"
    );
    (
        json["token"].as_str().expect("raw token").to_owned(),
        json["id"].as_i64().expect("token id"),
    )
}

#[tokio::test]
async fn a_new_world_has_a_settled_mutation_store() {
    let world = World::build().await;
    let store = world.state.project_dir.join(".sakka-mutations");
    assert!(store.join("writer.lock").is_file());
    assert!(store.join("format").is_file());
}
